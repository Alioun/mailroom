//! The batch journal: how far each approved action of a review got. The file is
//! not encrypted, so it holds only IDs, times, states and reason codes. The
//! encrypted accounts hold the approvals and the results.
use super::{Reason, record_not_sent};
use crate::census::{AccountId, AccountState};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub(crate) const BATCH_FILE: &str = "subscription-batches.json";
const MAX_BATCHES: usize = 32;
const MAX_BATCH_BYTES: u64 = 1_048_576;

/// How far one action got.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum Progress {
    /// Mailroom has not contacted anyone for it.
    Waiting,
    /// Saved before Mailroom contacts anyone. Without a result in the account,
    /// nobody can tell how it ended.
    Started,
    /// The account holds the result.
    Done,
    NotSent {
        reason: Reason,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BatchAction {
    pub account: AccountId,
    /// The ID of the action's record in the account.
    pub entry: String,
    #[serde(flatten)]
    pub progress: Progress,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BatchPhase {
    /// Mailroom is saving the approvals. Nothing runs in this phase.
    Staged,
    /// Every approval is saved. Some actions may still wait.
    #[serde(alias = "partially_failed")]
    Executing,
    Completed,
    RolledBack,
    /// The batch never started, and an account still holds approvals of it.
    RollbackFailed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "StoredBatch")]
pub(crate) struct SubscriptionBatch {
    pub id: String,
    pub created_at: i64,
    /// The time of the review, which the approved messages contain. Batches from
    /// before Mailroom kept actions here have none, and nobody can continue them.
    pub as_of: Option<i64>,
    pub phase: BatchPhase,
    pub cancelled: bool,
    pub actions: Vec<BatchAction>,
    /// The records of earlier choices about the same lists that the user knew of
    /// when they approved the batch. Any other one appeared later.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known: Vec<String>,
}

/// A batch as the file holds it. Earlier versions kept one status per account.
#[derive(Deserialize)]
struct StoredBatch {
    id: String,
    created_at: i64,
    #[serde(default)]
    as_of: Option<i64>,
    phase: BatchPhase,
    #[serde(default)]
    cancelled: bool,
    #[serde(default)]
    actions: Vec<BatchAction>,
    #[serde(default)]
    known: Vec<String>,
    #[serde(default)]
    accounts: Vec<EarlierAccount>,
}
#[derive(Deserialize)]
struct EarlierAccount {
    account: AccountId,
    intent_ids: Vec<String>,
    status: EarlierStatus,
}
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum EarlierStatus {
    Staged,
    Persisted,
    Completed,
    Failed,
    RollbackFailed,
}
impl From<StoredBatch> for SubscriptionBatch {
    fn from(stored: StoredBatch) -> Self {
        let mut actions = stored.actions;
        // The accounts ran one after the other, and each one finished in the
        // file before the next began. Only the first unfinished one can have
        // contacted anyone.
        let mut reached = true;
        for account in stored.accounts {
            let progress = match stored.phase {
                BatchPhase::RolledBack | BatchPhase::RollbackFailed => Progress::NotSent {
                    reason: Reason::NotSaved,
                },
                BatchPhase::Staged => Progress::Waiting,
                BatchPhase::Completed => Progress::Done,
                BatchPhase::Executing if account.status == EarlierStatus::Completed => {
                    Progress::Done
                }
                BatchPhase::Executing if std::mem::take(&mut reached) => Progress::Started,
                BatchPhase::Executing => Progress::Waiting,
            };
            actions.extend(account.intent_ids.into_iter().map(|entry| BatchAction {
                account: account.account.clone(),
                entry,
                progress,
            }));
        }
        Self {
            id: stored.id,
            created_at: stored.created_at,
            as_of: stored.as_of,
            phase: stored.phase,
            cancelled: stored.cancelled,
            actions,
            known: stored.known,
        }
    }
}

/// When an approval given at `approved_at` ends.
pub(crate) fn approval_ends(approved_at: i64) -> i64 {
    approved_at.saturating_add(crate::confirmation::LIFETIME.as_secs() as i64)
}

/// Whether an approval given at `approved_at` still holds at `now`.
pub(crate) fn approval_holds(approved_at: i64, now: i64) -> bool {
    (approved_at..approval_ends(approved_at)).contains(&now)
}

impl SubscriptionBatch {
    /// Whether the batch still has work or something to settle.
    pub(crate) fn unfinished(&self) -> bool {
        matches!(self.phase, BatchPhase::Staged | BatchPhase::Executing)
    }
    pub(crate) fn waiting(&self) -> impl Iterator<Item = &BatchAction> {
        self.actions
            .iter()
            .filter(|a| a.progress == Progress::Waiting)
    }
    /// The IDs of the actions that `chosen` picks.
    pub(crate) fn entries(&self, chosen: impl Fn(&str) -> bool) -> BTreeSet<&str> {
        let entries = self.actions.iter().map(|a| a.entry.as_str());
        entries.filter(|id| chosen(id)).collect()
    }
    pub(crate) fn set(&mut self, entry: &str, progress: Progress) {
        for action in self.actions.iter_mut().filter(|a| a.entry == entry) {
            action.progress = progress;
        }
    }
    /// Closes the batch once nothing waits. `behind` names the accounts that
    /// Mailroom could not bring up to date, so a batch with one of them stays open.
    pub(crate) fn close(&mut self, behind: &[AccountId]) {
        if !self.unfinished()
            || self.waiting().next().is_some()
            || self.actions.iter().any(|a| behind.contains(&a.account))
        {
            return;
        }
        self.phase = match self.phase {
            BatchPhase::Staged => BatchPhase::RolledBack,
            _ => BatchPhase::Completed,
        };
    }
    /// Whether an action approved at `approved_at` may still start.
    fn continues(&self, approved_at: i64, now: i64) -> bool {
        self.phase == BatchPhase::Executing
            && self.as_of.is_some()
            && approval_holds(approved_at, now)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BatchJournal {
    pub batches: Vec<SubscriptionBatch>,
}
impl BatchJournal {
    /// The position of the last batch that names each record. Earlier versions
    /// could give a repeated approval the ID of a failed one, so only that batch
    /// says what happened to the record.
    pub(crate) fn last_batches(&self) -> BTreeMap<String, usize> {
        let mut last = BTreeMap::new();
        for (i, batch) in self.batches.iter().enumerate() {
            last.extend(batch.actions.iter().map(|a| (a.entry.clone(), i)));
        }
        last
    }
    /// Brings the journal and `account` together: an action with a result is
    /// done, and one that can no longer start is recorded as not sent. Returns
    /// whether `saved` got such a record.
    pub(crate) fn settle(
        &mut self,
        account: &AccountId,
        saved: &mut AccountState,
        now: i64,
    ) -> bool {
        let mut recorded = false;
        saved.unsubscribe.not_started.clear();
        let last = self.last_batches();
        for (b, batch) in self.batches.iter_mut().enumerate() {
            for i in 0..batch.actions.len() {
                let BatchAction {
                    account: owner,
                    entry,
                    progress,
                } = batch.actions[i].clone();
                if owner != *account {
                    continue;
                }
                let not_sent = |reason| Progress::NotSent { reason };
                if last[&entry] != b {
                    if progress == Progress::Waiting {
                        batch.actions[i].progress = not_sent(Reason::NotSaved);
                    }
                    continue;
                }
                let action = saved.unsubscribe.actions.iter().find(|a| a.id == entry);
                let approved_at = action.and_then(|a| a.events.first()).map(|e| e.at);
                let untouched = action.is_some_and(|a| a.untouched());
                if batch.phase == BatchPhase::Staged && action.is_some() {
                    batch.phase = BatchPhase::RollbackFailed;
                }
                let settled = match (progress, approved_at) {
                    (Progress::Waiting, None) => not_sent(Reason::NotSaved),
                    (Progress::Waiting, _) if batch.phase == BatchPhase::RollbackFailed => {
                        not_sent(Reason::NotSaved)
                    }
                    (Progress::Waiting | Progress::Started, Some(_)) if !untouched => {
                        Progress::Done
                    }
                    (Progress::Waiting, _) if batch.cancelled => not_sent(Reason::Cancelled),
                    (Progress::Waiting, Some(at)) if !batch.continues(at, now) => {
                        not_sent(Reason::ApprovalExpired)
                    }
                    (other, _) => other,
                };
                batch.actions[i].progress = settled;
                match settled {
                    Progress::NotSent { reason } if untouched => {
                        recorded |= record_not_sent(saved, &entry, reason, now).is_ok();
                    }
                    Progress::Waiting => {
                        saved.unsubscribe.not_started.insert(entry);
                    }
                    _ => {}
                }
            }
        }
        recorded
    }
}

pub(crate) fn journal_exists(data_dir: &Path) -> bool {
    data_dir.join(BATCH_FILE).try_exists().unwrap_or(true)
}

pub(crate) fn load_batches(data_dir: &Path) -> Result<BatchJournal, String> {
    let path = data_dir.join(BATCH_FILE);
    if !path
        .try_exists()
        .map_err(|_| "Subscription batch journal unavailable".to_owned())?
    {
        return Ok(BatchJournal::default());
    }
    let bytes = crate::acquisition::lifecycle::read_bounded(&path, MAX_BATCH_BYTES)
        .map_err(|_| "Subscription batch journal unavailable".to_owned())?;
    serde_json::from_slice(&bytes).map_err(|_| "Subscription batch journal damaged".to_owned())
}

pub(crate) fn save_batches(data_dir: &Path, journal: &BatchJournal) -> Result<(), String> {
    crate::acquisition::lifecycle::write_json(&data_dir.join(BATCH_FILE), journal)
        .map_err(|_| "Persist subscription batch journal".to_owned())
}

/// Adds a new batch. A journal nobody can read moves to another name first, so
/// it never stops new batches.
pub(crate) fn add_batch(data_dir: &Path, batch: &SubscriptionBatch) -> Result<(), String> {
    let mut journal = match load_batches(data_dir) {
        Ok(journal) => journal,
        Err(error) => {
            let kept = format!("subscription-batches.damaged-{}.json", batch.id);
            std::fs::rename(data_dir.join(BATCH_FILE), data_dir.join(kept)).map_err(|_| error)?;
            BatchJournal::default()
        }
    };
    journal.batches.push(batch.clone());
    while journal.batches.len() > MAX_BATCHES {
        let oldest = journal.batches.iter().position(|b| !b.unfinished());
        journal.batches.remove(oldest.unwrap_or(0));
    }
    save_batches(data_dir, &journal)
}

pub(crate) fn update_batch(data_dir: &Path, batch: &SubscriptionBatch) -> Result<(), String> {
    let mut journal = load_batches(data_dir)?;
    let saved = journal
        .batches
        .iter_mut()
        .find(|b| b.id == batch.id)
        .ok_or("Subscription batch missing from the journal")?;
    *saved = batch.clone();
    save_batches(data_dir, &journal)
}

/// Removes the actions of a forgotten account, then every batch without actions
/// and the file without batches.
pub(crate) fn prune_account(data_dir: &Path, account: &AccountId) -> Result<(), String> {
    let mut journal = load_batches(data_dir)?;
    let before = journal.clone();
    for batch in &mut journal.batches {
        batch.actions.retain(|a| a.account != *account);
    }
    journal.batches.retain(|b| !b.actions.is_empty());
    if journal == before {
        return Ok(());
    }
    if journal.batches.is_empty() {
        crate::acquisition::lifecycle::remove_file(&data_dir.join(BATCH_FILE))
            .map_err(|_| "Remove empty subscription batch journal".to_owned())
    } else {
        save_batches(data_dir, &journal)
    }
}
