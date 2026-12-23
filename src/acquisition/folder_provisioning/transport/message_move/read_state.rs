//! Looks at messages and stores `\Seen` for one `read_state::Batch`, over the
//! session of either backlog connection.
use super::*;
use crate::{
    acquisition::folder_provisioning::transport::gmail_label,
    backlog::{
        imap_copy::ModSeq,
        read_state::{Batch, Observed, Reply, Version},
    },
};
use std::cell::RefCell;

pub(in crate::acquisition) struct ReadState<'a> {
    io: &'a mut Session,
    capabilities: &'a BTreeSet<String>,
    /// Whether the messages carry a Gmail ID and labels.
    gmail: bool,
}
impl Connection {
    pub(in crate::acquisition) fn read_state(&mut self) -> ReadState<'_> {
        ReadState {
            io: &mut self.io,
            capabilities: &self.capabilities,
            gmail: false,
        }
    }
}
impl gmail_label::Connection {
    pub(in crate::acquisition) fn read_state(&mut self) -> ReadState<'_> {
        let (io, capabilities) = self.parts();
        ReadState {
            io,
            capabilities,
            gmail: true,
        }
    }
}

/// SELECT under the expected UIDVALIDITY. With `(CONDSTORE)` the server sends
/// a MODSEQ with every flag change of the session (RFC 7162, 3.1.8), and
/// `versions` gets its HIGHESTMODSEQ if it keeps them.
fn select<'a>(
    mailbox: &'a MailboxIdentity,
    versions: Option<&'a RefCell<Option<ModSeq>>>,
    unit: usize,
) -> Result<Step<'a>, Error> {
    let name = quoted(mailbox.name.wire.as_bytes())?;
    let mut selected = selection::Selection::new(mailbox);
    let condstore = if versions.is_some() {
        b" (CONDSTORE)".as_slice()
    } else {
        b""
    };
    Ok(Step::new(
        [b"SELECT ".as_slice(), &name, condstore].concat(),
        move |row, tagged| {
            selected.observe(row, tagged)?;
            if let Some(highest) = versions.filter(|_| tagged) {
                *highest.borrow_mut() = selected.persistent().ok();
            }
            Ok(())
        },
    )
    .unit(unit))
}

