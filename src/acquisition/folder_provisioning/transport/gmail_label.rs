use super::{message_move::RuntimeBinding, *};
use crate::{
    acquisition::Provider,
    backlog::{
        gmail_label::{GmailId, INBOX, LabelBatch, LabelReadback, Snapshot, StepKind},
        imap_copy::ModSeq,
        imap_move::{Completion, CopyUidMapping, MailboxIdentity, TaggedStatus, Uid, UidValidity},
    },
};
use std::collections::BTreeMap;

pub(in crate::acquisition) const AUTHORITY: &str = "fixture-gmail-labels/v1";
pub(in crate::acquisition) const LIVE_EPOCH: &str = "live-gmail-labels/v1";
pub(in crate::acquisition) const LIVE_AUTHORITY: &str = "live-gmail-labels/v1";

#[derive(Clone)]
pub(in crate::acquisition) struct InstalledSource {
    pub account: AccountId,
    pub login: String,
    pub address: SocketAddr,
    pub tls_name: String,
    pub root: Vec<u8>,
    pub epoch: String,
    pub authority: String,
    pub command_timeout: Duration,
    pub operation_timeout: Duration,
}

pub(in crate::acquisition) struct LabelPermit<'a>(std::borrow::Cow<'a, InstalledSource>);

impl LabelPermit<'_> {
    pub(in crate::acquisition) fn source(&self) -> &InstalledSource {
        &self.0
    }
    pub(in crate::acquisition) fn into_owned(self) -> LabelPermit<'static> {
        LabelPermit(std::borrow::Cow::Owned(self.0.into_owned()))
    }
}

impl InstalledSource {
    pub(in crate::acquisition) fn is_live(&self) -> bool {
        self.epoch == LIVE_EPOCH
            && self.authority == LIVE_AUTHORITY
            && self.tls_name == "imap.gmail.com"
            && self.root.is_empty()
            && !self.address.ip().is_loopback()
    }
    pub(in crate::acquisition) fn real_gmail(
        account: &super::super::super::Account,
    ) -> Result<Self, Error> {
        use std::net::ToSocketAddrs;
        let host = "imap.gmail.com";
        let address = (host, 993)
            .to_socket_addrs()
            .map_err(|_| Error::Connect)?
            .find(|a| !a.ip().is_loopback())
            .ok_or(Error::Connect)?;
        Ok(Self {
            account: account.id.clone(),
            login: account.login.clone(),
            address,
            tls_name: host.to_owned(),
            root: Vec::new(),
            epoch: LIVE_EPOCH.to_owned(),
            authority: LIVE_AUTHORITY.to_owned(),
            command_timeout: Duration::from_secs(10),
            operation_timeout: Duration::from_secs(60),
        })
    }
    pub(in crate::acquisition) fn identity(&self) -> String {
        use sha2::{Digest, Sha256};
        let bytes = if self.is_live() {
            serde_json::to_vec(&(
                "live-imap-gmail-labels/v1",
                &self.account,
                &self.login,
                &self.tls_name,
                &self.epoch,
                &self.authority,
            ))
            .expect("live Gmail label source")
        } else {
            serde_json::to_vec(&(
                "loopback-imap-gmail-labels/v1",
                &self.account,
                &self.login,
                self.address,
                &self.tls_name,
                &self.root,
                &self.epoch,
                &self.authority,
            ))
            .expect("installed Gmail label source")
        };
        data_encoding::HEXLOWER.encode(&Sha256::digest(bytes))
    }

    pub(in crate::acquisition) fn installed(&self) -> bool {
        if self.is_live() {
            return !self.login.is_empty();
        }
        self.authority == AUTHORITY
            && !self.epoch.is_empty()
            && self.address.ip().is_loopback()
            && !self.login.is_empty()
            && !self.root.is_empty()
            && self.root.len() <= 8192
            && !self.tls_name.is_empty()
    }

    pub(in crate::acquisition) fn runtime_permit<'a>(
        &'a self,
        binding: &RuntimeBinding,
    ) -> Result<LabelPermit<'a>, Error> {
        if binding.account != self.account
            || binding.provider != Provider::Gmail
            || binding.login != self.login
            || binding.source != self.identity()
            || binding.credential_key_recovery.is_empty()
            || binding.workspace.is_empty()
            || binding.topology.is_empty()
            || !self.installed()
        {
            return Err(Error::Unsupported);
        }
        Ok(LabelPermit(std::borrow::Cow::Borrowed(self)))
    }
}

