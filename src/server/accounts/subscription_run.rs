//! Runs an approved batch of subscription actions. It saves every approval,
//! runs the actions in order, and lets the user stop. The batch journal and the
//! encrypted accounts together say what an interrupted batch may still do.
use super::*;
use crate::{
    census::{AccountState, EncryptedStore},
    unsubscribe::{
        self, ActionPlan, Delivery, Live, Method, Reason, Synthetic,
        batch::{
            BatchAction, BatchJournal, BatchPhase, Progress, SubscriptionBatch, add_batch,
            approval_ends, approval_holds, load_batches, save_batches, update_batch,
        },
        is_request,
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// What the server remembers about subscription actions while it runs.
#[derive(Default)]
pub(in crate::server) struct Subscriptions {
    /// The running batch. Nobody holds this lock while contacting anyone, so the
    /// user can stop a batch that holds the operation lock.
    running: Mutex<Option<Running>>,
    /// Whether a trial batch has been interrupted since the server started.
    interrupted: AtomicBool,
    /// What each open review showed, by its confirmation handle.
    pub(super) shown: Mutex<BTreeMap<String, super::subscription_review::Shown>>,
}
struct Running {
    batch: SubscriptionBatch,
    standing: BTreeMap<String, Standing>,
    data: PathBuf,
}
impl Subscriptions {
    fn change<T>(&self, change: impl FnOnce(&mut SubscriptionBatch) -> T) -> Result<T, String> {
        let mut running = self.running.lock().expect("running batch");
        let running = running.as_mut().ok_or("No running batch")?;
        let mut next = running.batch.clone();
        let result = change(&mut next);
        if next != running.batch {
            update_batch(&running.data, &next)?;
            running.batch = next;
        }
        Ok(result)
    }
    /// Saves that `entry` starts, unless the user stopped the batch.
    fn start(&self, entry: &str) -> Result<bool, String> {
        self.change(|batch| {
            if !batch.cancelled {
                batch.set(entry, Progress::Started);
            }
            !batch.cancelled
        })
    }
    /// Saves how `entry` ended. The account already says so when this fails.
    fn finish(&self, entry: &str, progress: Progress) {
        let _ = self.change(|batch| batch.set(entry, progress));
    }
    fn cancelled(&self) -> bool {
        let running = self.running.lock().expect("running batch");
        running.as_ref().is_some_and(|r| r.batch.cancelled)
    }
    /// Stops new actions of the running batch `id`. The one in progress finishes.
    pub(super) fn cancel(&self, id: &str) -> Result<serde_json::Value, String> {
        {
            let mut running = self.running.lock().expect("running batch");
            let running = running
                .as_mut()
                .filter(|r| r.batch.id == id)
                .ok_or("This batch is not running")?;
            // The batch stops even if the journal cannot save it. Its next write
            // saves the flag.
            running.batch.cancelled = true;
            update_batch(&running.data, &running.batch).map_err(|_| {
                "The batch stops now, but Mailroom could not save that. If Mailroom closes before the batch ends, the remaining actions can still be continued"
            })?;
        }
        Ok(self.progress())
    }
    pub(super) fn progress(&self) -> serde_json::Value {
        let running = self.running.lock().expect("running batch");
        json!({"batch": running.as_ref().map(|r| BatchView {
            approved_at: r.batch.created_at,
            running: true,
            leftovers: false,
            batch: &r.batch,
            standing: &r.standing,
        }.json())})
    }
}
/// Forgets the running batch however the run ends.
struct Stop<'a>(&'a Subscriptions);
impl Drop for Stop<'_> {
    fn drop(&mut self) {
        *self.0.running.lock().expect("running batch") = None;
    }
}

/// What an account says about one action of a batch.
#[derive(Clone, Default, Serialize)]
pub(super) struct Standing {
    /// The row the action is about.
    pub subscription: String,
    /// Whether the request has not gone out and the user has yet to decide what
    /// happens to it.
    pub open: bool,
    /// What changed since the user approved an open request, if anything did.
    pub changed: Option<Reason>,
    /// Whether the request can still go out under its approval.
    pub can_continue: bool,
}

