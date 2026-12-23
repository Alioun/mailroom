use super::imap_move::{
    Completion, CopyUidMapping, LIMIT, MailboxIdentity, Purpose, TaggedStatus, Uid,
};
use crate::census::folder_provisioning::ExactName;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const INBOX: &str = "\\Inbox";
const EXCLUDED: [&str; 5] = ["\\Sent", "\\Draft", "\\Drafts", "\\Spam", "\\Trash"];

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct GmailId(String);

impl GmailId {
    pub fn new(value: &str) -> Option<Self> {
        (!value.is_empty()
            && value.len() <= 20
            && value.bytes().all(|b| b.is_ascii_digit())
            && value.parse::<u64>().is_ok_and(|n| n != 0)
            && !value.starts_with('0'))
        .then(|| Self(value.into()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for GmailId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::new(&value).ok_or_else(|| serde::de::Error::custom("Invalid X-GM-MSGID"))
    }
}

/// The observed state of one message in the All Mail context. Labels are
/// decoded names; system labels keep their leading backslash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub gmail_id: GmailId,
    pub message_id_hash: String,
    pub size: u32,
    pub internal_date: String,
    pub flags: BTreeSet<String>,
    pub labels: BTreeSet<String>,
}

fn printable(value: &str, limit: usize) -> bool {
    !value.is_empty() && value.len() <= limit && !value.chars().any(char::is_control)
}

impl Snapshot {
    pub fn validate(&self) -> bool {
        printable(&self.message_id_hash, 128)
            && self.message_id_hash.bytes().all(|b| b.is_ascii_graphic())
            && printable(&self.internal_date, 64)
            && self.internal_date.is_ascii()
            && self.flags.len() <= 64
            && self.flags.iter().all(|f| {
                printable(f, 128)
                    && f.bytes()
                        .all(|b| b.is_ascii_graphic() && !b"(){%*\"".contains(&b))
                    && !f.eq_ignore_ascii_case("\\Recent")
            })
            && Self::valid_labels(&self.labels)
    }
    pub(super) fn valid_labels(labels: &BTreeSet<String>) -> bool {
        labels.len() <= 128 && labels.iter().all(|l| printable(l, 1024))
    }
    /// The labels the user or a filter set, without Gmail's own.
    pub fn user_labels(&self) -> BTreeSet<String> {
        let own = self.labels.iter().filter(|l| !l.starts_with('\\'));
        own.cloned().collect()
    }
    pub fn metadata(&self) -> super::imap_move::Metadata {
        super::imap_move::Metadata {
            message_id_hash: self.message_id_hash.clone(),
            size: self.size,
            internal_date: self.internal_date.clone(),
            flags: self.flags.clone(),
        }
    }
    pub fn same_message(&self, other: &Self) -> bool {
        self.gmail_id == other.gmail_id
            && self.message_id_hash == other.message_id_hash
            && self.size == other.size
            && self.internal_date == other.internal_date
    }
    fn protected(&self, protect_flagged: bool) -> bool {
        self.flags.iter().any(|f| {
            f.eq_ignore_ascii_case("\\Deleted")
                || f.eq_ignore_ascii_case("\\Draft")
                || (protect_flagged && f.eq_ignore_ascii_case("\\Flagged"))
        }) || self
            .labels
            .iter()
            .any(|l| EXCLUDED.iter().any(|e| l.eq_ignore_ascii_case(e)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawIntent")]
pub struct LabelIntent {
    purpose: Purpose,
    context: MailboxIdentity,
    destination: ExactName,
    messages: BTreeMap<Uid, Snapshot>,
    #[serde(default, skip_serializing_if = "is_false")]
    archive_only: bool,
    /// Whether the messages move into or out of Trash. Since schema 38.
    #[serde(default, skip_serializing_if = "is_false")]
    trash: bool,
    /// The user labels each message had before it went to Trash. They must be
    /// back after it left Trash, like the ones it showed there.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    restores: BTreeMap<Uid, BTreeSet<String>>,
}
/// What an intent does with its destination.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Label,
    Archive,
    Trash,
}
fn is_false(value: &bool) -> bool {
    !value
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawIntent {
    purpose: Purpose,
    context: MailboxIdentity,
    destination: ExactName,
    messages: BTreeMap<Uid, Snapshot>,
    #[serde(default)]
    archive_only: bool,
    #[serde(default)]
    trash: bool,
    #[serde(default)]
    restores: BTreeMap<Uid, BTreeSet<String>>,
}

impl TryFrom<RawIntent> for LabelIntent {
    type Error = &'static str;
    fn try_from(raw: RawIntent) -> Result<Self, Self::Error> {
        let target = match (raw.archive_only, raw.trash) {
            (false, false) => Target::Label,
            (true, false) if raw.destination == raw.context.name => Target::Archive,
            (false, true) => Target::Trash,
            _ => return Err("Invalid label target"),
        };
        Self::build(
            raw.purpose,
            raw.context,
            raw.destination,
            raw.messages,
            target,
        )
        .and_then(|intent| intent.restoring(raw.restores))
        .ok_or("Invalid Gmail label intent")
    }
}

pub fn user_label(name: &ExactName) -> bool {
    ExactName::from_wire(&name.wire).is_ok_and(|n| n == *name)
        && !name.decoded.starts_with('\\')
        && !name.decoded.eq_ignore_ascii_case("INBOX")
        && !name.decoded.starts_with("[Gmail]")
        && !name.decoded.split('/').any(str::is_empty)
}

impl LabelIntent {
    pub fn new(
        purpose: Purpose,
        context: MailboxIdentity,
        destination: ExactName,
        messages: BTreeMap<Uid, Snapshot>,
    ) -> Option<Self> {
        Self::build(purpose, context, destination, messages, Target::Label)
    }
    pub fn archive(
        purpose: Purpose,
        context: MailboxIdentity,
        messages: BTreeMap<Uid, Snapshot>,
    ) -> Option<Self> {
        let destination = context.name.clone();
        Self::build(purpose, context, destination, messages, Target::Archive)
    }
    /// Moves the messages from `context` to `destination`. One of the two is
    /// Trash and the other All Mail.
    pub fn trash(
        purpose: Purpose,
        context: MailboxIdentity,
        destination: ExactName,
        messages: BTreeMap<Uid, Snapshot>,
    ) -> Option<Self> {
        Self::build(purpose, context, destination, messages, Target::Trash)
    }
    /// Takes messages out of Trash to the inbox. Afterwards each must carry
    /// the user labels it shows now and the ones in `restores`.
    pub fn from_trash(
        trash: MailboxIdentity,
        all_mail: ExactName,
        messages: BTreeMap<Uid, Snapshot>,
        restores: BTreeMap<Uid, BTreeSet<String>>,
    ) -> Option<Self> {
        Self::trash(Purpose::ConditionalUndo, trash, all_mail, messages)?.restoring(restores)
    }
    fn restoring(mut self, restores: BTreeMap<Uid, BTreeSet<String>>) -> Option<Self> {
        let leaves_trash = self.trash && self.purpose == Purpose::ConditionalUndo;
        let valid = if leaves_trash {
            restores.keys().eq(self.messages.keys())
                && restores.values().all(Snapshot::valid_labels)
        } else {
            restores.is_empty()
        };
        self.restores = restores;
        valid.then_some(self)
    }
    pub fn restores(&self) -> &BTreeMap<Uid, BTreeSet<String>> {
        &self.restores
    }
    pub fn archive_only(&self) -> bool {
        self.archive_only
    }
    pub fn trashes(&self) -> bool {
        self.trash
    }
    fn build(
        purpose: Purpose,
        context: MailboxIdentity,
        destination: ExactName,
        messages: BTreeMap<Uid, Snapshot>,
        target: Target,
    ) -> Option<Self> {
        let ids: BTreeSet<_> = messages.values().map(|m| &m.gmail_id).collect();
        let valid = !messages.is_empty()
            && messages.len() <= LIMIT
            && ids.len() == messages.len()
            && match target {
                Target::Label => user_label(&destination),
                Target::Archive => destination == context.name,
                Target::Trash => {
                    destination != context.name
                        && ExactName::from_wire(&destination.wire).is_ok_and(|n| n == destination)
                }
            }
            && ExactName::from_wire(&context.name.wire).is_ok_and(|n| n == context.name)
            && messages.values().all(|m| {
                m.validate()
                    && !matches!(purpose, Purpose::Filing { protect_flagged } if m.protected(protect_flagged))
            });
        valid.then_some(Self {
            purpose,
            context,
            destination,
            messages,
            archive_only: target == Target::Archive,
            trash: target == Target::Trash,
            restores: BTreeMap::new(),
        })
    }
    pub fn purpose(&self) -> Purpose {
        self.purpose
    }
    pub fn context(&self) -> &MailboxIdentity {
        &self.context
    }
    pub fn destination(&self) -> &ExactName {
        &self.destination
    }
    pub fn messages(&self) -> &BTreeMap<Uid, Snapshot> {
        &self.messages
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    AddLabel,
    RemoveInbox,
    RestoreInbox,
    RemoveLabel,
    /// `UID MOVE` from All Mail to Trash, which takes `\Inbox` off.
    MoveToTrash,
    /// `UID MOVE` from Trash to the inbox.
    RestoreFromTrash,
}

impl StepKind {
    pub fn adds(self) -> bool {
        matches!(
            self,
            Self::AddLabel | Self::RestoreInbox | Self::RestoreFromTrash
        )
    }
    pub fn inbox(self) -> bool {
        matches!(self, Self::RemoveInbox | Self::RestoreInbox) || self.moves()
    }
    /// Whether the message gets a new UID in another mailbox.
    pub fn moves(self) -> bool {
        matches!(self, Self::MoveToTrash | Self::RestoreFromTrash)
    }
    pub fn label(self, destination: &ExactName) -> &str {
        if self.inbox() {
            INBOX
        } else {
            &destination.decoded
        }
    }
    fn order(intent: &LabelIntent) -> &'static [Self] {
        match (intent.purpose, intent.trash) {
            (Purpose::Filing { .. }, false) => &[Self::AddLabel, Self::RemoveInbox],
            (Purpose::ConditionalUndo, false) => &[Self::RestoreInbox, Self::RemoveLabel],
            (Purpose::Filing { .. }, true) => &[Self::MoveToTrash],
            (Purpose::ConditionalUndo, true) => &[Self::RestoreFromTrash],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabelReadback {
    pub identity: MailboxIdentity,
    pub messages: BTreeMap<Uid, Snapshot>,
    /// What the mailbox that a move went to shows. Found by `X-GM-MSGID`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elsewhere: Option<Box<LabelReadback>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub kind: StepKind,
    pub uids: BTreeSet<Uid>,
    attempted: bool,
    /// When a move was about to be sent. Gmail deletes messages 30 days after
    /// they reach Trash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    moved_at: Option<u64>,
    /// Which messages the server says this move took, by their UIDs before
    /// and after it. Another client's move of the same message is not in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mapping: Option<CopyUidMapping>,
    completion: Option<Completion>,
    readback: Option<LabelReadback>,
}

impl Step {
    pub fn moved_at(&self) -> Option<u64> {
        self.moved_at
    }
    /// Whether the server confirmed that this move took `uid`. In Trash the
    /// message must have the UID the server named. A restored message is
    /// looked up in All Mail, whose UIDs the server does not name.
    fn took(&self, uid: Uid, there: &LabelReadback, found: Uid) -> bool {
        self.mapping
            .as_ref()
            .is_some_and(|m| match m.pairs().get(&uid) {
                None => false,
                Some(_) if self.kind == StepKind::RestoreFromTrash => true,
                Some(to) => m.uidvalidity() == there.identity.uidvalidity && *to == found,
            })
    }
    pub fn attempted(&self) -> bool {
        self.attempted
    }
    pub fn completion(&self) -> Option<&Completion> {
        self.completion.as_ref()
    }
    pub fn readback(&self) -> Option<&LabelReadback> {
        self.readback.as_ref()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Pending,
    Verified,
    Changed,
    Unapplied,
    Uncertain,
    Conflict,
    /// The message is where the step would have put it, but nothing proves
    /// that this run and not another client moved it.
    Unproven,
}

impl Outcome {
    /// The step's own label delta is attributable to this run.
    pub fn applied(self) -> bool {
        matches!(self, Self::Verified | Self::Changed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invalid {
    Bounds,
    Phase,
    Identity,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawBatch")]
pub struct LabelBatch {
    intent: LabelIntent,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBatch {
    intent: LabelIntent,
    steps: Vec<Step>,
}

impl TryFrom<RawBatch> for LabelBatch {
    type Error = &'static str;
    fn try_from(raw: RawBatch) -> Result<Self, Self::Error> {
        let plan = raw
            .steps
            .iter()
            .map(|s| (s.kind, s.uids.clone()))
            .collect::<Vec<_>>();
        let mut batch = Self::with_steps(raw.intent, plan).map_err(|_| "Invalid label steps")?;
        for (index, step) in raw.steps.into_iter().enumerate() {
            if !step.attempted {
                if step.moved_at.is_some()
                    || step.mapping.is_some()
                    || step.completion.is_some()
                    || step.readback.is_some()
                {
                    return Err("Evidence precedes attempt");
                }
                continue;
            }
            let moves = batch.steps[index].kind.moves();
            if step.moved_at.is_some() != moves {
                return Err("Invalid move time");
            }
            batch
                .begin_attempt(index, step.moved_at.unwrap_or_default())
                .map_err(|_| "Invalid attempt")?;
            if let Some(mapping) = step.mapping {
                batch
                    .record_mapping(index, mapping)
                    .map_err(|_| "Invalid mapping")?;
            }
            if let Some(completion) = step.completion {
                batch
                    .record_completion(index, completion)
                    .map_err(|_| "Invalid completion")?;
            }
            if let Some(readback) = step.readback {
                batch
                    .observe(index, readback)
                    .map_err(|_| "Invalid readback")?;
            }
        }
        Ok(batch)
    }
}

impl LabelBatch {
    /// Approval-time steps: add the destination label where it is missing, then
    /// remove only Inbox where it is present.
    pub fn forward(intent: LabelIntent) -> Result<Self, Invalid> {
        if intent.trash {
            return Self::moving(intent, StepKind::MoveToTrash);
        }
        let label = &intent.destination.decoded;
        let add = intent
            .messages
            .iter()
            .filter(|(_, m)| !intent.archive_only && !m.labels.contains(label))
            .map(|(u, _)| *u)
            .collect();
        let remove = intent
            .messages
            .iter()
            .filter(|(_, m)| m.labels.contains(INBOX))
            .map(|(u, _)| *u)
            .collect();
        Self::with_steps(
            intent,
            vec![(StepKind::AddLabel, add), (StepKind::RemoveInbox, remove)],
        )
    }

    /// Reverse steps over the current state: restore Inbox, then remove the
    /// label this run added.
    pub fn reverse(
        intent: LabelIntent,
        restore: BTreeSet<Uid>,
        remove: BTreeSet<Uid>,
    ) -> Result<Self, Invalid> {
        Self::with_steps(
            intent,
            vec![
                (StepKind::RestoreInbox, restore),
                (StepKind::RemoveLabel, remove),
            ],
        )
    }

    /// Moves messages out of Trash again. Their labels are the ones they had
    /// before, without `\Inbox`.
    pub fn from_trash(intent: LabelIntent) -> Result<Self, Invalid> {
        Self::moving(intent, StepKind::RestoreFromTrash)
    }
    fn moving(intent: LabelIntent, kind: StepKind) -> Result<Self, Invalid> {
        let uids = intent.messages.keys().copied().collect();
        Self::with_steps(intent, vec![(kind, uids)])
    }

    fn with_steps(
        intent: LabelIntent,
        plan: Vec<(StepKind, BTreeSet<Uid>)>,
    ) -> Result<Self, Invalid> {
        let order = StepKind::order(&intent);
        let plan: Vec<_> = plan.into_iter().filter(|(_, u)| !u.is_empty()).collect();
        let mut position = 0;
        let mut covered = BTreeSet::new();
        for (kind, uids) in &plan {
            if intent.archive_only && matches!(kind, StepKind::AddLabel | StepKind::RemoveLabel) {
                return Err(Invalid::Phase);
            }
            let Some(at) = order[position..].iter().position(|k| k == kind) else {
                return Err(Invalid::Phase);
            };
            position += at + 1;
            for uid in uids {
                let m = intent.messages.get(uid).ok_or(Invalid::Identity)?;
                let has = m.labels.contains(kind.label(&intent.destination));
                if has == kind.adds() {
                    return Err(Invalid::Identity);
                }
                covered.insert(*uid);
            }
        }
        if plan.is_empty() || covered.len() != intent.messages.len() {
            return Err(Invalid::Bounds);
        }
        Ok(Self {
            intent,
            steps: plan
                .into_iter()
                .map(|(kind, uids)| Step {
                    kind,
                    uids,
                    attempted: false,
                    moved_at: None,
                    mapping: None,
                    completion: None,
                    readback: None,
                })
                .collect(),
        })
    }

    pub fn intent(&self) -> &LabelIntent {
        &self.intent
    }
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }
    pub fn step(&self, kind: StepKind) -> Option<&Step> {
        self.steps.iter().find(|s| s.kind == kind)
    }

    /// The state each member of a step must have immediately before and after
    /// the step: the approved snapshot plus this run's earlier label deltas.
    pub fn expected(&self, index: usize) -> BTreeMap<Uid, (Snapshot, Snapshot)> {
        let step = &self.steps[index];
        step.uids
            .iter()
            .map(|uid| {
                let mut before = self.intent.messages[uid].clone();
                for earlier in &self.steps[..index] {
                    if earlier.uids.contains(uid) {
                        apply(&mut before, earlier.kind, &self.intent.destination);
                    }
                }
                let mut after = before.clone();
                apply(&mut after, step.kind, &self.intent.destination);
                if step.kind == StepKind::RestoreFromTrash {
                    let restores = self.intent.restores.get(uid);
                    after.labels.extend(restores.into_iter().flatten().cloned());
                }
                (*uid, (before, after))
            })
            .collect()
    }
    /// The approved messages with all label changes of this batch on them.
    pub fn filed(&self) -> BTreeMap<Uid, Snapshot> {
        let mut messages = self.intent.messages.clone();
        for step in &self.steps {
            for uid in &step.uids {
                if let Some(m) = messages.get_mut(uid) {
                    apply(m, step.kind, &self.intent.destination);
                }
            }
        }
        messages
    }

    /// `now` is kept as the time of a move.
    pub fn begin_attempt(&mut self, index: usize, now: u64) -> Result<(), Invalid> {
        if index >= self.steps.len()
            || self.steps[index].attempted
            || self.steps[..index]
                .iter()
                .any(|s| !s.attempted || s.readback.is_none())
        {
            return Err(Invalid::Phase);
        }
        let step = &mut self.steps[index];
        step.attempted = true;
        step.moved_at = step.kind.moves().then_some(now);
        Ok(())
    }

    /// The server's own list of what a move took. Saved before its answer.
    pub fn record_mapping(&mut self, index: usize, mapping: CopyUidMapping) -> Result<(), Invalid> {
        let step = self.steps.get_mut(index).ok_or(Invalid::Phase)?;
        if !step.attempted || !step.kind.moves() || step.mapping.is_some() {
            return Err(Invalid::Phase);
        }
        if step.completion.is_some() || step.readback.is_some() {
            return Err(Invalid::Phase);
        }
        if mapping.pairs().keys().any(|u| !step.uids.contains(u)) {
            return Err(Invalid::Identity);
        }
        step.mapping = Some(mapping);
        Ok(())
    }

    pub fn record_completion(
        &mut self,
        index: usize,
        completion: Completion,
    ) -> Result<(), Invalid> {
        let step = self.steps.get_mut(index).ok_or(Invalid::Phase)?;
        if !step.attempted || step.completion.is_some() || step.readback.is_some() {
            return Err(Invalid::Phase);
        }
        if let Completion::Tagged {
            code: Some(code), ..
        } = &completion
        {
            if code.len() > 16 * 1024 || !code.is_ascii() {
                return Err(Invalid::Bounds);
            }
        }
        step.completion = Some(completion);
        Ok(())
    }

    pub fn observe(&mut self, index: usize, readback: LabelReadback) -> Result<(), Invalid> {
        let step = self.steps.get_mut(index).ok_or(Invalid::Phase)?;
        if step.completion.is_none() || step.readback.is_some() {
            return Err(Invalid::Phase);
        }
        if readback.messages.keys().any(|u| !step.uids.contains(u))
            || !readback.messages.values().all(Snapshot::validate)
            || readback.elsewhere.is_some() != step.kind.moves()
            || readback.elsewhere.as_ref().is_some_and(|there| {
                there.identity.name != self.intent.destination
                    || there.elsewhere.is_some()
                    || !there.messages.values().all(|m| {
                        m.validate()
                            && (self.intent.messages.values()).any(|own| own.gmail_id == m.gmail_id)
                    })
            })
        {
            return Err(Invalid::Identity);
        }
        step.readback = Some(readback);
        Ok(())
    }

    pub fn outcomes(&self, index: usize) -> BTreeMap<Uid, Outcome> {
        let step = &self.steps[index];
        let label = step.kind.label(&self.intent.destination);
        self.expected(index)
            .into_iter()
            .map(|(uid, (before, after))| {
                let outcome = match (step.attempted, &step.completion, &step.readback) {
                    (false, _, _) => Outcome::Pending,
                    (true, Some(completion), Some(readback)) => match readback.messages.get(&uid) {
                        _ if readback.identity != self.intent.context => Outcome::Conflict,
                        here if step.kind.moves() => {
                            let elsewhere = readback.elsewhere.iter();
                            let there = elsewhere
                                .flat_map(|e| e.messages.iter().map(move |(at, m)| (e, at, m)))
                                .find(|(_, _, m)| m.same_message(&before));
                            match (here, there) {
                                (None, Some((e, at, _))) if !step.took(uid, e, *at) => {
                                    Outcome::Unproven
                                }
                                // Google documents no labels for a message in
                                // Trash, so only a restored one is compared.
                                (None, Some((_, _, m)))
                                    if m.flags == after.flags
                                        && (step.kind == StepKind::MoveToTrash
                                            || m.labels.is_superset(&after.labels)) =>
                                {
                                    Outcome::Verified
                                }
                                (None, Some(_)) => Outcome::Changed,
                                (Some(_), None) if !completion.ok() => Outcome::Unapplied,
                                _ => Outcome::Conflict,
                            }
                        }
                        None => Outcome::Conflict,
                        Some(current) if !current.same_message(&before) => Outcome::Conflict,
                        Some(current) => {
                            let delta = current.labels.contains(label) == step.kind.adds();
                            let exact =
                                current.labels == after.labels && current.flags == after.flags;
                            match completion {
                                Completion::Tagged {
                                    status: TaggedStatus::Ok,
                                    ..
                                } if delta && exact => Outcome::Verified,
                                Completion::Tagged {
                                    status: TaggedStatus::Ok,
                                    ..
                                } if delta => Outcome::Changed,
                                Completion::Tagged {
                                    status: TaggedStatus::Ok,
                                    ..
                                } => Outcome::Conflict,
                                Completion::Tagged { .. } if !delta => Outcome::Unapplied,
                                _ => Outcome::Uncertain,
                            }
                        }
                    },
                    _ => Outcome::Uncertain,
                };
                (uid, outcome)
            })
            .collect()
    }

    /// The messages this batch verifiably moved to Trash: the mailbox, and for
    /// each UID there the UID it had before and what Trash showed.
    pub fn in_trash(&self) -> Option<(&MailboxIdentity, BTreeMap<Uid, (Uid, &Snapshot)>)> {
        let step = self.steps.first()?;
        let there = step.readback.as_ref()?.elsewhere.as_ref()?;
        if step.kind != StepKind::MoveToTrash {
            return None;
        }
        let outcomes = self.outcomes(0);
        let applied = |m: &Snapshot| {
            let mut own = self.intent.messages.iter();
            own.find(|(uid, before)| outcomes[uid].applied() && before.same_message(m))
                .map(|(uid, _)| *uid)
        };
        let messages = there
            .messages
            .iter()
            .filter_map(|(uid, m)| Some((*uid, (applied(m)?, m))))
            .collect();
        Some((&there.identity, messages))
    }
    pub fn attempted(&self) -> bool {
        self.steps.iter().any(|s| s.attempted)
    }
    /// When this batch began to move messages to Trash, if one of them may
    /// have arrived there.
    pub fn trashed_at(&self) -> Option<u64> {
        let step = self.step(StepKind::MoveToTrash)?;
        let arrived = |o: &Outcome| o.applied() || *o == Outcome::Uncertain;
        step.moved_at
            .filter(|_| self.outcomes(0).values().any(arrived))
    }
    /// Every attempted step has saved readback.
    pub fn observed(&self) -> bool {
        self.steps
            .iter()
            .all(|s| !s.attempted || s.readback.is_some())
    }
    pub fn verified(&self) -> bool {
        (0..self.steps.len()).all(|i| {
            self.steps[i].attempted && self.outcomes(i).values().all(|o| *o == Outcome::Verified)
        })
    }
    /// The messages that a step of this batch verifiably changed, or with
    /// `whole` those that every step meant for them did.
    pub fn changed(&self, whole: bool) -> BTreeSet<Uid> {
        let mut steps = BTreeMap::<Uid, Vec<Outcome>>::new();
        for (uid, outcome) in (0..self.steps.len()).flat_map(|i| self.outcomes(i)) {
            steps.entry(uid).or_default().push(outcome);
        }
        steps.retain(|_, outcomes| {
            if whole {
                outcomes.iter().all(|o| *o == Outcome::Verified)
            } else {
                outcomes.iter().any(|o| o.applied())
            }
        });
        steps.into_keys().collect()
    }
    /// Steps whose readback is still missing after an attempt.
    pub fn unobserved(&self) -> Vec<usize> {
        (0..self.steps.len())
            .filter(|i| self.steps[*i].attempted && self.steps[*i].readback.is_none())
            .collect()
    }
    pub fn all_outcomes(&self) -> impl Iterator<Item = Outcome> + '_ {
        (0..self.steps.len()).flat_map(|i| self.outcomes(i).into_values())
    }
}

fn apply(snapshot: &mut Snapshot, kind: StepKind, destination: &ExactName) {
    let label = kind.label(destination).to_owned();
    if kind.adds() {
        snapshot.labels.insert(label);
    } else {
        snapshot.labels.remove(&label);
    }
}

#[cfg(test)]
mod tests;