pub(in crate::acquisition) struct Connection {
    io: Session,
    capabilities: BTreeSet<String>,
}

/// The discovered Gmail topology: the single selectable All Mail mailbox and
/// the label mailboxes LIST reports.
pub(in crate::acquisition) fn all_mail(inventory: &Inventory) -> Result<&Mailbox, Error> {
    let mut all = inventory
        .mailboxes
        .iter()
        .filter(|m| m.attributes.contains("\\ALL"));
    match (all.next(), all.next()) {
        (Some(m), None) if m.selectable() => Ok(m),
        _ => Err(Error::Unsupported),
    }
}

fn label_wire(label: &str) -> Result<Vec<u8>, Error> {
    if label == INBOX {
        return Ok(INBOX.as_bytes().to_vec());
    }
    let name = ExactName::new(label)?;
    quoted(name.wire.as_bytes())
}

fn decode_label(token: &Token) -> Result<String, Error> {
    match token {
        Token::Atom(a) if a.starts_with('\\') => Ok(a.clone()),
        Token::String(s) if s.first() == Some(&b'\\') => {
            String::from_utf8(s.clone()).map_err(|_| Error::Protocol)
        }
        Token::Atom(_) | Token::String(_) => Ok(ExactName::from_wire(&token.text()?)?.decoded),
        _ => Err(Error::Protocol),
    }
}

impl Connection {
    pub(in crate::acquisition) fn connect(
        permit: &LabelPermit<'_>,
        password: &SecretValue,
        cancel: Cancellation,
    ) -> Result<Self, Error> {
        let source = permit.source();
        let mut io = Session::open(
            Endpoint {
                address: source.address,
                tls_name: &source.tls_name,
                root: &source.root,
                identity: source.identity(),
                command_timeout: source.command_timeout,
                operation_timeout: source.operation_timeout,
            },
            &source.login,
            password,
            cancel,
        )?;
        io.code_limit = 16 * 1024;
        let capabilities = io.capabilities()?;
        if !capabilities.contains("X-GM-EXT-1") {
            return Err(Error::Unsupported);
        }
        Ok(Self { io, capabilities })
    }

    pub(in crate::acquisition) fn inventory(&mut self) -> Result<Inventory, Error> {
        let inventory = self.io.observe()?;
        if inventory.capabilities != self.capabilities {
            return Err(Error::Unstable);
        }
        all_mail(&inventory)?;
        Ok(inventory)
    }

    /// The topology, read without the All Mail requirement, for label
    /// provisioning, which must also report a missing All Mail as a refusal.
    pub(in crate::acquisition) fn observe(&mut self) -> Result<Inventory, Error> {
        let inventory = self.io.observe()?;
        if inventory.capabilities != self.capabilities {
            return Err(Error::Unstable);
        }
        Ok(inventory)
    }

    /// Creates one user label with an exact CREATE. Labels are never
    /// created by STORE.
    pub(in crate::acquisition) fn create(
        &mut self,
        permit: &LabelPermit<'_>,
        name: &ExactName,
    ) -> Result<(), Error> {
        if self.io.source != permit.0.identity() || !crate::backlog::gmail_label::user_label(name) {
            return Err(Error::Unsupported);
        }
        self.io.create_exact(name)
    }

    pub(super) fn parts(&mut self) -> (&mut Session, &BTreeSet<String>) {
        (&mut self.io, &self.capabilities)
    }

    pub(in crate::acquisition) fn logout(&mut self) {
        self.io.logout();
    }

    fn exchange(
        &mut self,
        command: &[u8],
        row: impl FnMut(&[Token], bool) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.io
            .flight(vec![Step::new(command.to_vec(), row)])?
            .pop()
            .unwrap_or(Ok(()))
    }