/// A batch as the screens see it.
pub(super) struct BatchView<'a> {
    pub batch: &'a SubscriptionBatch,
    /// By the ID of the action's record. An action without a record has none.
    pub standing: &'a BTreeMap<String, Standing>,
    pub approved_at: i64,
    pub running: bool,
    /// Whether a batch that never started left local choices behind.
    pub leftovers: bool,
}
impl BatchView<'_> {
    pub(super) fn json(&self) -> serde_json::Value {
        #[derive(Serialize)]
        struct ActionView<'a> {
            #[serde(flatten)]
            action: &'a BatchAction,
            #[serde(flatten)]
            standing: Option<&'a Standing>,
        }
        let actions = self.batch.actions.iter().map(|action| ActionView {
            action,
            standing: self.standing.get(&action.entry),
        });
        json!({
            "id": self.batch.id,
            "approved_at": self.approved_at,
            "approval_ends_at": approval_ends(self.approved_at),
            "running": self.running,
            "cancelled": self.batch.cancelled,
            "leftovers": self.leftovers,
            "actions": actions.collect::<Vec<_>>(),
        })
    }
}

pub(super) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The batch journal, brought up to date with the accounts.
pub(super) struct Journal {
    /// `None` when Mailroom could not read it. Then every approval without a
    /// result has an unknown outcome.
    pub batches: Option<BatchJournal>,
    pub now: i64,
}
impl Journal {
    /// Settles what an interrupted batch left behind. The caller holds the
    /// operation lock, so no batch is running.
    pub(super) fn settle(repo: &Accounts) -> Self {
        let now = now();
        let Ok(mut batches) = load_batches(&repo.paths.data) else {
            return Self { batches: None, now };
        };
        let before = batches.clone();
        let mut accounts: Vec<AccountId> = Vec::new();
        for action in batches
            .batches
            .iter()
            .filter(|b| b.unfinished())
            .flat_map(|b| &b.actions)
        {
            if !accounts.contains(&action.account) {
                accounts.push(action.account.clone());
            }
        }
        let mut behind = Vec::new();
        let mut recorded = Vec::new();
        for id in accounts {
            let opened = repo
                .load(&id)
                .and_then(|account| repo.store(&account))
                .ok()
                .filter(|store| !store.recovery_pending())
                .and_then(|store| Some((store.load_state().ok()?, store)));
            let Some((mut saved, store)) = opened else {
                behind.push(id);
                continue;
            };
            if batches.settle(&id, &mut saved, now) {
                recorded.push((id, store, saved));
            }
        }
        // The journal goes first, because only it holds the reasons.
        if batches != before {
            let _ = save_batches(&repo.paths.data, &batches);
        }
        for (id, store, mut saved) in recorded {
            if store.save_state(&mut saved).is_err() {
                behind.push(id);
            }
        }
        let settled = batches.clone();
        batches.batches.iter_mut().for_each(|b| b.close(&behind));
        if batches != settled {
            let _ = save_batches(&repo.paths.data, &batches);
        }
        Self {
            batches: Some(batches),
            now,
        }
    }
    /// Loads an account with what the journal proves about its requests.
    pub(super) fn load(
        &self,
        account: &AccountId,
        store: &EncryptedStore,
    ) -> Result<AccountState, String> {
        let mut saved = store.load_state().map_err(|_| "Census unavailable")?;
        if let Some(batches) = &self.batches {
            batches.clone().settle(account, &mut saved, self.now);
        }
        Ok(saved)
    }
}
/// Adds to `saved` what the batch journal proves about its requests, for a view
/// that saves nothing.
pub(super) fn with_journal(repo: &Accounts, account: &AccountId, saved: &mut AccountState) {
    if let Ok(mut batches) = load_batches(&repo.paths.data) {
        batches.settle(account, saved, now());
    }
}

/// One account's part of a batch.
pub(super) struct AccountRun {
    pub account: Account,
    pub store: EncryptedStore,
    pub saved: AccountState,
    /// Each approved action with the ID of its record.
    pub actions: Vec<(String, ActionPlan)>,
    /// Approved actions that must not run any more.
    pub set_aside: Vec<(String, Reason)>,
}

