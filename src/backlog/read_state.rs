//! Marks the messages of a list cleanup as read after they are filed, and
//! takes that back.
//!
//! One batch is one `UID STORE` of `\Seen` in one mailbox. It saves what each
//! message looked like right before the STORE, the server's answer, and what
//! each message looked like afterwards. A STORE is never repeated.
//!
//! Undo needs proof that nobody edited the read state later. RFC 7162 gives
//! it: a server with persistent mod-sequences raises a message's MODSEQ with
//! every flag change, so an equal MODSEQ rules a later edit out.

use super::{
    Change, Operation, Plan,
    gmail_label::{GmailId, Snapshot},
    imap_copy::ModSeq,
    imap_move::{LIMIT, MailboxIdentity, Metadata, TaggedStatus, Uid, uid_map, uid_set},
    list_cleanup::message_id,
    protocol::Status,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const SEEN: &str = "\\Seen";

pub fn is_read(flags: &BTreeSet<String>) -> bool {
    flags.iter().any(|f| f.eq_ignore_ascii_case(SEEN))
}

/// What Gmail adds to a message. Its labels say where the message is filed,
/// because every filed message stays in All Mail.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Labeled {
    pub id: GmailId,
    pub labels: BTreeSet<String>,
}
/// One message as a FETCH showed it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Version {
    pub metadata: Metadata,
    /// Present for every message of a Gmail account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gmail: Option<Labeled>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modseq: Option<ModSeq>,
}
impl From<Metadata> for Version {
    fn from(metadata: Metadata) -> Self {
        Self {
            metadata,
            gmail: None,
            modseq: None,
        }
    }
}
impl From<Snapshot> for Version {
    fn from(m: Snapshot) -> Self {
        Self {
            metadata: m.metadata(),
            gmail: Some(Labeled {
                id: m.gmail_id,
                labels: m.labels,
            }),
            modseq: None,
        }
    }
}
impl Version {
    fn id(&self) -> Option<&GmailId> {
        self.gmail.as_ref().map(|g| &g.id)
    }
    fn valid(&self) -> bool {
        self.metadata.validate().is_ok()
            && self
                .gmail
                .as_ref()
                .is_none_or(|g| Snapshot::valid_labels(&g.labels))
    }
    fn same_message(&self, other: &Self) -> bool {
        let (a, b) = (&self.metadata, &other.metadata);
        self.id() == other.id()
            && a.message_id_hash == b.message_id_hash
            && a.size == b.size
            && a.internal_date == b.internal_date
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observed {
    pub identity: MailboxIdentity,
    /// The HIGHESTMODSEQ of the SELECT before the FETCH, from a server that
    /// keeps mod-sequences.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highest: Option<ModSeq>,
    #[serde(deserialize_with = "uid_map")]
    pub messages: BTreeMap<Uid, Version>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Goal {
    Read,
    Unread,
}
/// The messages of one batch as the run last saw them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Intent {
    pub goal: Goal,
    /// Whether the server refuses the STORE for a message that changed after
    /// the last look at it.
    pub conditional: bool,
    pub mailbox: MailboxIdentity,
    #[serde(deserialize_with = "uid_map")]
    pub messages: BTreeMap<Uid, Version>,
}
impl Intent {
    fn valid(&self) -> bool {
        !self.messages.is_empty()
            && self.messages.len() <= LIMIT
            && self.messages.values().all(|m| {
                m.valid()
                    && match self.goal {
                        Goal::Read => !is_read(&m.metadata.flags) && m.modseq.is_none(),
                        Goal::Unread => {
                            is_read(&m.metadata.flags) && m.modseq.is_some() && self.conditional
                        }
                    }
            })
    }
    /// Whether the message reached the goal and nothing else about its flags
    /// changed. A server may spell `\Seen` in any case.
    fn reached(&self, want: &BTreeSet<String>, now: &BTreeSet<String>) -> bool {
        let others = |flags: &BTreeSet<String>| {
            let mut flags = flags.clone();
            flags.retain(|f| !f.eq_ignore_ascii_case(SEEN));
            flags
        };
        is_read(now) == (self.goal == Goal::Read) && others(now) == others(want)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reply {
    Tagged {
        status: TaggedStatus,
        /// Messages the server left alone because they had changed.
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        modified: BTreeSet<Uid>,
        /// The MODSEQ this STORE gave each message.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        updated: BTreeMap<Uid, ModSeq>,
    },
    Lost,
}
impl Reply {
    /// A `MODIFIED` list that nobody can read, or that names other messages
    /// than the STORE did, leaves the answer unknown.
    pub fn tagged(
        status: TaggedStatus,
        code: Option<&str>,
        targets: &BTreeSet<Uid>,
        updated: BTreeMap<Uid, ModSeq>,
    ) -> Self {
        let Some(modified) = modified(code) else {
            return Self::Lost;
        };
        if !modified.is_subset(targets) {
            return Self::Lost;
        }
        Self::Tagged {
            status,
            modified,
            updated,
        }
    }
}
/// The messages of a `MODIFIED` response code, whose name any case may spell
/// (RFC 3501, section 9). None when the list is malformed.
fn modified(code: Option<&str>) -> Option<BTreeSet<Uid>> {
    let code = code.and_then(|c| c.strip_prefix('['));
    let Some(code) = code else {
        return Some(BTreeSet::new());
    };
    let (name, set) = code
        .split_once(' ')
        .unwrap_or((code.trim_end_matches(']'), ""));
    if !name.eq_ignore_ascii_case("MODIFIED") {
        return Some(BTreeSet::new());
    }
    let uids = uid_set(set.strip_suffix(']')?).ok()?;
    Some(uids.into_iter().collect())
}

/// What became of one message of a batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Pending,
    /// The STORE may have reached the server and nobody has looked since.
    Uncertain,
    /// This run changed the read state.
    Done,
    AlreadySet,
    /// The read state is the wanted one, but the answer that would prove who
    /// set it is missing.
    Unproven,
    /// The server did not change it.
    Unapplied,
    /// Someone else changed the message or moved it, so it was left alone.
    Changed,
    /// The mailbox was gone before a STORE could be sent.
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Invalid;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawBatch")]
pub struct Batch {
    intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before: Option<Observed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reply: Option<Reply>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after: Option<Observed>,
    /// The mailbox no longer exists under its UIDVALIDITY, so nobody can look
    /// at its messages again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    gone: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBatch {
    intent: Intent,
    #[serde(default)]
    before: Option<Observed>,
    #[serde(default)]
    reply: Option<Reply>,
    #[serde(default)]
    after: Option<Observed>,
    #[serde(default)]
    gone: bool,
}
impl TryFrom<RawBatch> for Batch {
    type Error = &'static str;
    fn try_from(raw: RawBatch) -> Result<Self, Self::Error> {
        let replay = || {
            let mut batch = Self::new(raw.intent)?;
            if let Some(before) = raw.before {
                batch.prepare(before)?;
            }
            if let Some(reply) = raw.reply {
                batch.answer(reply)?;
            }
            if let Some(after) = raw.after {
                batch.observe(after)?;
            }
            if raw.gone {
                batch.lose_mailbox()?;
            }
            Ok::<_, Invalid>(batch)
        };
        replay().map_err(|Invalid| "Invalid read state batch")
    }
}
impl Batch {
    pub fn new(intent: Intent) -> Result<Self, Invalid> {
        if !intent.valid() {
            return Err(Invalid);
        }
        Ok(Self {
            intent,
            before: None,
            reply: None,
            after: None,
            gone: false,
        })
    }
    pub fn intent(&self) -> &Intent {
        &self.intent
    }
    fn accepts(&self, observed: &Observed, versioned: bool) -> bool {
        observed.identity == self.intent.mailbox
            && observed.messages.iter().all(|(uid, m)| {
                let want = self.intent.messages.get(uid);
                want.is_some_and(|want| want.gmail.is_some() == m.gmail.is_some())
                    && m.valid()
                    && m.modseq.is_some() == versioned
            })
    }
    /// Records the last look before the STORE. Saved before the STORE is sent.
    pub fn prepare(&mut self, before: Observed) -> Result<(), Invalid> {
        if self.before.is_some() || self.gone || !self.accepts(&before, self.intent.conditional) {
            return Err(Invalid);
        }
        self.before = Some(before);
        Ok(())
    }
    pub fn answer(&mut self, reply: Reply) -> Result<(), Invalid> {
        let targets = self.targets();
        let known = match &reply {
            Reply::Lost => true,
            Reply::Tagged {
                modified, updated, ..
            } => modified
                .iter()
                .chain(updated.keys())
                .all(|u| targets.contains(u)),
        };
        if targets.is_empty() || self.reply.is_some() || !known {
            return Err(Invalid);
        }
        self.reply = Some(reply);
        Ok(())
    }
    pub fn observe(&mut self, after: Observed) -> Result<(), Invalid> {
        // The mailbox may have stopped keeping mod-sequences since the STORE.
        let versioned = self.intent.conditional && after.highest.is_some();
        if self.reply.is_none() || self.settled() || !self.accepts(&after, versioned) {
            return Err(Invalid);
        }
        self.after = Some(after);
        Ok(())
    }
    /// Ends the batch because its mailbox is gone, either before the STORE or
    /// before anyone looked at what it did.
    pub fn lose_mailbox(&mut self) -> Result<(), Invalid> {
        if self.settled() || self.prepared() && !self.answered() {
            return Err(Invalid);
        }
        self.gone = true;
        Ok(())
    }
    pub fn prepared(&self) -> bool {
        self.before.is_some()
    }
    pub fn answered(&self) -> bool {
        self.reply.is_some()
    }
    /// Nothing is left to send or to look up.
    pub fn settled(&self) -> bool {
        self.gone || self.after.is_some() || self.prepared() && self.targets().is_empty()
    }
    pub fn uncertain(&self) -> bool {
        self.prepared() && !self.settled()
    }
    /// The messages that were still what the run expected right before the
    /// STORE. Only these are part of it. One that changed during the look is
    /// not: its MODSEQ would hide an edit of a message fetched before it.
    pub fn targets(&self) -> BTreeSet<Uid> {
        let highest = self.before.as_ref().and_then(|b| b.highest);
        self.intent
            .messages
            .iter()
            .filter(|(uid, want)| {
                self.now(uid).is_some_and(|now| {
                    now.metadata == want.metadata
                        && now.gmail == want.gmail
                        && now.modseq <= highest
                        && (want.modseq.is_none() || now.modseq == want.modseq)
                })
            })
            .map(|(uid, _)| *uid)
            .collect()
    }
    fn now(&self, uid: &Uid) -> Option<&Version> {
        self.before.as_ref()?.messages.get(uid)
    }
    /// The STORE for the targets. One `UNCHANGEDSINCE` covers them all: their
    /// MODSEQs are at most the HIGHESTMODSEQ from before the look, and any
    /// later edit gets one above it.
    pub fn command(&self) -> Option<String> {
        let targets = self.targets();
        if targets.is_empty() {
            return None;
        }
        let set: Vec<_> = targets.iter().map(|u| u.get().to_string()).collect();
        let sign = match self.intent.goal {
            Goal::Read => '+',
            Goal::Unread => '-',
        };
        let since = targets
            .iter()
            .filter_map(|uid| self.now(uid)?.modseq)
            .max()
            .map(|m| format!("(UNCHANGEDSINCE {}) ", m.get()))
            .unwrap_or_default();
        Some(format!(
            "UID STORE {} {since}{sign}FLAGS (\\Seen)",
            set.join(",")
        ))
    }
    pub fn marks(&self) -> BTreeMap<Uid, Mark> {
        let targets = self.targets();
        self.intent
            .messages
            .iter()
            .map(|(uid, want)| {
                let mark = if !self.prepared() {
                    if self.gone { Mark::Gone } else { Mark::Pending }
                } else if targets.contains(uid) {
                    self.mark(uid, want)
                } else if self.intent.goal == Goal::Read
                    && self.now(uid).is_some_and(|now| {
                        now.same_message(want)
                            && self
                                .intent
                                .reached(&want.metadata.flags, &now.metadata.flags)
                    })
                {
                    Mark::AlreadySet
                } else {
                    Mark::Changed
                };
                (*uid, mark)
            })
            .collect()
    }
    fn mark(&self, uid: &Uid, want: &Version) -> Mark {
        let Some(reply) = &self.reply else {
            return Mark::Uncertain;
        };
        let (accepted, refused) = match reply {
            Reply::Tagged {
                status, modified, ..
            } => (*status == TaggedStatus::Ok, modified.contains(uid)),
            Reply::Lost => (false, false),
        };
        let Some(after) = &self.after else {
            return match (self.gone, refused) {
                (false, _) => Mark::Uncertain,
                (true, true) => Mark::Changed,
                (true, false) => Mark::Unproven,
            };
        };
        let now = after.messages.get(uid).filter(|m| m.same_message(want));
        let reached =
            now.is_some_and(|m| is_read(&m.metadata.flags) == (self.intent.goal == Goal::Read));
        match (accepted, reached) {
            _ if refused || now.is_none() => Mark::Changed,
            (true, true) => Mark::Done,
            (true, false) => Mark::Changed,
            (false, true) => Mark::Unproven,
            (false, false) => Mark::Unapplied,
        }
    }
    /// The messages this batch marked as read and whose MODSEQ still was the
    /// one its STORE set. Only these can be compared with a later state.
    fn proven(&self) -> BTreeMap<Uid, Version> {
        let (Some(Reply::Tagged { updated, .. }), Some(after)) = (&self.reply, &self.after) else {
            return BTreeMap::new();
        };
        self.marks()
            .into_iter()
            .filter(|(_, mark)| *mark == Mark::Done)
            .filter_map(|(uid, _)| {
                let now = after.messages.get(&uid)?;
                let own = now.modseq.is_some() && now.modseq.as_ref() == updated.get(&uid);
                let want = &self.intent.messages[&uid].metadata.flags;
                (own && self.intent.reached(want, &now.metadata.flags)).then(|| (uid, now.clone()))
            })
            .collect()
    }
}

/// Why Undo leaves the read state of a message as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Skipped {
    /// The message changed after the run marked it, so its read state may be
    /// a later choice.
    ChangedLater,
    /// It left the folder the run marked it in.
    Moved,
    /// The run has no proof that it marked the message itself.
    Unproven,
    /// The answer to the Undo was lost, so nothing proves whether it or
    /// someone else set the message back to unread.
    UndoUnproven,
    /// The server did not set the message back to unread.
    Unapplied,
    /// Another run that has not ended may still change it.
    Unfinished,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Undo {
    pub receipt: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skipped: BTreeMap<Skipped, usize>,
    pub batches: Vec<Batch>,
}
/// The read state part of one run. Since schema 38.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    /// Whether every mailbox involved offered persistent mod-sequences at the
    /// preview. Without them the run cannot be undone, and the user confirmed
    /// that.
    pub conditional: bool,
    /// Empty until the messages are filed, unless they stay in the inbox.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub batches: Vec<Batch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo: Option<Undo>,
}
impl Part {
    pub fn uncertain(&self) -> bool {
        let undo = self.undo.iter().flat_map(|u| &u.batches);
        self.batches.iter().chain(undo).any(Batch::uncertain)
    }
    /// An Undo of the read state that has begun and not ended.
    pub fn undoing(&self) -> Option<&Undo> {
        self.undo
            .as_ref()
            .filter(|u| !u.batches.iter().all(Batch::settled))
    }
    /// The keys of the messages an unfinished Undo may still change.
    pub fn undo_keys(&self) -> Option<Vec<String>> {
        let undo = self.undoing()?;
        Some(
            undo.batches
                .iter()
                .flat_map(|b| {
                    let mailbox = &b.intent.mailbox;
                    b.intent.messages.keys().map(|uid| {
                        message_id(
                            &mailbox.name.decoded,
                            mailbox.uidvalidity.get(),
                            uid.get(),
                            &None,
                        )
                    })
                })
                .collect(),
        )
    }
}

/// What the user approved about a preview.
pub(crate) struct Approval<'a> {
    pub receipt: &'a str,
    /// Set when the user confirmed that the read state cannot be undone.
    pub without_undo: bool,
}
impl<'a> From<&'a str> for Approval<'a> {
    fn from(receipt: &'a str) -> Self {
        Self {
            receipt,
            without_undo: false,
        }
    }
}
impl<'a> From<&'a String> for Approval<'a> {
    fn from(receipt: &'a String) -> Self {
        receipt.as_str().into()
    }
}
impl Approval<'_> {
    /// Whether this approves exactly `receipt`, and the missing Undo when the
    /// run marks messages as read without one.
    pub(crate) fn covers(&self, receipt: &str, undo: Option<bool>) -> bool {
        use subtle::ConstantTimeEq;
        self.without_undo == (undo == Some(false))
            && bool::from(receipt.as_bytes().ct_eq(self.receipt.as_bytes()))
    }
}