    /// SELECT as a pipelined step that fails on its tagged line unless the
    /// mailbox is writable under the expected UIDVALIDITY.
    fn select<'a>(mailbox: &'a MailboxIdentity, unit: usize) -> Result<Step<'a>, Error> {
        Self::open(&mailbox.name, unit, |found| {
            if found == mailbox.uidvalidity {
                Ok(())
            } else {
                Err(Error::Unstable)
            }
        })
    }
    /// SELECT as a pipelined step. `accept` decides about the UIDVALIDITY of
    /// the writable mailbox.
    fn open<'a>(
        name: &ExactName,
        unit: usize,
        mut accept: impl FnMut(UidValidity) -> Result<(), Error> + 'a,
    ) -> Result<Step<'a>, Error> {
        let name = quoted(name.wire.as_bytes())?;
        let mut validity = None;
        let mut writable = false;
        Ok(Step::new(
            [b"SELECT ".as_slice(), &name].concat(),
            move |row, tagged| {
                if let Some(code) = row.get(2).and_then(Token::atom) {
                    if code == "[UIDNOTSTICKY]" || code == "[READ-ONLY]" {
                        return Err(Error::Unsupported);
                    }
                    if let Some(v) = code
                        .strip_prefix("[UIDVALIDITY ")
                        .and_then(|s| s.strip_suffix(']'))
                    {
                        let v = UidValidity::new(v.parse().map_err(|_| Error::Protocol)?)
                            .map_err(|_| Error::Protocol)?;
                        if validity.replace(v).is_some() {
                            return Err(Error::Protocol);
                        }
                    } else if code == "[READ-WRITE]" {
                        writable = true;
                    } else if code.starts_with('[')
                        && code != "[NOMODSEQ]"
                        && !code.starts_with("[PERMANENTFLAGS ")
                        && !code.starts_with("[UIDNEXT ")
                        && !code.starts_with("[UNSEEN ")
                        && !code.starts_with("[HIGHESTMODSEQ ")
                    {
                        return Err(Error::UnknownCode);
                    }
                }
                if tagged {
                    if row.get(1).and_then(Token::atom) != Some("OK") {
                        return Err(Error::No);
                    }
                    if !writable {
                        return Err(Error::Unstable);
                    }
                    accept(validity.ok_or(Error::Unstable)?)?;
                }
                Ok(())
            },
        )
        .unit(unit))
    }

    fn readback_steps<'a>(
        mailbox: &'a MailboxIdentity,
        uids: &'a BTreeSet<Uid>,
        found: &'a std::cell::RefCell<(BTreeMap<Uid, Snapshot>, BTreeSet<GmailId>)>,
        unit: usize,
    ) -> Result<Vec<Step<'a>>, Error> {
        if uids.len() > crate::backlog::BATCH_LIMIT {
            return Err(Error::Limit);
        }
        let mut steps = vec![Self::select(mailbox, unit)?];
        steps.extend(Self::fetches(uids, found, unit));
        Ok(steps)
    }

    fn fetches<'a>(
        uids: &'a BTreeSet<Uid>,
        found: &'a std::cell::RefCell<(BTreeMap<Uid, Snapshot>, BTreeSet<GmailId>)>,
        unit: usize,
    ) -> Vec<Step<'a>> {
        let mut steps = vec![];
        for set in crate::acquisition::imap::uid_sets(uids.iter().map(|u| u.get())) {
            let command = format!(
                "UID FETCH {set} (UID FLAGS INTERNALDATE RFC822.SIZE X-GM-MSGID X-GM-LABELS BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])"
            );
            steps.push(
                Step::new(command.into_bytes(), move |row, tagged| {
                    if tagged {
                        return if row.get(1).and_then(Token::atom) == Some("OK") {
                            Ok(())
                        } else {
                            Err(Error::No)
                        };
                    }
                    if row.get(2).and_then(Token::atom) != Some("FETCH") {
                        return Ok(());
                    }
                    let Some(uid) = super::message_move::fetch_uid(row)? else {
                        return Ok(());
                    };
                    if !uids.contains(&uid) {
                        return Ok(());
                    }
                    let (uid, snapshot, _) = parse_snapshot(row)?;
                    let (messages, ids) = &mut *found.borrow_mut();
                    if !ids.insert(snapshot.gmail_id.clone())
                        || messages.insert(uid, snapshot).is_some()
                    {
                        return Err(Error::Unstable);
                    }
                    Ok(())
                })
                .unit(unit),
            );
        }
        steps
    }

    /// What a step left behind. A move is also looked up where it went.
    pub(in crate::acquisition) fn readback_step(
        &mut self,
        batch: &LabelBatch,
        index: usize,
    ) -> Result<LabelReadback, Error> {
        let step = batch.steps().get(index).ok_or(Error::Unsupported)?;
        let mut readback = self.readback(batch.intent().context(), &step.uids)?;
        if step.kind.moves() {
            let messages = batch.intent().messages();
            let ids: Vec<_> = step.uids.iter().map(|u| &messages[u].gmail_id).collect();
            let there = self.find(batch.intent().destination(), &ids)?;
            readback.elsewhere = Some(Box::new(there));
        }
        Ok(readback)
    }

    /// The messages in `mailbox` with these Gmail IDs.
    fn find(&mut self, mailbox: &ExactName, ids: &[&GmailId]) -> Result<LabelReadback, Error> {
        let validity = std::cell::Cell::new(None);
        let uids = std::cell::RefCell::new(BTreeSet::new());
        let mut steps = vec![Self::open(mailbox, 0, |found| {
            validity.set(Some(found));
            Ok(())
        })?];
        for id in ids {
            let command = format!("UID SEARCH X-GM-MSGID {}", id.as_str());
            steps.push(Step::new(command.into_bytes(), |row, tagged| {
                if tagged {
                    return Session::status(row, 1);
                }
                if row.get(1).and_then(Token::atom) != Some("SEARCH") {
                    return Ok(());
                }
                for uid in &row[2..] {
                    let uid = uid.atom().and_then(|u| u.parse().ok());
                    let uid = Uid::new(uid.ok_or(Error::Protocol)?).map_err(|_| Error::Protocol)?;
                    uids.borrow_mut().insert(uid);
                }
                Ok(())
            }));
        }
        self.io.flight(steps)?.pop().unwrap_or(Ok(()))?;
        let identity = MailboxIdentity {
            name: mailbox.clone(),
            uidvalidity: validity.get().ok_or(Error::Protocol)?,
        };
        self.readback(&identity, &uids.into_inner())
    }

    /// Fresh state of the requested All Mail UIDs. An absent UID is omitted.
    pub(in crate::acquisition) fn readback(
        &mut self,
        mailbox: &MailboxIdentity,
        uids: &BTreeSet<Uid>,
    ) -> Result<LabelReadback, Error> {
        let found = std::cell::RefCell::new(Default::default());
        let steps = Self::readback_steps(mailbox, uids, &found, 0)?;
        self.io.flight(steps)?.pop().unwrap_or(Ok(()))?;
        Ok(LabelReadback {
            identity: mailbox.clone(),
            messages: found.into_inner().0,
            elsewhere: None,
        })
    }

    /// Issues one approved label step. The members must still match the
    /// approved state exactly. Evidence persists before transmission and
    /// after completion; untagged FETCH rows are not attribution.
    pub(in crate::acquisition) fn store(
        &mut self,
        permit: &LabelPermit<'_>,
        batch: &mut LabelBatch,
        index: usize,
        now: u64,
        mut persist: impl FnMut(&LabelBatch) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let step = batch.steps().get(index).ok_or(Error::Unsupported)?.clone();
        if self.io.source != permit.0.identity() || step.attempted() {
            return Err(Error::Unsupported);
        }
        let intent = batch.intent().clone();
        // Topology and the members' exact state travel in one flight; the
        // STORE leaves only after both passed.
        let mut observed = InventoryRows::default();
        let found = std::cell::RefCell::new(Default::default());
        let mut steps = observed.steps();
        steps.extend(Self::readback_steps(
            intent.context(),
            &step.uids,
            &found,
            0,
        )?);
        let result = self.io.flight(steps)?.pop().unwrap_or(Ok(()));
        let inventory = match observed.finish(&self.capabilities) {
            Ok(inventory) => inventory,
            Err(error) => return Err(result.err().unwrap_or(error)),
        };
        let (all, trash) = match step.kind {
            StepKind::RestoreFromTrash => (intent.destination(), Some(&intent.context().name)),
            StepKind::MoveToTrash => (&intent.context().name, Some(intent.destination())),
            _ => (&intent.context().name, None),
        };
        if all_mail(&inventory)?.name != *all
            || inventory
                .get(&intent.destination().decoded)
                .is_none_or(|m| m.name != *intent.destination())
            || trash.is_some_and(|trash| {
                !safe_move(&self.capabilities)
                    || inventory.get(&trash.decoded).is_none_or(|m| {
                        m.name != *trash || !m.selectable() || !m.attributes.contains("\\TRASH")
                    })
            })
        {
            return Err(Error::Unsupported);
        }
        result?;
        let expected = batch.expected(index);
        let before = LabelReadback {
            identity: intent.context().clone(),
            messages: found.into_inner().0,
            elsewhere: None,
        };
        // Google documents nothing about system labels in Trash.
        let same = |now: &Snapshot, want: &Snapshot| {
            now == want
                || step.kind == StepKind::RestoreFromTrash
                    && now.same_message(want)
                    && now.flags == want.flags
                    && now.user_labels() == want.user_labels()
        };
        if before.messages.len() != expected.len()
            || expected
                .iter()
                .any(|(uid, (want, _))| before.messages.get(uid).is_none_or(|m| !same(m, want)))
        {
            return Err(Error::Unstable);
        }
        let set = step
            .uids
            .iter()
            .map(|u| u.get().to_string())
            .collect::<Vec<_>>()
            .join(",");
        let command = match step.kind {
            StepKind::MoveToTrash => {
                let trash = quoted(intent.destination().wire.as_bytes())?;
                [b"UID MOVE ", set.as_bytes(), b" ", &trash].concat()
            }
            StepKind::RestoreFromTrash => [b"UID MOVE ", set.as_bytes(), b" \"INBOX\""].concat(),
            _ => [
                b"UID STORE ".as_slice(),
                set.as_bytes(),
                if step.kind.adds() {
                    b" +X-GM-LABELS ("
                } else {
                    b" -X-GM-LABELS ("
                },
                &label_wire(step.kind.label(intent.destination()))?,
                b")",
            ]
            .concat(),
        };
        batch
            .begin_attempt(index, now)
            .map_err(|_| Error::Unsupported)?;
        persist(batch)?;
        let mut completion = None;
        let mut copied = Copied::default();
        let result = self.exchange(&command, |row, tagged| {
            let status = row.get(1).and_then(Token::atom);
            copied.observe(row);
            if tagged {
                completion = Some(Completion::Tagged {
                    status: match status {
                        Some("OK") => TaggedStatus::Ok,
                        Some("NO") => TaggedStatus::No,
                        Some("BAD") => TaggedStatus::Bad,
                        _ => return Err(Error::Protocol),
                    },
                    code: row.get(2).and_then(Token::atom).map(str::to_owned),
                });
            } else if row.get(2).and_then(Token::atom) == Some("FETCH") {
                parse_store_fetch(row)?;
            }
            Ok(())
        });
        // A mapping that names other messages proves nothing.
        if let Some(mapping) = copied.mapping().filter(|_| step.kind.moves()) {
            let _ = batch.record_mapping(index, mapping);
        }
        batch
            .record_completion(index, completion.unwrap_or(Completion::Lost))
            .map_err(|_| Error::Protocol)?;
        persist(batch)?;
        result
    }
}