/// Saves every approval before Mailroom contacts anyone, or none of them.
/// `snapshots` holds the accounts as they were.
pub(super) fn save_approvals(
    data: &std::path::Path,
    runs: &mut [AccountRun],
    snapshots: &[AccountState],
    batch: &mut SubscriptionBatch,
) -> Result<(), String> {
    add_batch(data, batch)?;
    let saved = runs
        .iter_mut()
        .try_for_each(|r| r.store.save_state(&mut r.saved).map_err(|_| ()))
        .and_then(|()| {
            batch.phase = BatchPhase::Executing;
            for (entry, plan) in runs.iter().flat_map(|r| &r.actions) {
                if !is_request(&plan.method) {
                    batch.set(entry, Progress::Done);
                }
            }
            update_batch(data, batch).map_err(|_| ())
        });
    if saved.is_ok() {
        return Ok(());
    }
    let mut restored = true;
    for (r, snapshot) in runs.iter_mut().zip(snapshots) {
        if r.saved.revision != snapshot.revision {
            let mut original = snapshot.clone();
            original.revision = r.saved.revision;
            restored &= r.store.save_state(&mut original).is_ok();
        }
    }
    if !restored {
        // The journal still says that the batch never started, so the next
        // command records the leftover approvals as not sent.
        return Err("Mailroom could not save every approval and could not restore every account. Nothing was sent".into());
    }
    batch.phase = BatchPhase::RolledBack;
    for action in &mut batch.actions {
        action.progress = Progress::NotSent {
            reason: Reason::NotSaved,
        };
    }
    let _ = update_batch(data, batch);
    Err("Persist exact subscription intents".into())
}

/// Runs the requests of a saved batch in order, across all accounts. Each one
/// that cannot run is set aside with its reason, and the others go on. No other
/// command can change an account meanwhile, so the checks right before each
/// request cover what can still change: the user's stop, the permission, the
/// mail server and the saved request itself. The first request starts only while
/// the approval holds, and in a `resumed` batch every request does.
pub(super) fn run(
    state: &AppState,
    repo: &Accounts,
    runs: &mut [AccountRun],
    batch: SubscriptionBatch,
    resumed: bool,
) -> Result<(), String> {
    let shared = &state.accounts.subscriptions;
    let as_of = batch.as_of.ok_or("This batch cannot continue")?;
    let standing = runs
        .iter()
        .flat_map(|r| &r.actions)
        .map(|(entry, plan)| {
            let standing = Standing {
                subscription: plan.subscription.clone(),
                ..Standing::default()
            };
            (entry.clone(), standing)
        })
        .collect();
    *shared.running.lock().expect("running batch") = Some(Running {
        batch,
        standing,
        data: repo.paths.data.clone(),
    });
    let _stop = Stop(shared);
    let mut behind = Vec::new();
    for r in runs.iter_mut() {
        for (entry, reason) in std::mem::take(&mut r.set_aside) {
            if !set_aside(shared, &r.store, &mut r.saved, &entry, reason) {
                behind.push(r.account.id.clone());
            }
        }
    }
    let mut order: Vec<(usize, usize)> = runs
        .iter()
        .enumerate()
        .flat_map(|(r, run)| (0..run.actions.len()).map(move |a| (r, a)))
        .filter(|&(r, a)| is_request(&runs[r].actions[a].1.method))
        .collect();
    order.sort_by_key(|&(r, a)| unsubscribe::turn(&runs[r].actions[a].1.method));
    let mut mail_problems: BTreeMap<usize, Reason> = BTreeMap::new();
    let mut started = false;
    for (r, a) in order {
        let AccountRun {
            account,
            store,
            saved,
            actions,
            ..
        } = &mut runs[r];
        let (entry, plan) = &actions[a];
        // The trial shows how to continue after Mailroom closed during a batch.
        // The rest of the batch stays as such a close would leave it.
        if super::subscription_review::made_up(state)
            && acquisition::synthetic::trial::interrupts(&plan.sender)
            && !shared.cancelled()
            && !shared.interrupted.swap(true, Ordering::Relaxed)
        {
            break;
        }
        let by_mail = plan.method == Method::LocalMail;
        let delivery = match mail_problems.get(&r) {
            _ if shared.cancelled() => Err(Reason::Cancelled),
            Some(reason) if by_mail => Err(*reason),
            _ => ready(state, repo, account, saved, entry, plan, as_of),
        };
        let approved_at = saved.unsubscribe.record(entry).map(|r| r.entry.time);
        let delivery = match delivery {
            Ok(_)
                if (resumed || !started)
                    && !approved_at.is_some_and(|at| approval_holds(at, now())) =>
            {
                Err(Reason::ApprovalExpired)
            }
            Ok(delivery) if shared.start(entry)? => {
                started = true;
                Ok(delivery)
            }
            Ok(_) => Err(Reason::Cancelled),
            Err(reason) => Err(reason),
        };
        let up_to_date = match delivery {
            Err(reason) => set_aside(shared, store, saved, entry, reason),
            Ok(delivery) => {
                let carried =
                    unsubscribe::carry_out(saved, entry, plan, as_of, delivery.as_ref()).is_ok();
                let up_to_date = store.save_state(saved).is_ok();
                if carried && up_to_date {
                    shared.finish(entry, Progress::Done);
                }
                up_to_date
            }
        };
        if !up_to_date {
            behind.push(account.id.clone());
        }
        let outcome = saved.unsubscribe.record(entry).and_then(|r| r.entry.smtp);
        if let Some(reason) = outcome.as_ref().and_then(unsubscribe::server_problem) {
            mail_problems.insert(r, reason);
        }
    }
    // Every result is saved by now, and the next command closes the batch if this fails.
    let _ = shared.change(|batch| batch.close(&behind));
    Ok(())
}
/// Prepares the way for one request, or says why it must not go out.
fn ready<'a>(
    state: &'a AppState,
    repo: &'a Accounts,
    account: &'a Account,
    saved: &AccountState,
    entry: &str,
    plan: &ActionPlan,
    as_of: i64,
) -> Result<Box<dyn Delivery + 'a>, Reason> {
    unsubscribe::payload(saved, entry, plan, as_of).map_err(|_| Reason::Changed)?;
    // An earlier answer in this batch may have ended the proof for this sender.
    if plan.method == Method::LocalMail
        && !unsubscribe::setup::may_send_from(saved, account.provider, &plan.recipient)
    {
        return Err(Reason::SenderUnproven);
    }
    if super::subscription_review::made_up(state) {
        return Ok(Box::new(Synthetic));
    }
    let permitted = || super::subscription_review::request_permit(state);
    let permit = permitted()?;
    let live = Live::new(
        &state.accounts.writes,
        &permit,
        account.provider,
        repo.smtp_login(account),
        &plan.method,
    )
    .map_err(|_| Reason::ServerUnreachable)?;
    // Looking up the server can take a while, and the user may turn live writes
    // off meanwhile.
    permitted()?;
    Ok(Box::new(live))
}
/// Records that `entry` did not run. Returns whether the account says so too.
fn set_aside(
    shared: &Subscriptions,
    store: &EncryptedStore,
    saved: &mut AccountState,
    entry: &str,
    reason: Reason,
) -> bool {
    shared.finish(entry, Progress::NotSent { reason });
    unsubscribe::record_not_sent(saved, entry, reason, now()).is_ok()
        && store.save_state(saved).is_ok()
}

