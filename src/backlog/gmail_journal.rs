use super::{
    Affected, Operation, Options, Plan,
    gmail_label::{GmailId, INBOX, LabelBatch, Outcome, Snapshot, StepKind},
    imap_move::{MailboxIdentity, Purpose, Uid},
    protocol::{Closure, SavedPlan, Status},
    read_state::{MarksRead, Part, Version, keeps},
    retention,
};
use crate::{
    census::{AccountId, AccountState, CensusError, CensusKeys},
    rules::proof::Proof,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const HISTORY: usize = super::protocol::HISTORY;
pub const BATCHES: usize = super::protocol::BATCHES;
pub const SEMANTICS: &str = "gmail-label-readback/v1";
pub const LIMITATIONS: &str = "Explicit synthetic loopback Gmail X-GM-EXT-1 source only. Saved workspace evidence is installed separately. Execution resolves each message by X-GM-MSGID under the discovered All Mail UIDVALIDITY, adds the destination label, reads it back, then separately removes only Inbox and reads back. It never replaces the label set, expunges, or creates labels. It changes only Seen, and only when the plan marks messages as read. It moves messages to Trash with UID MOVE and never empties Trash. Gmail offers no conditional label store, so another client can change labels or flags after the final read. Local locks do not exclude other clients. A label store whose acknowledgment is lost stays uncertain and is never retried. Undo reverses only this run's applied label deltas and keeps later labels and flags; it is not snapshot rollback. Google label semantics are unverified fixture assumptions. Restored accounts remain held.";

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    pub runs: Vec<Run>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub summaries: Vec<retention::Summary>,
}
impl Journal {
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty() && self.summaries.is_empty()
    }
    /// Q27 retention, as for MOVE runs in `protocol::Journal::compact`.
    pub fn compact(&mut self, now: u64) -> bool {
        let mut changed = false;
        for run in &mut self.runs {
            if run.completed_at.is_none() && run.finished() {
                run.completed_at = Some(now);
                changed = true;
            }
            // An Undo that an older version began has no date. Only a scan from
            // now on proves where its messages are.
            if run.undo_receipt.is_some()
                && run.undo_started_at.is_none()
                && run.completed_at.is_none()
                && run.closed.is_none()
            {
                run.undo_started_at = Some(now);
                changed = true;
            }
        }
        let (expired, kept): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.runs).into_iter().partition(|r| {
                r.finished()
                    && r.completed_at
                        .is_some_and(|c| !retention::undo_open(Some(c), now))
            });
        self.runs = kept;
        for run in expired {
            self.summaries
                .push(run.summary(run.completed_at.expect("expired run"), now));
            changed = true;
        }
        changed
    }
    pub fn deadlines(&self, now: u64) -> Vec<retention::Deadline> {
        self.runs.iter().map(|r| r.deadline(now)).collect()
    }
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reverse {
    pub forward: usize,
    pub batch: LabelBatch,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub id: String,
    pub receipt: String,
    pub plan: SavedPlan,
    pub status: Status,
    pub stop_requested: bool,
    pub batches: Vec<LabelBatch>,
    pub reverse: Vec<Reverse>,
    pub undo_receipt: Option<String>,
    pub undo_conflicts: usize,
    /// See `protocol::Run::completed_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<u64>,
    /// When Undo began and gave up the batches that had not run. Since schema 35.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_started_at: Option<u64>,
    /// See `protocol::Run::closed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<Closure>,
    /// See `protocol::Run::read`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<Part>,
}
impl MarksRead for Run {
    fn plan(&self) -> &Plan {
        &self.plan.filing
    }
    fn part(&self) -> Option<&Part> {
        self.read.as_ref()
    }
    fn part_mut(&mut self) -> Option<&mut Part> {
        self.read.as_mut()
    }
    fn status(&self) -> Status {
        self.status
    }
    fn filing_undone(&self) -> bool {
        self.undo_receipt.is_some()
    }
    fn filed(&self) -> bool {
        keeps(&self.plan.filing)
            || !self.batches.is_empty() && self.batches.iter().all(LabelBatch::verified)
    }
    fn places(&self) -> Vec<(MailboxIdentity, BTreeMap<Uid, Version>)> {
        self.batches
            .iter()
            .map(|b| {
                let filed = b.filed().into_iter().map(|(uid, m)| (uid, m.into()));
                (b.intent().context().clone(), filed.collect())
            })
            .collect()
    }
}
impl Run {
    /// Gmail deletes messages in Trash long before the usual window closes,
    /// counted from the first of them.
    pub fn deadline(&self, now: u64) -> retention::Deadline {
        if self.plan.filing.options.intent.trashes() {
            let first = self.batches.iter().filter_map(LabelBatch::trashed_at).min();
            retention::Deadline::in_trash(&self.id, self.completed_at, first, now)
        } else {
            retention::Deadline::of(&self.id, self.completed_at, now)
        }
    }
    pub fn stamp(&mut self, now: u64) {
        if self.completed_at.is_none() && matches!(self.status, Status::Complete | Status::Undone) {
            self.completed_at = Some(now);
        }
    }
    fn summary(&self, completed_at: u64, now: u64) -> retention::Summary {
        let (status, applied, restored) =
            self.marks_only()
                .unwrap_or((self.status, self.changed(false), self.changed(true)));
        retention::Summary {
            id: self.id.clone(),
            receipt: self.receipt.clone(),
            status,
            completed_at,
            compacted_at: now,
            messages: self.plan.filing.changes.len(),
            batches: self.batches.len(),
            applied,
            restored,
            copies_removed: 0,
            folders: retention::folders(&self.plan.filing.changes),
        }
    }
    /// How many messages the run changed, or with `reverse` set back in full.
    /// Undo can reverse a part of a batch, so each message counts by itself.
    pub fn changed(&self, reverse: bool) -> usize {
        let batches = self.entries(reverse);
        batches.iter().map(|b| b.changed(reverse).len()).sum()
    }
    /// Complete, or undone with no forward effect left unknown. Observed
    /// conflicts that Undo has addressed no longer block a new run.
    pub fn finished(&self) -> bool {
        (self.status == Status::Undone
            || self.status == Status::Complete && self.undo_receipt.is_none())
            && self
                .batches
                .iter()
                .all(|b| b.all_outcomes().all(|o| o != Outcome::Uncertain))
            && self
                .read
                .as_ref()
                .is_none_or(|p| !p.uncertain() && p.undoing().is_none())
    }
    /// See `protocol::Run::settled`.
    pub fn settled(&self) -> bool {
        self.finished() || self.closed.is_some()
    }
    /// See `protocol::Run::closable`.
    pub fn closable(&self) -> bool {
        !self.settled()
            && matches!(self.status, Status::Conflict | Status::Undone)
            && self.observed_without_uncertainty()
    }
    /// See `protocol::Run::observed_without_uncertainty`.
    pub fn observed_without_uncertainty(&self) -> bool {
        self.batches
            .iter()
            .chain(self.reverse.iter().map(|r| &r.batch))
            .all(|b| b.observed() && b.all_outcomes().all(|o| o != Outcome::Uncertain))
            && !self.read.as_ref().is_some_and(Part::uncertain)
    }
    /// What this run changed on each message and has not undone itself.
    pub fn held(&self) -> BTreeMap<GmailId, Held> {
        let mut held = BTreeMap::<GmailId, Held>::new();
        for batch in self.entries(false).into_iter().chain(self.entries(true)) {
            for (index, step) in batch.steps().iter().enumerate() {
                for (uid, outcome) in batch.outcomes(index) {
                    if !outcome.applied() {
                        continue;
                    }
                    let id = batch.intent().messages()[&uid].gmail_id.clone();
                    let held = held.entry(id).or_default();
                    match step.kind {
                        StepKind::AddLabel => {
                            held.label = Some(batch.intent().destination().decoded.clone());
                        }
                        StepKind::RemoveLabel => held.label = None,
                        StepKind::RemoveInbox | StepKind::MoveToTrash => held.out_of_inbox = true,
                        StepKind::RestoreInbox | StepKind::RestoreFromTrash => {
                            held.out_of_inbox = false;
                        }
                    }
                }
            }
        }
        held
    }
    /// The messages an unsettled run may still change, or lost track of. Its
    /// Undo changes only the messages it reverses.
    pub fn claims(&self) -> BTreeSet<GmailId> {
        if self.settled() {
            return BTreeSet::new();
        }
        let planned = |uids: Option<BTreeSet<Uid>>| {
            let wanted = move |c: &&super::Change| {
                uids.as_ref()
                    .is_none_or(|u| Uid::new(c.source.uid).is_ok_and(|uid| u.contains(&uid)))
            };
            let changes = self.plan.filing.changes.iter().filter(wanted);
            changes
                .filter_map(|c| GmailId::new(c.source.gmail_id.as_deref()?))
                .collect()
        };
        if let Some(undo) = self.read.as_ref().and_then(Part::undoing) {
            let messages = undo.batches.iter().flat_map(|b| b.intent().messages.keys());
            return planned(Some(messages.copied().collect()));
        }
        if keeps(&self.plan.filing) {
            return planned(None);
        }
        let undoing = self.undo_receipt.is_some();
        let lost = self.batches.iter().filter(|_| undoing).flat_map(|b| {
            (0..b.steps().len()).flat_map(|i| {
                b.outcomes(i)
                    .into_iter()
                    .filter(|(_, o)| *o == Outcome::Uncertain)
                    .map(|(uid, _)| &b.intent().messages()[&uid])
            })
        });
        self.entries(undoing)
            .into_iter()
            .flat_map(|b| b.intent().messages().values())
            .chain(lost)
            .map(|m| m.gmail_id.clone())
            .collect()
    }
    pub fn entries(&self, reverse: bool) -> Vec<&LabelBatch> {
        if reverse {
            self.reverse.iter().map(|r| &r.batch).collect()
        } else {
            self.batches.iter().collect()
        }
    }
    pub fn entries_mut(&mut self, reverse: bool) -> Vec<&mut LabelBatch> {
        if reverse {
            self.reverse.iter_mut().map(|r| &mut r.batch).collect()
        } else {
            self.batches.iter_mut().collect()
        }
    }
}
/// The label changes of one run that it has not undone itself.
#[derive(Default)]
pub struct Held {
    label: Option<String>,
    pub out_of_inbox: bool,
}
impl Held {
    /// Whether one of the changes still shows on the message.
    fn shows(&self, labels: &BTreeSet<String>) -> bool {
        self.out_of_inbox && !labels.contains(INBOX)
            || self.label.as_ref().is_some_and(|l| labels.contains(l))
    }
}
/// What the other runs did, or may still do, to the messages of one run.
pub struct Others {
    claimed: BTreeSet<GmailId>,
    later: Vec<BTreeMap<GmailId, Held>>,
}
impl Others {
    /// Why Undo leaves this message to another run, if it does.
    pub fn keep(&self, now: &Snapshot) -> Option<Skipped> {
        if self.claimed.contains(&now.gmail_id) {
            return Some(Skipped::Unfinished);
        }
        self.later
            .iter()
            .any(|run| run.get(&now.gmail_id).is_some_and(|h| h.shows(&now.labels)))
            .then_some(Skipped::ChangedAgain)
    }
}
#[derive(Serialize)]
pub struct Preview {
    pub operation: Run,
    pub receipt: String,
    pub saved: crate::rules::workspace::ProofPreview,
    pub execution: Proof,
    /// Destinations excluded as `missing_label`. Label provisioning creates
    /// those that are not blocked; no label store creates labels.
    pub missing_labels: Vec<MissingLabel>,
    pub limitations: &'static str,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MissingLabel {
    pub name: String,
    pub messages: usize,
    /// Why creating it is refused, or none when label provisioning can.
    pub blocked: Option<crate::census::folder_provisioning::Failure>,
}
/// Why Undo leaves a whole message as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Skipped {
    /// The run never recorded what became of it.
    Unresolved,
    /// Nothing proves that the run and not someone else moved it.
    Unproven,
    /// Someone took the run's label off, so the message was filed elsewhere.
    LabelRemoved,
    BackInInbox,
    /// The message is no longer in Trash.
    LeftTrash,
    /// Another run that has not ended may still change the message.
    Unfinished,
    /// A later run changed the message, and its change still holds.
    ChangedAgain,
    /// The message, its mailbox or the label is no longer the recorded one.
    Unrecognized,
}
#[derive(Serialize)]
pub struct UndoPreview {
    pub run: String,
    pub reverse: Vec<Reverse>,
    pub conflicts: usize,
    /// How many of `conflicts` stay as they are for each reason.
    pub skipped: BTreeMap<Skipped, usize>,
    pub messages: Vec<Affected>,
    pub receipt: String,
    pub limitations: &'static str,
}