/// Whether the server moves messages and names each one it moved
/// (RFC 6851 and RFC 4315).
pub(in crate::acquisition) fn safe_move(capabilities: &BTreeSet<String>) -> bool {
    capabilities.contains("MOVE") && capabilities.contains("UIDPLUS")
}
/// The `COPYUID` of one MOVE. It comes in an untagged OK before the messages
/// disappear, or in the tagged one (RFC 6851, section 4.3).
#[derive(Default)]
struct Copied {
    found: Option<CopyUidMapping>,
    ambiguous: bool,
}
impl Copied {
    fn observe(&mut self, row: &[Token]) {
        let code = row.get(2).and_then(Token::atom).filter(|c| {
            let name = c.split_once(' ').map_or(*c, |(name, _)| name);
            name.eq_ignore_ascii_case("[COPYUID")
        });
        let Some(code) = code else { return };
        match CopyUidMapping::read(code) {
            Ok(mapping) if self.found.as_ref().is_none_or(|m| *m == mapping) => {
                self.found = Some(mapping);
            }
            _ => self.ambiguous = true,
        }
    }
    fn mapping(self) -> Option<CopyUidMapping> {
        self.found.filter(|_| !self.ambiguous)
    }
}

/// An untagged FETCH during STORE must be well formed. Its labels are not
/// recorded: readback is the evidence.
fn parse_store_fetch(row: &[Token]) -> Result<(), Error> {
    if row.get(3) != Some(&Token::Open) || row.last() != Some(&Token::Close) {
        return Err(Error::Protocol);
    }
    Ok(())
}

