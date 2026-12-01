use crate::census::AccountId;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub(crate) const BATCH_FILE: &str = "subscription-batches.json";
const MAX_BATCHES: usize = 32;
const MAX_BATCH_BYTES: u64 = 1_048_576;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum AccountBatchStatus {
    Staged,
    Persisted,
    Completed,
    Failed { error: String },
    RollbackFailed { error: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AccountBatchRecord {
    pub account: AccountId,
    pub intent_ids: Vec<String>,
    #[serde(flatten)]
    pub status: AccountBatchStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BatchPhase {
    Staged,
    Executing,
    Completed,
    RolledBack,
    RollbackFailed,
    PartiallyFailed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SubscriptionBatch {
    pub id: String,
    pub created_at: i64,
    pub receipt: String,
    pub phase: BatchPhase,
    pub accounts: Vec<AccountBatchRecord>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BatchJournal {
    pub batches: Vec<SubscriptionBatch>,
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

pub(crate) fn save_batch(data_dir: &Path, batch: &SubscriptionBatch) -> Result<(), String> {
    let mut journal = load_batches(data_dir)?;
    if let Some(existing) = journal
        .batches
        .iter_mut()
        .find(|entry| entry.id == batch.id)
    {
        *existing = batch.clone();
    } else {
        journal.batches.push(batch.clone());
        if journal.batches.len() > MAX_BATCHES {
            let excess = journal.batches.len() - MAX_BATCHES;
            journal.batches.drain(..excess);
        }
    }
    crate::acquisition::lifecycle::write_json(&data_dir.join(BATCH_FILE), &journal)
        .map_err(|_| "Persist subscription batch journal".to_owned())
}

/// Removes batch records belonging to a forgotten account from the unencrypted
/// batch journal, deleting empty batches (and removing the journal file if empty).
pub(crate) fn prune_account(data_dir: &Path, account: &AccountId) -> Result<(), String> {
    let path = data_dir.join(BATCH_FILE);
    if !path
        .try_exists()
        .map_err(|_| "Subscription batch journal unavailable".to_owned())?
    {
        return Ok(());
    }
    let mut journal = load_batches(data_dir)?;
    let mut changed = false;
    for batch in &mut journal.batches {
        let before = batch.accounts.len();
        batch.accounts.retain(|entry| &entry.account != account);
        if batch.accounts.len() != before {
            changed = true;
        }
    }
    let before_batches = journal.batches.len();
    journal.batches.retain(|batch| !batch.accounts.is_empty());
    if journal.batches.len() != before_batches {
        changed = true;
    }
    if !changed {
        return Ok(());
    }
    if journal.batches.is_empty() {
        crate::acquisition::lifecycle::remove_file(&path)
            .map_err(|_| "Remove empty subscription batch journal".to_owned())
    } else {
        crate::acquisition::lifecycle::write_json(&path, &journal)
            .map_err(|_| "Persist subscription batch journal".to_owned())
    }
}

pub(crate) fn persist_and_execute<T, Save, Restore, Before, Exec>(
    data_dir: &Path,
    items: &mut [T],
    batch: &mut SubscriptionBatch,
    mut save_account: Save,
    mut restore_account: Restore,
    before_execute: Before,
    mut execute_account: Exec,
) -> Result<(), String>
where
    Save: FnMut(usize, &mut T) -> Result<(), String>,
    Restore: FnMut(usize, &mut T) -> Result<(), String>,
    Before: FnOnce(),
    Exec: FnMut(usize, &mut T) -> Result<(), String>,
{
    save_batch(data_dir, batch)?;
    for idx in 0..items.len() {
        if let Err(err) = save_account(idx, &mut items[idx]) {
            let mut all_rolled_back = true;
            for rollback_idx in 0..idx {
                match restore_account(rollback_idx, &mut items[rollback_idx]) {
                    Ok(()) => {
                        batch.accounts[rollback_idx].status = AccountBatchStatus::Staged;
                    }
                    Err(restore_err) => {
                        all_rolled_back = false;
                        batch.accounts[rollback_idx].status =
                            AccountBatchStatus::RollbackFailed { error: restore_err };
                    }
                }
            }
            batch.accounts[idx].status = AccountBatchStatus::Failed { error: err };
            batch.phase = if all_rolled_back {
                BatchPhase::RolledBack
            } else {
                BatchPhase::RollbackFailed
            };
            let _ = save_batch(data_dir, batch);
            return Err(if all_rolled_back {
                "Persist exact subscription intents".into()
            } else {
                "Persist exact subscription intents failed; rollback incomplete — reconcile pending subscription intents".into()
            });
        }
        batch.accounts[idx].status = AccountBatchStatus::Persisted;
    }
    batch.phase = BatchPhase::Executing;
    save_batch(data_dir, batch)?;
    before_execute();
    for (idx, item) in items.iter_mut().enumerate() {
        match execute_account(idx, item) {
            Ok(()) => {
                batch.accounts[idx].status = AccountBatchStatus::Completed;
                save_batch(data_dir, batch)?;
            }
            Err(err) => {
                batch.accounts[idx].status = AccountBatchStatus::Failed { error: err.clone() };
                batch.phase = BatchPhase::PartiallyFailed;
                let _ = save_batch(data_dir, batch);
                return Err(err);
            }
        }
    }
    batch.phase = BatchPhase::Completed;
    save_batch(data_dir, batch)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_batch(id: &str, accounts: &[&str]) -> SubscriptionBatch {
        SubscriptionBatch {
            id: id.into(),
            created_at: 1_792_886_400,
            receipt: "a".repeat(64),
            phase: BatchPhase::Staged,
            accounts: accounts
                .iter()
                .map(|acct| AccountBatchRecord {
                    account: AccountId::new(acct).unwrap(),
                    intent_ids: vec![format!("intent-{acct}")],
                    status: AccountBatchStatus::Staged,
                })
                .collect(),
        }
    }

    #[test]
    fn failed_rollback_records_truthful_rollback_failed_status_instead_of_rolled_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut items = vec![0usize, 1usize];
        let mut batch = sample_batch("batch-rollback-fail", &["first", "second"]);

        let err = persist_and_execute(
            dir.path(),
            &mut items,
            &mut batch,
            |idx, _| {
                if idx == 1 {
                    Err("disk full".into())
                } else {
                    Ok(())
                }
            },
            |_, _| Err("restore I/O error".into()),
            || panic!("execution must not start after persist failure"),
            |_, _| Ok(()),
        )
        .unwrap_err();

        assert!(err.contains("rollback incomplete"), "{err}");
        let journal = load_batches(dir.path()).unwrap();
        assert_eq!(journal.batches.len(), 1);
        assert_eq!(journal.batches[0].phase, BatchPhase::RollbackFailed);
        assert_eq!(
            journal.batches[0].accounts[0].status,
            AccountBatchStatus::RollbackFailed {
                error: "restore I/O error".into()
            }
        );
        assert_eq!(
            journal.batches[0].accounts[1].status,
            AccountBatchStatus::Failed {
                error: "disk full".into()
            }
        );
    }

    #[test]
    fn prune_account_removes_forgotten_account_and_deletes_empty_journal() {
        let dir = tempfile::tempdir().unwrap();
        let first = AccountId::new("first").unwrap();
        let second = AccountId::new("second").unwrap();
        save_batch(dir.path(), &sample_batch("b1", &["first", "second"])).unwrap();
        save_batch(dir.path(), &sample_batch("b2", &["first"])).unwrap();

        prune_account(dir.path(), &first).unwrap();
        let journal = load_batches(dir.path()).unwrap();
        assert_eq!(journal.batches.len(), 1);
        assert_eq!(journal.batches[0].id, "b1");
        assert_eq!(journal.batches[0].accounts.len(), 1);
        assert_eq!(journal.batches[0].accounts[0].account, second);

        prune_account(dir.path(), &second).unwrap();
        assert!(!dir.path().join(BATCH_FILE).exists());
        assert!(load_batches(dir.path()).unwrap().batches.is_empty());
    }
}