/// Per-step outcomes of every run for display: run id, then batches, then
/// steps, then UID to outcome.
pub fn outcomes(journal: &Journal) -> serde_json::Value {
    let batches = |batches: Vec<&LabelBatch>| {
        batches
            .iter()
            .map(|b| {
                (0..b.steps().len())
                    .map(|i| b.outcomes(i))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    journal
        .runs
        .iter()
        .map(|r| {
            (
                r.id.clone(),
                serde_json::json!({"forward": batches(r.entries(false)), "reverse": batches(r.entries(true))}),
            )
        })
        .collect::<serde_json::Map<_, _>>()
        .into()
}

const EXCLUDED: &[&str] = &[
    "revision",
    "protocol_backlog",
    "gmail_backlog",
    "label_provisioning",
];
pub(crate) const MATERIAL_V1: &[u8] = b"mailroom/gmail-backlog-material/v1";
/// See `protocol::material`: v3 leaves out the census.
pub fn material(state: &AccountState, keys: &CensusKeys) -> Result<String, String> {
    super::protocol::material_as(
        state,
        keys,
        &[EXCLUDED, &["census"]].concat(),
        b"mailroom/gmail-backlog-material/v3",
    )
}
/// See `protocol::material_legacy`.
pub(crate) fn material_legacy(state: &AccountState, keys: &CensusKeys) -> Vec<String> {
    [
        b"mailroom/gmail-backlog-material/v2".as_slice(),
        MATERIAL_V1,
    ]
    .iter()
    .filter_map(|purpose| super::protocol::material_as(state, keys, EXCLUDED, purpose).ok())
    .collect()
}

pub fn outcome(run: &Run, reverse: bool) -> Status {
    if reverse {
        filing_outcome(run, true)
    } else {
        run.with_marks(filing_outcome(run, false))
    }
}
/// The outcome of the label steps alone.
pub(crate) fn filing_outcome(run: &Run, reverse: bool) -> Status {
    if !reverse && keeps(&run.plan.filing) {
        return Status::Complete;
    }
    let entries = run.entries(reverse);
    if entries.iter().any(|b| {
        b.all_outcomes().any(|o| {
            matches!(
                o,
                Outcome::Conflict | Outcome::Changed | Outcome::Unapplied | Outcome::Unproven
            )
        })
    }) {
        Status::Conflict
    } else if entries
        .iter()
        .any(|b| b.all_outcomes().any(|o| o == Outcome::Uncertain))
    {
        Status::Uncertain
    } else if !entries.is_empty() && entries.iter().all(|b| b.verified()) {
        if reverse {
            Status::Undone
        } else {
            Status::Complete
        }
    } else {
        Status::Stopped
    }
}

fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Journal {
    /// The runs were confirmed in the order the journal keeps them.
    pub fn others(&self, id: &str) -> Others {
        Others {
            claimed: self
                .runs
                .iter()
                .filter(|r| r.id != id)
                .flat_map(Run::claims)
                .collect(),
            later: self
                .runs
                .iter()
                .skip_while(|r| r.id != id)
                .skip(1)
                .map(Run::held)
                .collect(),
        }
    }
    pub fn interrupted(&mut self) {
        for run in &mut self.runs {
            if matches!(run.status, Status::Running | Status::UndoRunning) {
                run.status = outcome(run, run.status == Status::UndoRunning);
                run.stop_requested = true;
            }
        }
    }
    pub fn validate(&self, account: &AccountId) -> Result<(), CensusError> {
        let invalid = || CensusError::Storage;
        let mut claimed = BTreeSet::new();
        if self.runs.len() > HISTORY
            || !self
                .runs
                .iter()
                .flat_map(Run::claims)
                .all(|id| claimed.insert(id))
            || self.summaries.len() > retention::SUMMARIES
        {
            return Err(invalid());
        }
        let mut ids = BTreeSet::new();
        for s in &self.summaries {
            if !ids.insert(&s.id) || !s.valid() {
                return Err(invalid());
            }
        }
        for r in &self.runs {
            if !ids.insert(&r.id) || !valid_run(r, account) {
                return Err(invalid());
            }
        }
        Ok(())
    }
}

fn valid_run(r: &Run, account: &AccountId) -> bool {
    let filing = &r.plan.filing;
    if !digest(&r.id)
        || !digest(&r.receipt)
        || r.plan.binding.account != *account
        || filing.account != account.as_str()
        || filing.provider != crate::acquisition::Provider::Gmail
        || filing.semantics != SEMANTICS
        || filing.artifact.context().account != account.as_str()
        || filing
            .changes
            .iter()
            .any(|c| matches!(c.operation, Operation::Keep) != keeps(filing))
        || filing
            .changes
            .iter()
            .any(|c| matches!(c.operation, Operation::Imap { .. }))
        || r.batches.is_empty() != keeps(filing)
        || !r.read_part_valid()
        || r.batches.len() > BATCHES
        || r.reverse.len() > r.batches.len()
        || [
            &r.plan.binding.source,
            &r.plan.binding.authority,
            &r.plan.binding.workspace,
            &r.plan.binding.material,
            &r.plan.saved_proof,
            &r.plan.execution_proof,
        ]
        .iter()
        .any(|s| !digest(s))
        || r.undo_receipt.is_none() != r.reverse.is_empty()
        || (r.undo_receipt.is_none() && r.undo_conflicts != 0)
        || r.undo_conflicts > filing.changes.len()
        || r.undo_receipt.as_ref().is_some_and(|s| !digest(s))
        || r.closed
            .as_ref()
            .is_some_and(|c| !c.valid(r.status) || !r.observed_without_uncertainty())
        || r.plan.topology.validate().is_err()
    {
        return false;
    }
    let changes: std::collections::BTreeMap<_, _> = filing
        .changes
        .iter()
        .map(|c| {
            (
                (c.source.folder.as_str(), c.source.uidvalidity, c.source.uid),
                c,
            )
        })
        .collect();
    if changes.len() != filing.changes.len() {
        return false;
    }
    let mut members = BTreeSet::new();
    let mut gmail_ids = BTreeSet::new();
    let mut count = 0;
    for b in &r.batches {
        let i = b.intent();
        if i.purpose()
            != (Purpose::Filing {
                protect_flagged: filing.options.protect_flagged,
            })
            || i.archive_only() != filing.options.intent.archives()
            || i.trashes() != filing.options.intent.trashes()
            || r.plan
                .topology
                .get(&i.context().name.decoded)
                .is_none_or(|m| m.name != i.context().name || !m.attributes.contains("\\ALL"))
            || r.plan
                .topology
                .get(&i.destination().decoded)
                .is_none_or(|m| {
                    m.name != *i.destination() || i.trashes() && !m.attributes.contains("\\TRASH")
                })
        {
            return false;
        }
        for (uid, m) in i.messages() {
            if !members.insert((i.context().uidvalidity.get(), uid.get()))
                || !gmail_ids.insert(m.gmail_id.clone())
            {
                return false;
            }
            count += 1;
            let label = &i.destination().decoded;
            let add: BTreeSet<String> = if i.archive_only() || m.labels.contains(label) {
                BTreeSet::new()
            } else {
                [label.clone()].into()
            };
            let remove: BTreeSet<String> = m
                .labels
                .iter()
                .filter(|l| l.eq_ignore_ascii_case(INBOX))
                .cloned()
                .collect();
            if !changes
                .get(&(
                    i.context().name.decoded.as_str(),
                    i.context().uidvalidity.get(),
                    uid.get(),
                ))
                .is_some_and(|c| {
                    c.source.gmail_id.as_deref() == Some(m.gmail_id.as_str())
                        && c.source.message_id_hash == m.message_id_hash
                        && c.flags == m.flags
                        && c.original_labels == m.labels
                        && c.destination == *label
                        && c.operation
                            == Operation::Gmail {
                                add: add.clone(),
                                remove: remove.clone(),
                            }
                })
            {
                return false;
            }
        }
    }
    if count != filing.changes.len() && !keeps(filing) {
        return false;
    }
    let mut reversed = BTreeSet::new();
    for rev in &r.reverse {
        let Some(f) = r.batches.get(rev.forward) else {
            return false;
        };
        let i = rev.batch.intent();
        if f.intent().trashes() {
            let restores = i.trashes()
                && i.purpose() == Purpose::ConditionalUndo
                && *i.destination() == f.intent().context().name
                && f.in_trash().is_some_and(|(trash, messages)| {
                    trash == i.context()
                        && i.messages().iter().all(|(uid, m)| {
                            messages.get(uid).is_some_and(|(before, there)| {
                                there.same_message(m)
                                    && i.restores().get(uid)
                                        == Some(&f.intent().messages()[before].user_labels())
                            })
                        })
                });
            if !restores || !reversed.insert(rev.forward) {
                return false;
            }
            continue;
        }
        if !reversed.insert(rev.forward)
            || i.purpose() != Purpose::ConditionalUndo
            || i.context() != f.intent().context()
            || i.destination() != f.intent().destination()
            || i.archive_only() != f.intent().archive_only()
        {
            return false;
        }
        let applied = |kind: StepKind| -> BTreeSet<_> {
            f.steps()
                .iter()
                .position(|s| s.kind == kind)
                .map(|at| {
                    f.outcomes(at)
                        .into_iter()
                        .filter(|(_, o)| o.applied())
                        .map(|(uid, _)| uid)
                        .collect()
                })
                .unwrap_or_default()
        };
        for (uid, m) in i.messages() {
            if f.intent()
                .messages()
                .get(uid)
                .is_none_or(|original| !original.same_message(m))
            {
                return false;
            }
        }
        for step in rev.batch.steps() {
            let forward = match step.kind {
                StepKind::RestoreInbox => StepKind::RemoveInbox,
                StepKind::RemoveLabel => StepKind::AddLabel,
                _ => return false,
            };
            let applied = applied(forward);
            if step.uids.iter().any(|u| !applied.contains(u)) {
                return false;
            }
        }
    }
    let reverse_phase = r.undo_receipt.is_some();
    !(r.status == Status::Prepared
        && (r.batches.iter().any(LabelBatch::attempted) || reverse_phase || r.read_begun())
        || matches!(
            r.status,
            Status::Prepared | Status::Running | Status::UndoRunning
        ) && r.stop_requested
        || r.status == Status::Running && reverse_phase
        || reverse_phase && r.batches.iter().any(|b| !b.observed())
        || r.status == Status::Complete && outcome(r, false) != Status::Complete
        || r.status == Status::Undone
            && (r.reverse.is_empty() || !r.reverse.iter().all(|b| b.batch.verified()))
        || r.status == Status::UndoRunning && !reverse_phase
        || r.status == Status::Complete && r.reverse.iter().any(|b| b.batch.attempted())
        || r.status == Status::Uncertain && outcome(r, reverse_phase) != Status::Uncertain
        || r.status == Status::Stopped && outcome(r, reverse_phase) != Status::Stopped)
}

pub(crate) fn project(
    state: &AccountState,
    census: &crate::census::Census,
    proof: &Proof,
    options: Options,
) -> Result<Plan, String> {
    let mut plan = Plan {
        account: census.account.as_str().into(),
        provider: crate::acquisition::Provider::Gmail,
        source: "explicit-synthetic-loopback-gmail-labels; separate installed workspace evidence"
            .into(),
        state_revision: state.revision,
        ledger_version: state.ledger.source_version.clone(),
        mailbox_revision: None,
        semantics: SEMANTICS.into(),
        artifact: proof.artifact.clone(),
        proof_gate: proof.gate.into(),
        options,
        changes: vec![],
        excluded: Default::default(),
        set_aside: vec![],
        unmatched: 0,
        review: 0,
        groups: Default::default(),
        stopped_folders: Default::default(),
        diagnostics: proof.warnings.clone(),
    };
    super::project(&mut plan, census, proof, None, state)?;
    Ok(plan)
}