/// A message as FETCH shows it. Once a session has selected a mailbox with
/// CONDSTORE, the server may add the MODSEQ to any row (RFC 7162, 3.1).
pub(super) fn parse_snapshot(row: &[Token]) -> Result<(Uid, Snapshot, Option<ModSeq>), Error> {
    if row.get(3) != Some(&Token::Open) || row.last() != Some(&Token::Close) {
        return Err(Error::Protocol);
    }
    let mut uid = None;
    let mut flags = None;
    let mut labels = None;
    let mut date = None;
    let mut size = None;
    let mut gmail = None;
    let mut hash = None;
    let mut modseq = None;
    let mut at = 4;
    let list = |at: &mut usize, label: bool| -> Result<BTreeSet<String>, Error> {
        if row.get(*at) != Some(&Token::Open) {
            return Err(Error::Protocol);
        }
        *at += 1;
        let mut found = BTreeSet::new();
        while row.get(*at) != Some(&Token::Close) {
            let token = row.get(*at).ok_or(Error::Protocol)?;
            let value = if label {
                decode_label(token)?
            } else {
                token.atom().ok_or(Error::Protocol)?.to_owned()
            };
            if !label && value.eq_ignore_ascii_case("\\Recent") {
                *at += 1;
                continue;
            }
            if !found.insert(value) {
                return Err(Error::Protocol);
            }
            if found.len() > if label { 128 } else { 64 } {
                return Err(Error::Limit);
            }
            *at += 1;
        }
        *at += 1;
        Ok(found)
    };
    while at + 1 < row.len() {
        let key = row[at].atom().ok_or(Error::Protocol)?;
        at += 1;
        let number = |at: usize| -> Result<&str, Error> {
            row.get(at).and_then(Token::atom).ok_or(Error::Protocol)
        };
        match key {
            "UID" if uid.is_none() => {
                uid = Some(
                    Uid::new(number(at)?.parse().map_err(|_| Error::Protocol)?)
                        .map_err(|_| Error::Protocol)?,
                );
                at += 1;
            }
            "RFC822.SIZE" if size.is_none() => {
                size = Some(number(at)?.parse().map_err(|_| Error::Protocol)?);
                at += 1;
            }
            "X-GM-MSGID" if gmail.is_none() => {
                gmail = Some(GmailId::new(number(at)?).ok_or(Error::Protocol)?);
                at += 1;
            }
            "INTERNALDATE" if date.is_none() => {
                date = Some(row.get(at).ok_or(Error::Protocol)?.text()?);
                at += 1;
            }
            "MODSEQ" if modseq.is_none() => {
                if row.get(at) != Some(&Token::Open) || row.get(at + 2) != Some(&Token::Close) {
                    return Err(Error::Protocol);
                }
                modseq = Some(super::message_move::sequence(number(at + 1)?)?);
                at += 3;
            }
            "FLAGS" if flags.is_none() => flags = Some(list(&mut at, false)?),
            "X-GM-LABELS" if labels.is_none() => labels = Some(list(&mut at, true)?),
            "BODY[HEADER.FIELDS" if hash.is_none() => {
                if row.get(at) != Some(&Token::Open)
                    || row.get(at + 1).and_then(Token::atom) != Some("MESSAGE-ID")
                    || row.get(at + 2) != Some(&Token::Close)
                    || row.get(at + 3).and_then(Token::atom) != Some("]")
                {
                    return Err(Error::Protocol);
                }
                let Some(Token::String(raw)) = row.get(at + 4) else {
                    return Err(Error::Protocol);
                };
                hash = Some(
                    crate::census::parse_headers(raw, crate::census::Direction::Received)
                        .map_err(|_| Error::Protocol)?
                        .message_id_hash
                        .ok_or(Error::Unsupported)?,
                );
                at += 5;
            }
            _ => return Err(Error::Protocol),
        }
    }
    if at != row.len() - 1 {
        return Err(Error::Protocol);
    }
    let snapshot = Snapshot {
        gmail_id: gmail.ok_or(Error::Protocol)?,
        message_id_hash: hash.ok_or(Error::Protocol)?,
        size: size.ok_or(Error::Protocol)?,
        internal_date: date.ok_or(Error::Protocol)?,
        flags: flags.ok_or(Error::Protocol)?,
        labels: labels.ok_or(Error::Protocol)?,
    };
    if !snapshot.validate() {
        return Err(Error::Limit);
    }
    Ok((uid.ok_or(Error::Protocol)?, snapshot, modseq))
}

#[cfg(test)]
pub(crate) mod tests;