/// Filing and read state are undone separately.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UndoPart {
    #[default]
    Filing,
    ReadState,
}

/// What an Undo of the read state would change. Its receipt binds the saved
/// state, so any later change needs a fresh preview.
#[derive(Debug, Serialize)]
pub struct UndoPreview {
    pub run: String,
    #[serde(skip)]
    pub batches: Vec<Batch>,
    pub messages: Vec<super::Affected>,
    pub skipped: BTreeMap<Skipped, usize>,
    pub receipt: String,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Summary {
    /// See `Part::conditional`.
    pub undo_possible: bool,
    pub marked: usize,
    pub already_read: usize,
    pub unproven: usize,
    pub unapplied: usize,
    pub changed: usize,
    pub pending: usize,
    pub uncertain: usize,
    /// How many messages Undo may set back to unread.
    pub undoable: usize,
    pub undo: Option<UndoSummary>,
}
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct UndoSummary {
    pub restored: usize,
    pub skipped: BTreeMap<Skipped, usize>,
    pub pending: usize,
    pub uncertain: usize,
}

/// A run of either journal, as far as its read state part needs it.
pub trait MarksRead {
    fn plan(&self) -> &Plan;
    fn part(&self) -> Option<&Part>;
    fn part_mut(&mut self) -> Option<&mut Part>;
    fn status(&self) -> Status;
    fn filing_undone(&self) -> bool;
    /// Whether every message verifiably reached its place.
    fn filed(&self) -> bool;
    /// The filed messages in the mailbox each batch left them in.
    fn places(&self) -> Vec<(MailboxIdentity, BTreeMap<Uid, Version>)>;

