//! Runs an approved batch of subscription actions. It saves every approval,
//! runs the actions in order, and lets the user stop. The batch journal and the
//! encrypted accounts together say what an interrupted batch may still do.
use super::*;
use crate::{
    census::{AccountState, EncryptedStore},
    ledger::file::LockedLedger,
    unsubscribe::{
        self, AccountName, ActionPlan, Delivery, Event, Live, Method, Payload, Reason, Synthetic,
        batch::{
            BatchAction, BatchJournal, BatchPhase, Progress, SubscriptionBatch, add_batch,
            approval_ends, approval_holds, load_batches, save_batches, update_batch,
        },
        shared::{Comparison, Withheld, compare},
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
    /// The row the action is about, in each account that holds a copy of it.
    #[serde(skip)]
    pub subscriptions: BTreeMap<String, String>,
    /// Whether the request has not gone out and the user has yet to decide what
    /// happens to it.
    pub open: bool,
    /// What changed since the user approved an open request, if anything did.
    pub changed: Option<Reason>,
    /// Whether the request can still go out under its approval.
    pub can_continue: bool,
    /// The change to a filing rule and its result. History does not hold it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filing: Option<serde_json::Value>,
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
            #[serde(skip_serializing_if = "Option::is_none")]
            subscription: Option<&'a String>,
            #[serde(flatten)]
            standing: Option<&'a Standing>,
        }
        let actions = self.batch.actions.iter().map(|action| {
            let standing = self.standing.get(&action.entry);
            ActionView {
                action,
                subscription: standing.and_then(|s| s.subscriptions.get(action.account.as_str())),
                standing,
            }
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
    copies: Copies,
}
/// What the accounts' copies of the shared requests say together.
#[derive(Default)]
struct Copies {
    /// What Mailroom saved in only some of the copies, by the account that lacks
    /// it. A crash between two saves leaves such copies behind.
    missing: BTreeMap<String, Vec<(String, Event)>>,
    /// The requests whose copies disagree until the user settles them.
    disputed: BTreeMap<String, Vec<unsubscribe::events::Version>>,
}
impl Copies {
    fn read(repo: &Accounts) -> Self {
        let mut accounts = Vec::new();
        for account in repo.list().unwrap_or_default() {
            let saved = repo.store(&account).map(|store| store.load_state());
            if let Ok(Ok(saved)) = saved
                && unsubscribe::holds_shared(&saved)
            {
                accounts.push((name(&account), saved));
            }
        }
        let states: Vec<_> = (accounts.iter())
            .map(|(name, saved)| (name.clone(), saved))
            .collect();
        let Comparison { missing, disputed } = compare(&states);
        let mut copies = Self {
            missing: BTreeMap::new(),
            disputed,
        };
        for (i, id, event) in missing {
            let account = accounts[i].0.account.clone();
            copies.missing.entry(account).or_default().push((id, event));
        }
        copies
    }
    /// Completes the copies in `saved`. Returns whether that changed anything.
    fn join(&self, account: &AccountId, saved: &mut AccountState) -> bool {
        saved.unsubscribe.disputed.clone_from(&self.disputed);
        let missing = self.missing.get(account.as_str()).into_iter().flatten();
        let mut joined = false;
        for (id, event) in missing {
            joined |= unsubscribe::record_missing(saved, id, event);
        }
        joined
    }
    /// Saves the completed copies, and contacts nobody. A recovered account waits
    /// for the scan that checks it. What cannot be saved now waits for the next
    /// command, and `join` completes it for every reader until then.
    fn save(&self, repo: &Accounts) {
        for account in self.missing.keys() {
            let opened = AccountId::new(account).ok().and_then(|id| {
                let store = repo.store(&repo.load(&id).ok()?).ok()?;
                Some((id, store))
            });
            if let Some((id, store)) = opened
                && !store.recovery_pending()
                && let Ok(mut saved) = store.load_state()
                && self.join(&id, &mut saved)
            {
                let _ = store.save_state(&mut saved);
            }
        }
    }
}
pub(super) fn name(account: &Account) -> AccountName {
    AccountName {
        account: account.id.as_str().into(),
        login: account.login.clone(),
    }
}
impl Journal {
    /// Settles what an interrupted batch left behind. The caller holds the
    /// operation lock, so no batch is running.
    pub(super) fn settle(repo: &Accounts) -> Self {
        let now = now();
        let copies = Copies::read(repo);
        // Before the batches, which take a copy without a result for unknown.
        copies.save(repo);
        let Ok(mut batches) = load_batches(&repo.paths.data) else {
            return Self {
                batches: None,
                now,
                copies,
            };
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
            copies,
        }
    }
    /// Loads an account with what the journal proves about its requests.
    pub(super) fn load(
        &self,
        account: &AccountId,
        store: &EncryptedStore,
    ) -> Result<AccountState, String> {
        let mut saved = store.load_state().map_err(|_| "Census unavailable")?;
        self.complete(account, &mut saved);
        Ok(saved)
    }
    /// Adds to `saved` what only the other accounts' copies show.
    pub(super) fn join(&self, account: &AccountId, saved: &mut AccountState) {
        self.copies.join(account, saved);
    }
    /// The same journal for a view that saves nothing.
    pub(super) fn read(repo: &Accounts) -> Self {
        Self {
            batches: load_batches(&repo.paths.data).ok(),
            now: now(),
            copies: Copies::read(repo),
        }
    }
    /// Adds to `saved` what the journal and the other accounts prove about its requests.
    pub(super) fn complete(&self, account: &AccountId, saved: &mut AccountState) {
        self.join(account, saved);
        if let Some(batches) = &self.batches {
            batches.clone().settle(account, saved, self.now);
        }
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
                if !plan.runs() {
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

/// Runs the filing changes and requests of a saved batch in order, across all
/// accounts. Each one that cannot run is set aside with its reason, and the
/// others go on. No other command can change an account meanwhile, so the checks
/// right before each one cover what can still change: the user's stop, the
/// permission, the mail server and the saved approval itself. The first one
/// starts only while the approval holds, and in a `resumed` batch every one does.
/// A request that several accounts share runs once, and each account records the
/// result. Everything runs in the armed `session` alone, so live writes that went off
/// and on again meanwhile need another approval.
pub(super) fn run(
    state: &AppState,
    repo: &Accounts,
    guard: Option<&LockedLedger<'_>>,
    runs: &mut [AccountRun],
    batch: SubscriptionBatch,
    resumed: bool,
    session: Option<u64>,
) -> Result<(), String> {
    let shared = &state.accounts.subscriptions;
    let as_of = batch.as_of.ok_or("This batch cannot continue")?;
    let mut standing: BTreeMap<String, Standing> = BTreeMap::new();
    for run in runs.iter() {
        for (entry, plan) in &run.actions {
            let own = standing.entry(entry.clone()).or_default();
            (own.subscriptions).insert(run.account.id.as_str().into(), plan.subscription.clone());
            own.filing = (plan.filing.as_ref())
                .map(|_| json!({"method": plan.method, "destination": plan.destination}));
        }
    }
    *shared.running.lock().expect("running batch") = Some(Running {
        batch,
        standing,
        data: repo.paths.data.clone(),
    });
    let _stop = Stop(shared);
    let mut behind = Vec::new();
    for r in 0..runs.len() {
        for (entry, reason) in std::mem::take(&mut runs[r].set_aside) {
            behind.extend(set_aside(shared, runs, &[r], &entry, reason));
        }
    }
    let mut order: Vec<(usize, usize)> = runs
        .iter()
        .enumerate()
        .flat_map(|(r, run)| (0..run.actions.len()).map(move |a| (r, a)))
        .filter(|&(r, a)| {
            let plan = &runs[r].actions[a].1;
            plan.runs() && !plan.is_copy()
        })
        .collect();
    order.sort_by_key(|&(r, a)| unsubscribe::turn(&runs[r].actions[a].1.method));
    let mut mail_problems: BTreeMap<usize, Reason> = BTreeMap::new();
    let mut rule_problems: BTreeMap<usize, Reason> = BTreeMap::new();
    let mut started = false;
    for (i, &(r, a)) in order.iter().enumerate() {
        let changes_rule =
            |&(r2, a2): &(usize, usize)| r2 == r && runs[r2].actions[a2].1.filing.is_some();
        let last_rule = changes_rule(&(r, a)) && !order[i + 1..].iter().any(changes_rule);
        // The accounts that hold a copy, the sending one first.
        let entry = runs[r].actions[a].0.clone();
        let mut holders: Vec<usize> = (0..runs.len())
            .filter(|&i| runs[i].actions.iter().any(|(id, _)| *id == entry))
            .collect();
        holders.sort_by_key(|&i| i != r);
        let complete = {
            let plan = &runs[r].actions[a].1;
            let named = plan.shared.as_ref().map(|s| s.request.accounts.len());
            holders.len() == named.unwrap_or(1)
                && holders.iter().all(|&i| {
                    let mut own = runs[i].actions.iter().filter(|(id, _)| *id == entry);
                    own.all(|(_, own)| unsubscribe::matches_approval(&runs[i].saved, &entry, own))
                })
        };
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
        let approved_at = saved.unsubscribe.approved_at(entry);
        let entry = entry.clone();
        let carried = {
            let delivery = match mail_problems.get(&r) {
                _ if shared.cancelled() => Err(Reason::Cancelled),
                Some(reason) if by_mail => Err(*reason),
                _ if let Some(reason) = plan.filing.as_ref().and(rule_problems.get(&r)) => {
                    Err(*reason)
                }
                _ if !complete => Err(Reason::Changed),
                _ => ready(state, repo, account, saved, &entry, plan, as_of, session),
            };
            let delivery = match delivery {
                Ok(_)
                    if (resumed || !started)
                        && !approved_at.is_some_and(|at| approval_holds(at, now())) =>
                {
                    Err(Reason::ApprovalExpired)
                }
                // Another request or the confirmation can have taken long.
                Ok(_) if plan.proven_until.is_some_and(|until| now() > until) => {
                    // Without the check, the **Keep** that it lifted holds again.
                    Err(if plan.shared.is_none() && !plan.lifted_keeps.is_empty() {
                        Reason::Kept
                    } else {
                        Withheld::CheckTooOld.reason()
                    })
                }
                Ok(delivery) if shared.start(&entry)? => {
                    started = true;
                    // Saving the start can take a while too.
                    if super::subscription_review::made_up(state) {
                        Ok(delivery)
                    } else {
                        allowed(state, session, delivery.call()).map(|()| delivery)
                    }
                }
                Ok(_) => Err(Reason::Cancelled),
                Err(reason) => Err(reason),
            };
            match delivery {
                Err(reason) => Err(reason),
                // Connecting can take a while as well, so the place that sends asks again.
                Ok(Way::Request(payload, delivery)) => {
                    let go = || match super::subscription_review::made_up(state) {
                        true => Ok(()),
                        false => allowed(state, session, Call::Request),
                    };
                    unsubscribe::carry_out(saved, &entry, payload, delivery.as_ref(), &go)
                }
                Ok(Way::Filing(filing)) => {
                    let changed = super::subscription_filing::carry_out(
                        state,
                        repo,
                        account,
                        store,
                        saved,
                        guard,
                        &entry,
                        filing,
                        session,
                        || shared.cancelled(),
                    );
                    // Without an answer, or a server, no other rule of the account can change.
                    let problem = match changed {
                        Ok(()) => (saved.unsubscribe.filings.get(&filing.id))
                            .filter(|f| f.unanswered.is_some())
                            .map(|_| Reason::ServerUnreachable),
                        Err(reason) => Some(reason).filter(|r| {
                            matches!(r, Reason::SignInFailed | Reason::ServerUnreachable)
                        }),
                    };
                    if let Some(problem) = problem {
                        rule_problems.insert(r, problem);
                    }
                    // The provider's answer is in the account already.
                    changed.map(|()| Ok(None))
                }
            }
        };
        match carried {
            Err(reason) => behind.extend(set_aside(shared, runs, &holders, &entry, reason)),
            Ok(carried) => {
                let mut late = Vec::new();
                let AccountRun { store, saved, .. } = &mut runs[r];
                if store.save_state(saved).is_err() {
                    late.push(runs[r].account.id.clone());
                }
                if let Ok(Some(event)) = &carried {
                    late.extend(record(runs, &holders[1..], &entry, event));
                }
                if carried.is_ok() && late.is_empty() {
                    shared.finish(&entry, Progress::Done);
                }
                behind.extend(late);
            }
        }
        let outcome = (runs[r].saved.unsubscribe.record(&entry)).and_then(|r| r.entry.smtp);
        if let Some(reason) = outcome.as_ref().and_then(unsubscribe::server_problem) {
            mail_problems.insert(r, reason);
        }
        let AccountRun {
            account,
            store,
            saved,
            ..
        } = &mut runs[r];
        if last_rule
            && !rule_problems.contains_key(&r)
            && !super::subscription_filing::contacts_nothing(state, account)
        {
            // Mailroom's own change made the last reading of the rules outdated. If
            // this fails, the screens ask the user for a check.
            let _ = repo.read_sieve(account, store, saved, Cancellation::default());
        }
    }
    // Every result is saved by now, and the next command closes the batch if this fails.
    let _ = shared.change(|batch| batch.close(&behind));
    Ok(())
}
/// How an approved action gets out.
enum Way<'a> {
    /// What goes out, checked against the approval, and where.
    Request(Payload, Box<dyn Delivery + 'a>),
    Filing(&'a unsubscribe::filing::FilingPlan),
}
impl Way<'_> {
    /// What it does first outside this Mac.
    fn call(&self) -> Call {
        match self {
            Self::Request(..) => Call::Request,
            Self::Filing(filing) if filing.create_folder => Call::Folder,
            Self::Filing(_) => Call::Rule,
        }
    }
}
/// Something that a batch does outside this Mac.
#[derive(Clone, Copy)]
pub(super) enum Call {
    Request,
    Rule,
    Folder,
}
/// The one check that every external call of a batch passes. It runs last, after
/// everything that Mailroom saves first and once the connection stands, so a call that
/// it stops certainly did not go out.
pub(super) fn allowed(state: &AppState, session: Option<u64>, call: Call) -> Result<(), Reason> {
    match call {
        Call::Request => super::subscription_review::request_permit(state).map(|_| ())?,
        Call::Rule => super::subscription_filing::permitted(state, false)?,
        Call::Folder => super::subscription_filing::permitted(state, true)?,
    }
    same_session(state, session)
}
/// Whether live writes have been on without a break since `session`.
pub(super) fn same_session(state: &AppState, session: Option<u64>) -> Result<(), Reason> {
    let same = state.accounts.armed_session() == session;
    same.then_some(()).ok_or(Reason::LiveWritesOff)
}
/// Prepares the way for one action, or says why it must not go out.
#[allow(clippy::too_many_arguments)]
fn ready<'a>(
    state: &'a AppState,
    repo: &'a Accounts,
    account: &'a Account,
    saved: &AccountState,
    entry: &str,
    plan: &'a ActionPlan,
    as_of: i64,
    session: Option<u64>,
) -> Result<Way<'a>, Reason> {
    if let Some(filing) = &plan.filing {
        if !unsubscribe::matches_approval(saved, entry, plan) {
            return Err(Reason::Changed);
        }
        let way = Way::Filing(filing);
        if !super::subscription_filing::contacts_nothing(state, account) {
            allowed(state, session, way.call())?;
        }
        return Ok(way);
    }
    let payload = unsubscribe::payload(saved, entry, plan, as_of).map_err(|_| Reason::Changed)?;
    // An earlier answer in this batch may have ended the proof for this sender.
    if plan.method == Method::LocalMail
        && !unsubscribe::setup::may_send_from(saved, account.provider, &plan.recipient)
    {
        return Err(Reason::SenderUnproven);
    }
    if super::subscription_review::made_up(state) {
        return Ok(Way::Request(payload, Box::new(Synthetic)));
    }
    let permitted = || {
        same_session(state, session)?;
        super::subscription_review::request_permit(state)
    };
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
    Ok(Way::Request(payload, Box::new(live)))
}
/// Records that `entry` did not run, in every account that holds a copy of it.
/// Returns the accounts that Mailroom could not bring up to date.
fn set_aside(
    shared: &Subscriptions,
    runs: &mut [AccountRun],
    holders: &[usize],
    entry: &str,
    reason: Reason,
) -> Vec<AccountId> {
    shared.finish(entry, Progress::NotSent { reason });
    for &i in holders {
        unsubscribe::note_failure(&mut runs[i].saved, entry, reason, now());
    }
    record(runs, holders, entry, &unsubscribe::not_sent(reason, now()))
}
/// Adds `event` to the copies of `entry` in the accounts at `holders`.
fn record(
    runs: &mut [AccountRun],
    holders: &[usize],
    entry: &str,
    event: &Event,
) -> Vec<AccountId> {
    let mut behind = Vec::new();
    for &i in holders {
        let AccountRun { store, saved, .. } = &mut runs[i];
        if unsubscribe::record_event(saved, entry, event.clone()).is_err()
            || store.save_state(saved).is_err()
        {
            behind.push(runs[i].account.id.clone());
        }
    }
    behind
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