/// Takes back the local choices that a batch left behind when it never started.
pub(super) fn take_back(repo: &Accounts, journal: &Journal, id: &str) -> Result<(), String> {
    let batch = find(journal, id)?;
    if batch.phase != BatchPhase::RollbackFailed {
        return Err("Only a batch that never started leaves local changes to remove".into());
    }
    // A later batch can hold the same record, and then it owns the change.
    let later: BTreeSet<&str> = journal
        .batches
        .iter()
        .flat_map(|j| &j.batches)
        .skip_while(|b| b.id != id)
        .skip(1)
        .flat_map(|b| &b.actions)
        .map(|a| a.entry.as_str())
        .collect();
    let accounts: BTreeSet<&str> = batch.actions.iter().map(|a| a.account.as_str()).collect();
    for account in accounts {
        let account = AccountId::new(account).map_err(|_| "Invalid account")?;
        let entries: Vec<&BatchAction> = batch
            .actions
            .iter()
            .filter(|a| a.account == account && !later.contains(a.entry.as_str()))
            .collect();
        let store = super::subscription_review::open_reconciled(
            repo,
            &repo.load(&account).map_err(|_| "Account unavailable")?,
        )?;
        let mut saved = store
            .load_state()
            .map_err(|_| "Account state unavailable")?;
        let mut changed = false;
        for action in entries {
            if unsubscribe::local_change(&saved, &action.entry) {
                unsubscribe::take_back(&mut saved, &action.entry)?;
                changed = true;
            }
        }
        if changed {
            store
                .save_state(&mut saved)
                .map_err(|_| "Persist removed local changes")?;
        }
    }
    Ok(())
}
pub(super) fn find<'a>(journal: &'a Journal, id: &str) -> Result<&'a SubscriptionBatch, String> {
    journal
        .batches
        .as_ref()
        .ok_or("Mailroom could not read the batch journal, so no batch can continue")?
        .batches
        .iter()
        .find(|b| b.id == id)
        .ok_or_else(|| "Unknown subscription batch".into())
}