    /// The batches that mark the filed messages, one for each filing batch
    /// with unread messages.
    fn intents(&self) -> Vec<Intent> {
        let conditional = self.part().is_some_and(|p| p.conditional);
        self.places()
            .into_iter()
            .map(|(mailbox, messages)| Intent {
                goal: Goal::Read,
                conditional,
                mailbox,
                messages: unread(messages),
            })
            .filter(|intent| !intent.messages.is_empty())
            .collect()
    }
    /// Whether the run looked at a message to mark it.
    fn read_begun(&self) -> bool {
        self.part()
            .is_some_and(|p| p.undo.is_some() || p.batches.iter().any(Batch::prepared))
    }
    /// Whether nothing is left to mark. An Undo gives up what was left.
    fn marked(&self) -> bool {
        self.part().is_none_or(|part| {
            part.undo.is_some()
                || part.batches.iter().all(Batch::settled)
                    && (keeps(self.plan())
                        || self.filed() && part.batches.len() == self.intents().len())
        })
    }
    /// The status of the whole forward run, given that of its filing.
    fn with_marks(&self, filing: Status) -> Status {
        match self.part() {
            Some(part) if filing == Status::Complete => {
                if part.batches.iter().any(Batch::uncertain) {
                    Status::Uncertain
                } else if self.marked() {
                    Status::Complete
                } else {
                    Status::Stopped
                }
            }
            _ => filing,
        }
    }
    /// The marked messages of each batch that Undo can prove unchanged.
    fn proven(&self) -> Vec<(MailboxIdentity, BTreeMap<Uid, Version>)> {
        self.part()
            .filter(|p| p.conditional)
            .into_iter()
            .flat_map(|p| &p.batches)
            .map(|b| (b.intent.mailbox.clone(), b.proven()))
            .filter(|(_, messages)| !messages.is_empty())
            .collect()
    }
    /// Whether an Undo of the read state may start. Undoing the filing gives
    /// the messages new places, so it has to come second.
    fn read_undoable(&self) -> bool {
        self.part()
            .is_some_and(|p| p.undo.is_none() && !p.uncertain())
            && !self.filing_undone()
            && matches!(
                self.status(),
                Status::Complete | Status::Stopped | Status::Conflict
            )
            && !self.proven().is_empty()
    }
    fn read_summary(&self) -> Option<Summary> {
        let part = self.part()?;
        let planned = &self.plan().changes;
        let mut s = Summary {
            undo_possible: part.conditional,
            already_read: planned.iter().filter(|c| is_read(&c.flags)).count(),
            undoable: self.proven().iter().map(|(_, m)| m.len()).sum(),
            ..Default::default()
        };
        for mark in part.batches.iter().flat_map(|b| b.marks().into_values()) {
            *match mark {
                Mark::Pending => continue,
                Mark::Uncertain => &mut s.uncertain,
                Mark::Done => &mut s.marked,
                Mark::AlreadySet => &mut s.already_read,
                Mark::Unproven => &mut s.unproven,
                Mark::Unapplied => &mut s.unapplied,
                Mark::Changed | Mark::Gone => &mut s.changed,
            } += 1;
        }
        s.pending = planned.len()
            - (s.marked + s.already_read + s.unproven + s.unapplied + s.changed + s.uncertain);
        s.undo = part.undo.as_ref().map(|undo| {
            let mut u = UndoSummary {
                skipped: undo.skipped.clone(),
                ..Default::default()
            };
            for mark in undo.batches.iter().flat_map(|b| b.marks().into_values()) {
                let reason = match mark {
                    Mark::Pending => {
                        u.pending += 1;
                        continue;
                    }
                    Mark::Uncertain => {
                        u.uncertain += 1;
                        continue;
                    }
                    Mark::Done => {
                        u.restored += 1;
                        continue;
                    }
                    Mark::Unproven => Skipped::UndoUnproven,
                    Mark::Unapplied => Skipped::Unapplied,
                    Mark::AlreadySet | Mark::Changed => Skipped::ChangedLater,
                    Mark::Gone => Skipped::Moved,
                };
                *u.skipped.entry(reason).or_default() += 1;
            }
            u
        });
        Some(s)
    }
    /// The changed messages and the batches of the part that is running now,
    /// or None while that is the filing.
    fn read_progress(&self) -> Option<(usize, usize)> {
        let part = self.part().filter(|_| !self.filing_undone())?;
        let done = self.read_summary()?;
        match (&part.undo, done.undo) {
            (Some(undo), Some(done)) => Some((done.restored, undo.batches.len())),
            _ => (!part.batches.is_empty()).then(|| (done.marked, part.batches.len())),
        }
    }
    /// The status, the changed and the restored messages of an ended run that
    /// only marked, for its summary.
    fn marks_only(&self) -> Option<(Status, usize, usize)> {
        let done = keeps(self.plan()).then(|| self.read_summary())??;
        let restored = done.undo.map_or(0, |u| u.restored);
        let status = if restored > 0 {
            Status::Undone
        } else {
            self.status()
        };
        Some((status, done.marked, restored))
    }
    fn read_part_valid(&self) -> bool {
        let Some(part) = self.part() else {
            return !self.plan().options.intent.marks_read();
        };
        let forward = if keeps(self.plan()) {
            kept(self.plan(), part)
        } else {
            part.batches.is_empty()
                || self.filed() && part.batches.iter().map(Batch::intent).eq(&self.intents())
        };
        forward
            && self.plan().options.intent.marks_read()
            && part.undo.as_ref().is_none_or(|undo| {
                let proven = self.proven();
                let mut seen = BTreeSet::new();
                part.conditional
                    && undo.receipt.len() == 64
                    && undo.receipt.bytes().all(|b| b.is_ascii_hexdigit())
                    && !undo.batches.is_empty()
                    && undo.batches.iter().all(|b| {
                        b.intent.goal == Goal::Unread
                            && b.intent.messages.iter().all(|(uid, m)| {
                                let mailbox = &b.intent.mailbox;
                                seen.insert((mailbox.name.decoded.clone(), *uid))
                                    && proven.iter().any(|(at, messages)| {
                                        at == mailbox && messages.get(uid) == Some(m)
                                    })
                            })
                    })
            })
    }
}

fn unread(mut messages: BTreeMap<Uid, Version>) -> BTreeMap<Uid, Version> {
    messages.retain(|_, m| !is_read(&m.metadata.flags));
    messages
}

/// Whether the plan leaves its messages in the inbox and only marks them.
pub fn keeps(plan: &Plan) -> bool {
    plan.options
        .intent
        .cleanup()
        .is_some_and(|c| c.placement == super::list_cleanup::Placement::Keep)
}
/// The batches of a plan that leaves its messages in the inbox.
pub fn keep_batches(
    mailbox: &MailboxIdentity,
    messages: BTreeMap<Uid, Version>,
    conditional: bool,
) -> Result<Vec<Batch>, Invalid> {
    let messages: Vec<_> = unread(messages).into_iter().collect();
    messages
        .chunks(LIMIT)
        .map(|chunk| {
            Batch::new(Intent {
                goal: Goal::Read,
                conditional,
                mailbox: mailbox.clone(),
                messages: chunk.iter().cloned().collect(),
            })
        })
        .collect()
}
/// Whether the batches mark exactly the messages of the plan.
fn kept(plan: &Plan, part: &Part) -> bool {
    let changes: BTreeMap<_, _> = plan.changes.iter().map(|c| (c.source.uid, c)).collect();
    let mut seen = BTreeSet::new();
    let known = |mailbox: &MailboxIdentity, uid: &Uid, m: &Version| {
        changes.get(&uid.get()).is_some_and(|c: &&Change| {
            c.operation == Operation::Keep
                && c.destination == c.source.folder
                && c.source.folder == mailbox.name.decoded
                && c.source.uidvalidity == mailbox.uidvalidity.get()
                && c.source.message_id_hash == m.metadata.message_id_hash
                && c.flags == m.metadata.flags
                && c.source.gmail_id.as_deref() == m.id().map(GmailId::as_str)
                && (m.gmail.as_ref()).is_none_or(|g| c.original_labels == g.labels)
        })
    };
    part.batches.iter().all(|b| {
        let i = &b.intent;
        i.goal == Goal::Read
            && i.conditional == part.conditional
            && i.messages
                .iter()
                .all(|(uid, m)| seen.insert(*uid) && known(&i.mailbox, uid, m))
    }) && seen.len() == plan.changes.len()
        && !seen.is_empty()
}

#[cfg(test)]
mod tests;