impl ReadState<'_> {
    /// Whether the server can refuse a STORE for a message that changed, in
    /// every one of the mailboxes.
    pub(in crate::acquisition) fn conditional(
        &mut self,
        mailboxes: &[MailboxIdentity],
    ) -> Result<bool, Error> {
        if !self.capabilities.contains("CONDSTORE") {
            return Ok(false);
        }
        let kept: Vec<_> = mailboxes.iter().map(|_| RefCell::new(None)).collect();
        let steps = mailboxes
            .iter()
            .zip(&kept)
            .enumerate()
            .map(|(unit, (mailbox, kept))| select(mailbox, Some(kept), unit))
            .collect::<Result<_, _>>()?;
        for result in self.io.flight(steps)? {
            result?;
        }
        Ok(kept.iter().all(|highest| highest.borrow().is_some()))
    }

    /// Whether no mailbox has this name and UIDVALIDITY any more. Any other
    /// reason to refuse a SELECT may pass.
    pub(in crate::acquisition) fn gone(
        &mut self,
        mailbox: &MailboxIdentity,
    ) -> Result<bool, Error> {
        let listed = self.io.observe()?;
        let listed = listed.get(&mailbox.name.decoded);
        if listed.is_none_or(|m| m.name != mailbox.name || !m.selectable()) {
            return Ok(true);
        }
        let mut found = None;
        let select = [
            b"SELECT ".as_slice(),
            &quoted(mailbox.name.wire.as_bytes())?,
        ]
        .concat();
        let step = Step::new(select, |row, tagged| {
            let code = row.get(2).and_then(Token::atom);
            if let Some(v) = code.and_then(|c| c.strip_prefix("[UIDVALIDITY ")) {
                found = v.strip_suffix(']').and_then(|v| v.parse::<u32>().ok());
            }
            match row.get(1).and_then(Token::atom) {
                _ if !tagged => Ok(()),
                Some("OK") => Ok(()),
                Some("NO") => Err(Error::No),
                _ => Err(Error::Protocol),
            }
        });
        self.io.flight(vec![step])?.pop().unwrap_or(Ok(()))?;
        Ok(found.is_some_and(|v| v != mailbox.uidvalidity.get()))
    }

    /// The messages as they are now. An absent UID is omitted. The mailbox
    /// stays selected for `store`. A `conditional` look is `Unstable` once the
    /// mailbox no longer keeps mod-sequences.
    pub(in crate::acquisition) fn observe(
        &mut self,
        mailbox: &MailboxIdentity,
        uids: &BTreeSet<Uid>,
        conditional: bool,
    ) -> Result<Observed, Error> {
        if uids.len() > crate::backlog::BATCH_LIMIT {
            return Err(Error::Limit);
        }
        if conditional && !self.capabilities.contains("CONDSTORE") {
            return Err(Error::Unstable);
        }
        let highest = RefCell::new(None);
        let messages = RefCell::new(BTreeMap::new());
        let gmail = self.gmail;
        let extra = if gmail { " X-GM-MSGID X-GM-LABELS" } else { "" };
        let modseq = if conditional { " MODSEQ" } else { "" };
        let mut steps = vec![select(mailbox, conditional.then_some(&highest), 0)?];
        for set in crate::acquisition::imap::uid_sets(uids.iter().map(|u| u.get())) {
            let command = format!(
                "UID FETCH {set} (UID FLAGS INTERNALDATE RFC822.SIZE{extra} BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)]{modseq})"
            );
            steps.push(Step::new(command.into_bytes(), |row, tagged| {
                if conditional && highest.borrow().is_none() {
                    return Err(Error::Unstable);
                }
                if tagged {
                    return Session::status(row, 1);
                }
                if row.get(2).and_then(Token::atom) != Some("FETCH")
                    || fetch_uid(row)?.is_none_or(|uid| !uids.contains(&uid))
                {
                    return Ok(());
                }
                let (uid, version, modseq) = if gmail {
                    let (uid, snapshot, modseq) = gmail_label::parse_snapshot(row)?;
                    (uid, Version::from(snapshot), modseq)
                } else {
                    let (uid, metadata, modseq) = metadata::parse(row)?;
                    (uid, Version::from(metadata), modseq)
                };
                let version = Version { modseq, ..version };
                if modseq.is_some() != conditional
                    || messages.borrow_mut().insert(uid, version).is_some()
                {
                    return Err(Error::Unsupported);
                }
                Ok(())
            }));
        }
        self.io.flight(steps)?.pop().unwrap_or(Ok(()))?;
        Ok(Observed {
            identity: mailbox.clone(),
            highest: highest.into_inner(),
            messages: messages.into_inner(),
        })
    }

    /// Sends the one STORE of a batch that was just observed. The answer is
    /// `Lost` unless the server's tagged line was read.
    pub(in crate::acquisition) fn store(
        &mut self,
        source: &str,
        batch: &Batch,
    ) -> Result<(Reply, Result<(), Error>), Error> {
        let command = batch.command().ok_or(Error::Unsupported)?;
        if self.io.source != source || batch.answered() {
            return Err(Error::Unsupported);
        }
        let targets = batch.targets();
        let mut updated: BTreeMap<Uid, Option<ModSeq>> = BTreeMap::new();
        let mut reply = None;
        let result = self
            .io
            .flight(vec![Step::new(command.into_bytes(), |row, tagged| {
                if tagged {
                    let status = match row.get(1).and_then(Token::atom) {
                        Some("OK") => TaggedStatus::Ok,
                        Some("NO") => TaggedStatus::No,
                        Some("BAD") => TaggedStatus::Bad,
                        _ => return Err(Error::Protocol),
                    };
                    // A second, different MODSEQ belongs to someone else's edit.
                    let own = std::mem::take(&mut updated);
                    let own = own.into_iter().filter_map(|(uid, m)| Some((uid, m?)));
                    let code = row.get(2).and_then(Token::atom);
                    reply = Some(Reply::tagged(status, code, &targets, own.collect()));
                } else if row.get(2).and_then(Token::atom) == Some("FETCH") {
                    let uid = fetch_uid(row).ok().flatten();
                    if let Some(uid) = uid.filter(|uid| targets.contains(uid)) {
                        let version = conditional::stored(row, uid).ok();
                        updated
                            .entry(uid)
                            .and_modify(|known| *known = known.filter(|k| Some(*k) == version))
                            .or_insert(version);
                    }
                }
                Ok(())
            })]);
        let result = result.and_then(|mut units| units.pop().unwrap_or(Ok(())));
        Ok((reply.unwrap_or(Reply::Lost), result))
    }
}
