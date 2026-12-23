use super::{subscription_run::*, *};
use crate::{
    census::{AccountState, EncryptedStore},
    confirmation::dialog::Summary,
    policy::WritePermit,
    unsubscribe::{
        self, AccountName, ActionPlan, Choice, Draft, Event, Folders, Method, Preview, Reason,
        Record, ReviewInput, Selection, Trust, Unsettled,
        batch::{
            BatchAction, BatchPhase, Progress, SubscriptionBatch, journal_exists, save_batches,
        },
        events::Shared,
        filing,
        shared::{self, Offer, Side, Withheld, left_account, offers},
    },
};
use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    time::Instant,
};
use subtle::ConstantTimeEq;
/// The user first tries the new screens with made-up mail. Until then this route
/// sends no real request and changes no real rule or folder, whatever the user
/// confirms. To allow both, delete this constant, `tried` and `Reason::TrialPending`.
const TRIAL_PENDING: bool = true;
const CONFIRM: &str = "Confirm exactly this list of separate subscription actions";
#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Target {
    account: AccountId,
    subscription: String,
    method: Method,
    /// Whether this is the one request for every account behind the list's alias.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    shared: bool,
    /// Where `Method::File` puts the mail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    filing: Option<filing::Choice>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Input {
    as_of: i64,
    selections: Vec<Target>,
    folders: Folders,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Open {
        as_of: i64,
    },
    Preview {
        input: Input,
    },
    Confirm {
        input: Input,
        receipt: String,
        confirmation_action: String,
        mail_confirmation_action: Option<String>,
    },
    /// Records what the user found out about a request with an unknown outcome.
    Resolve {
        account: AccountId,
        entry: String,
        resolution: crate::send::Resolution,
        as_of: i64,
    },
    /// Returns the running batch.
    Progress,
    /// Stops new actions of a running batch.
    Cancel {
        batch: String,
    },
    /// Continues an interrupted batch under its original approval.
    Resume {
        batch: String,
        as_of: i64,
    },
    /// Removes the local changes of a batch that never started.
    RemoveLeftovers {
        batch: String,
        as_of: i64,
    },
    /// Lets the user act on a kept list again.
    ClearKeep {
        account: AccountId,
        entry: String,
        as_of: i64,
    },
    /// Lets an action with a known problem stop needing attention.
    Dismiss {
        account: AccountId,
        entry: String,
        as_of: i64,
    },
    /// Reads the provider's rules and compares the filing rules with them.
    CheckFiling {
        account: AccountId,
        as_of: i64,
    },
    /// Saves that the user followed the steps in the provider's settings.
    RecordFiling {
        account: AccountId,
        filing: String,
        as_of: i64,
    },
    /// Stops tracking a filing rule that Mailroom does not control.
    ForgetFiling {
        account: AccountId,
        filing: String,
        as_of: i64,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::server) struct Request {
    command: Action,
}
/// A selection that stays out of the batch.
#[derive(Clone, Serialize)]
struct SetAside {
    #[serde(flatten)]
    target: Target,
    reason: Reason,
    /// Why Mailroom withholds the shared request, and with it this account's own one.
    #[serde(skip_serializing_if = "Option::is_none")]
    withheld: Option<Withheld>,
    /// Why the list cannot be filed as asked.
    #[serde(rename = "obstacle", skip_serializing_if = "Option::is_none")]
    obstacle: Option<filing::Obstacle>,
}
/// Why the route refuses a command.
enum Refusal {
    Because(String),
    /// A scan or another job uses the accounts. The page asks again by itself.
    JobRunning,
    NothingLeft(Vec<SetAside>),
}
impl From<String> for Refusal {
    fn from(reason: String) -> Self {
        Self::Because(reason)
    }
}
impl From<&str> for Refusal {
    fn from(reason: &str) -> Self {
        Self::Because(reason.into())
    }
}
impl Refusal {
    fn json(self) -> serde_json::Value {
        match self {
            Self::Because(reason) => match crate::confirmation::refusal_code(&reason) {
                Some(code) => json!({"error": reason, "code": code}),
                None => json!({"error": reason}),
            },
            Self::JobRunning => {
                json!({"error": "Wait for census completion", "code": "job_running"})
            }
            Self::NothingLeft(set_aside) => json!({
                "error": "None of the selected actions can run now",
                "set_aside": set_aside,
            }),
        }
    }
}

/// What the user saw in one open review.
pub(in crate::server) struct Shown {
    input: Input,
    receipt: String,
    /// The facts of each action.
    facts: BTreeMap<Key, String>,
    /// The requests saved at the time.
    known: BTreeSet<String>,
    at: Instant,
}
impl Shown {
    /// Whether `input` asks for this review. The caller may leave out what the
    /// review set aside.
    fn covers(&self, input: &Input) -> bool {
        input.as_of == self.input.as_of
            && input.folders == self.input.folders
            && input
                .selections
                .iter()
                .all(|t| self.input.selections.contains(t))
            && self
                .facts
                .keys()
                .all(|shown| input.selections.iter().any(|t| key(t) == *shown))
    }
}
/// The account, the subscription and whether the request is shared.
type Key = (String, String, bool);
fn key(target: &Target) -> Key {
    let account = target.account.as_str().into();
    (account, target.subscription.clone(), target.shared)
}
/// What `target` does among `actions`: one action, or every account's copy of a
/// shared request.
fn copies_of<'a>(
    target: &Target,
    actions: impl Iterator<Item = &'a ActionPlan> + Clone,
) -> Vec<&'a ActionPlan> {
    let named = actions.clone().find(|a| {
        a.account == target.account.as_str()
            && a.subscription == target.subscription
            && a.shared.is_some() == target.shared
    });
    match named.map(|a| (a, a.shared.as_ref())) {
        None => Vec::new(),
        Some((action, None)) => vec![action],
        Some((_, Some(shared))) => actions
            .filter(|a| a.shared.as_ref().is_some_and(|s| s.id == shared.id))
            .collect(),
    }
}

struct AccountReview {
    account: Account,
    store: EncryptedStore,
    saved: AccountState,
    input: ReviewInput,
    preview: Preview,
}

fn selection(action: &ActionPlan) -> Selection {
    Selection {
        subscription: action.subscription.clone(),
        method: action.method.clone(),
        filing: action.filing.as_ref().and_then(|f| f.choice.clone()),
    }
}
/// Whether requests go to the made-up mailbox, which contacts nothing.
pub(super) fn made_up(state: &AppState) -> bool {
    state.accounts.synthetic() && !state.accounts.writes.fake()
}
fn trust<'a>(
    state: &'a AppState,
    repo: &Accounts,
    account: &Account,
    store: &EncryptedStore,
    saved: &AccountState,
) -> Trust<'a> {
    Trust {
        filing: super::subscription_filing::access(state, repo, account, store, saved),
        recipients: state.accounts.synthetic() || state.accounts.vault_live(),
        authserv: if made_up(state) {
            Some(acquisition::synthetic::AUTHSERV)
        } else {
            state.accounts.writes.authserv(account.provider)
        },
    }
}
/// The permission to send live requests, as it is now.
fn permit(state: &AppState) -> Result<WritePermit, &'static str> {
    state
        .accounts
        .writes
        .permit_with_mode(Operation::Unsubscribe, state.accounts.live_writes())
}
/// Refuses every change at a real provider until the user has tried the screens.
/// Fake servers in tests stand in for real ones.
pub(super) fn tried(state: &AppState) -> Result<(), Reason> {
    if TRIAL_PENDING && !state.accounts.writes.fake() {
        return Err(Reason::TrialPending);
    }
    Ok(())
}
/// The permission to send a real request, or why none goes out now.
pub(super) fn request_permit(state: &AppState) -> Result<WritePermit, Reason> {
    tried(state)?;
    permit(state).map_err(|_| Reason::LiveWritesOff)
}
/// Why Mailroom sends no request from any account now.
fn requests_refused(state: &AppState) -> Option<Reason> {
    if made_up(state) {
        None
    } else {
        request_permit(state).err()
    }
}
/// Whether `command` may run only with a permit for live requests. With an
/// unlocked vault, a review also saves local choices, so the review itself sets
/// requests aside while live writes are off.
fn needs_permit(state: &AppState, command: &Action) -> bool {
    match command {
        _ if made_up(state) => false,
        Action::Open { .. }
        | Action::ClearKeep { .. }
        | Action::Dismiss { .. }
        | Action::CheckFiling { .. }
        | Action::RecordFiling { .. }
        | Action::ForgetFiling { .. } => false,
        Action::Resume { .. } => true,
        _ => !state.accounts.vault_live(),
    }
}
/// One account's requests with an unknown outcome.
fn unsettled(
    state: &AppState,
    repo: &Accounts,
    account: &Account,
    store: &EncryptedStore,
    saved: &AccountState,
    as_of: i64,
) -> Result<Vec<Unsettled>, String> {
    unsubscribe::unsettled(
        saved,
        account.provider,
        store.keys(),
        as_of,
        trust(state, repo, account, store, saved),
    )
}
/// Whether the account has saved mail data yet.
fn scanned(store: &EncryptedStore) -> Result<bool, String> {
    store
        .path()
        .try_exists()
        .map_err(|_| "Account storage unavailable".into())
}
/// What every account says about requests, because one list may reach one
/// address through two of them.
struct Facts {
    unsettled: Vec<Unsettled>,
    /// The **Keep** choices that a request would go against.
    kept: Vec<Choice>,
    /// The requests that would make another one a repeat.
    requested: Vec<Choice>,
    /// Whether an account in recovery could not be read, so it may hide some.
    unreadable: bool,
    /// Why Mailroom sends no request from any account.
    refused: Option<Reason>,
    /// What the accounts know about aliases.
    sides: Vec<Side>,
    /// The requests that several accounts share.
    offers: Vec<Offer>,
    /// Each **Keep** in an account that its alias no longer forwards to, and until
    /// when a check proves that.
    lifted: Vec<(AccountName, Choice, i64)>,
}
impl Facts {
    /// The shared request that `target` names.
    fn offer(&self, target: &Target) -> Option<&Offer> {
        (self.offers.iter()).find(|o| o.names(target.account.as_str(), &target.subscription))
    }
    /// Refuses an account's own request when it would stop the list in others as well.
    fn alone(&self, action: &ActionPlan, now: i64) -> Result<(), Option<Withheld>> {
        if action.shared.is_some() || !unsubscribe::is_request(&action.method) {
            return Ok(());
        }
        let row = (action.account.as_str(), action.subscription.as_str());
        shared::alone(&self.sides, &self.offers, row, action.address(), now)
    }
    /// Why no request can go out at all.
    fn refuse_requests(&self) -> Option<Reason> {
        let recovering = self.unreadable.then_some(Reason::AccountRecovering);
        self.refused.or(recovering)
    }
    fn choices(&self) -> BTreeSet<String> {
        self.requested.iter().map(|c| c.id.clone()).collect()
    }
    /// Takes out the earlier requests that the user knew of, because they
    /// selected another one anyway. A **Keep** holds until the user clears it.
    fn leave_out(&mut self, known: impl Fn(&str) -> bool) -> Vec<Choice> {
        let (seen, new) = self.requested.drain(..).partition(|c| known(&c.id));
        self.requested = new;
        seen
    }
}

/// What one command works with while it holds the operation lock.
struct Session<'a> {
    state: &'a AppState,
    repo: &'a Accounts,
    journal: Journal,
    guard: Option<crate::ledger::file::LockedLedger<'a>>,
}
impl Session<'_> {
    fn facts(&self, as_of: i64) -> Result<Facts, String> {
        let Self {
            state,
            repo,
            journal,
            ..
        } = self;
        let mut facts = Facts {
            unsettled: Vec::new(),
            kept: Vec::new(),
            requested: Vec::new(),
            unreadable: false,
            refused: requests_refused(state),
            sides: Vec::new(),
            offers: Vec::new(),
            lifted: Vec::new(),
        };
        let mut kept = Vec::new();
        let accounts = repo.list().map_err(|_| "Accounts unavailable")?;
        for account in &accounts {
            let store = repo
                .store(account)
                .map_err(|_| "Account storage unavailable")?;
            if !store.recovery_pending() && !scanned(&store)? {
                continue;
            }
            let read = journal.load(&account.id, &store).and_then(|saved| {
                Ok((
                    unsettled(state, repo, account, &store, &saved, as_of)?,
                    saved.unsubscribe.records(),
                ))
            });
            match read {
                Ok((unsettled, history)) => {
                    facts.unsettled.extend(unsettled);
                    let keeps = unsubscribe::kept(&history).into_iter();
                    kept.extend(keeps.map(|choice| (name(account), choice)));
                    facts.requested.extend(unsubscribe::requested(&history));
                }
                Err(_) if store.recovery_pending() => facts.unreadable = true,
                Err(error) => return Err(error),
            }
        }
        let sides = accounts.iter().map(|account| self.side(account, as_of));
        facts.sides = sides.collect::<Result<_, _>>()?;
        facts.offers = offers(&facts.sides, &facts.unsettled, journal.now);
        for (name, keep) in kept {
            let left = |alias| left_account(&facts.sides, &name.account, alias, journal.now);
            match keep.address().and_then(left) {
                Some(until) => facts.lifted.push((name, keep, until)),
                None => facts.kept.push(keep),
            }
        }
        Ok(facts)
    }
    /// What `account` knows about aliases and the lists behind them.
    fn side(&self, account: &Account, as_of: i64) -> Result<Side, String> {
        let store = (self.repo.store(account)).map_err(|_| "Account storage unavailable")?;
        let recovering = store.recovery_pending();
        let saved = match self.journal.load(&account.id, &store) {
            Ok(saved) => Some(saved),
            Err(_) if recovering || !scanned(&store)? => None,
            Err(error) => return Err(error),
        };
        let report = (saved.as_ref())
            .filter(|saved| !recovering && !saved.census.folders.is_empty())
            .map(|saved| {
                let trust = trust(self.state, self.repo, account, &store, saved);
                unsubscribe::report(saved, account.provider, store.keys(), as_of, trust)
            })
            .transpose()?;
        let name = name(account);
        Ok(Side::new(
            name,
            saved.as_ref(),
            report.as_ref(),
            recovering,
            as_of,
        ))
    }
    /// Saves a change that stays on this Mac.
    fn change(
        &self,
        account: &AccountId,
        change: impl FnOnce(&mut AccountState, &Account, &EncryptedStore) -> Result<(), String>,
    ) -> Result<(), String> {
        let account = (self.repo.load(account)).map_err(|_| "Account unavailable")?;
        let store = open_reconciled(self.repo, &account)?;
        let mut saved = self.journal.load(&account.id, &store)?;
        change(&mut saved, &account, &store)?;
        store
            .save_state(&mut saved)
            .map_err(|_| "Persist subscription choice")?;
        Ok(())
    }
    /// Adds what the user says about `entry` to its record, and to the copy in
    /// every other account that shares the request. It may have nothing to add.
    fn note(
        &self,
        account: &AccountId,
        entry: &str,
        event: impl FnOnce(&AccountState) -> Result<Option<Event>, String>,
    ) -> Result<(), String> {
        let mut copies = Vec::new();
        for other in self.repo.list().map_err(|_| "Accounts unavailable")? {
            let store = if other.id == *account {
                open_reconciled(self.repo, &other)?
            } else {
                let store = (self.repo.store(&other)).map_err(|_| "Account storage unavailable")?;
                if store.recovery_pending() || !scanned(&store)? {
                    // Its copy differs until the user settles the request again.
                    continue;
                }
                store
            };
            let saved = self.journal.load(&other.id, &store)?;
            let record = saved.unsubscribe.record(entry);
            if other.id == *account || record.is_some_and(|r| r.shared.is_some()) {
                copies.push((other.id == *account, store, saved));
            }
        }
        copies.sort_by_key(|(named, ..)| !named);
        let (_, _, named) = copies.first().ok_or("Account unavailable")?;
        let Some(event) = event(named)? else {
            return Ok(());
        };
        let shared = (named.unsubscribe.record(entry)).is_some_and(|r| r.shared.is_some());
        for (named, store, mut saved) in copies {
            if named || shared {
                unsubscribe::record_event(&mut saved, entry, event.clone())?;
                (store.save_state(&mut saved)).map_err(|_| "Persist subscription choice")?;
            }
        }
        Ok(())
    }
    /// Checks the filing rules of one account at its provider. A check that fails
    /// changes nothing, and the view says so.
    fn check_filing(&self, account: &AccountId) -> Result<(), String> {
        let Self { state, repo, .. } = self;
        let account = (repo.load(account)).map_err(|_| "Account unavailable")?;
        let store = open_reconciled(repo, &account)?;
        let mut saved = self.journal.load(&account.id, &store)?;
        match super::subscription_filing::access(state, repo, &account, &store, &saved) {
            filing::Access::MadeUp => {
                filing::check_made_up(&mut saved, super::subscription_run::now())
                    .map_err(|_| "Mailroom cannot read the made-up rules")?;
                store.save_state(&mut saved).map_err(|e| e.to_string())?;
            }
            filing::Access::Mailroom { .. } => {
                let _ = super::subscription_filing::check(repo, &account, &store, &mut saved);
            }
            filing::Access::User => {
                return Err("Mailroom cannot read the rules of this account".into());
            }
        }
        Ok(())
    }
}

fn confirmation_plan<'a>(
    previews: impl Iterator<Item = &'a Preview>,
    receipt: &str,
) -> crate::confirmation::Plan {
    crate::confirmation::Plan {
        exact_receipt: receipt.into(),
        actions: previews
            .flat_map(|p| unsubscribe::confirmation_plan(p).actions)
            .collect(),
    }
}
/// What the macOS dialog says about `prepared`, if any action reaches outside this Mac.
fn summary(prepared: &Prepared) -> Option<Summary> {
    let actions = prepared.reviews.iter().flat_map(|r| {
        let login = r.account.login.as_str();
        r.preview.actions.iter().map(move |a| (login, a))
    });
    unsubscribe::approval::summary(&actions.collect::<Vec<_>>())
}
/// Binds the whole list to the first account's key. A list that reaches outside
/// this Mac also belongs to the armed session, so switching live writes needs a
/// fresh review.
fn receipt<'a>(
    state: &AppState,
    input: &Input,
    store: &EncryptedStore,
    previews: impl Iterator<Item = (&'a AccountId, &'a Preview)>,
) -> Result<String, String> {
    let previews: Vec<_> = previews.collect();
    let runs = (previews.iter().flat_map(|(_, p)| &p.actions)).any(ActionPlan::runs);
    let session = (runs && !made_up(state))
        .then(|| state.accounts.armed_session())
        .flatten();
    let payload = zeroize::Zeroizing::new(
        serde_json::to_vec(&("separate-subscriptions-v1", input, previews, session))
            .map_err(|_| "Review encoding")?,
    );
    Ok(store
        .keys()
        .binding_for(b"mailroom/unsubscribe-list-confirm/v1", &payload))
}

/// One account's selections, planned but not yet bound to a receipt.
struct Planned {
    account: Account,
    store: EncryptedStore,
    saved: AccountState,
    draft: Draft,
}
/// The exact plan for everything that can run.
struct Prepared {
    reviews: Vec<AccountReview>,
    /// The selections that stayed in.
    input: Input,
    receipt: String,
    set_aside: Vec<SetAside>,
}

impl Prepared {
    /// The facts that the review shows about each action that can run.
    fn shown_facts(&self) -> Result<BTreeMap<Key, String>, String> {
        let actions = || self.reviews.iter().flat_map(|r| &r.preview.actions);
        let mut shown = BTreeMap::new();
        for target in &self.input.selections {
            let copies = copies_of(target, actions()).into_iter();
            let facts: Vec<_> = copies
                .map(unsubscribe::shown_facts)
                .collect::<Result<_, _>>()?;
            if !facts.is_empty() {
                shown.insert(key(target), facts.concat());
            }
        }
        Ok(shown)
    }
}
impl Session<'_> {
    /// Builds the plan again from what is saved now. `facts` still hold, because the
    /// operation lock keeps every account unchanged since `prepare`.
    fn revalidate(
        &self,
        prepared: &Prepared,
        facts: &Facts,
    ) -> Result<crate::confirmation::Plan, String> {
        let mut previews = Vec::new();
        for r in &prepared.reviews {
            let saved = self
                .journal
                .load(&r.account.id, &r.store)
                .map_err(|_| "Revalidate subscription state")?;
            ledger_fresh(&saved, self.guard.as_ref())?;
            let (copies, own): (Vec<_>, Vec<_>) =
                (r.preview.actions.iter()).partition(|a| a.shared.is_some());
            let input = ReviewInput {
                selections: own.iter().map(|a| selection(a)).collect(),
                ..r.input.clone()
            };
            let provider = r.account.provider;
            let keys = r.store.keys();
            let trust = trust(self.state, self.repo, &r.account, &r.store, &saved);
            let unsettled = &facts.unsettled;
            let mut draft = unsubscribe::plan(&saved, provider, keys, &input, trust, unsettled)?;
            if !draft.set_aside.is_empty() {
                return Err("A selected action is unavailable".into());
            }
            // These come from `facts`, which cover every account.
            for (action, reviewed) in draft.actions.iter_mut().zip(own) {
                action.lifted_keeps.clone_from(&reviewed.lifted_keeps);
                action.reaches.clone_from(&reviewed.reaches);
            }
            draft.actions.extend(copies.into_iter().cloned());
            let preview = unsubscribe::seal(&saved, provider, keys, &r.input, trust, draft)?;
            previews.push(preview);
        }
        let ids = prepared.reviews.iter().map(|r| &r.account.id);
        let receipt = receipt(
            self.state,
            &prepared.input,
            &prepared.reviews[0].store,
            ids.zip(&previews),
        )?;
        Ok(confirmation_plan(previews.iter(), &receipt))
    }

    /// Plans every selection by itself, across all accounts. Whatever cannot run
    /// stays out with its reason.
    fn plan(&self, input: &Input, facts: &Facts) -> Result<(Vec<Planned>, Vec<SetAside>), String> {
        if input.selections.is_empty() || input.selections.len() > 64 {
            return Err("Choose 1..64 separate subscriptions".into());
        }
        let Self {
            state,
            repo,
            journal,
            guard,
        } = self;
        // Each account's own selections and its copies of the shared requests.
        let mut selected: BTreeMap<String, (Vec<&Target>, Vec<ActionPlan>)> = BTreeMap::new();
        let mut seen = BTreeSet::new();
        let mut out: BTreeMap<Key, Reason> = BTreeMap::new();
        // Why neither an account's own request nor the shared one is possible.
        let mut withheld: BTreeMap<Key, Withheld> = BTreeMap::new();
        // Which selection asks for each shared request.
        let mut asked: BTreeMap<String, Key> = BTreeMap::new();
        for target in &input.selections {
            if !seen.insert(key(target)) {
                return Err("Duplicate exact subscription".into());
            }
            let account = target.account.as_str().to_owned();
            if !target.shared {
                selected.entry(account).or_default().0.push(target);
                continue;
            }
            let copies = match (facts.refuse_requests(), facts.offer(target)) {
                (Some(reason), _) => Err(reason),
                (None, None) => Err(Reason::Unavailable),
                (None, Some(offer)) if asked.contains_key(&offer.id) => Err(Reason::SameList),
                (None, Some(offer)) => offer.copies(&target.method).inspect(|_| {
                    asked.insert(offer.id.clone(), key(target));
                }),
            };
            match copies {
                Ok(copies) => {
                    for copy in copies {
                        let account = selected.entry(copy.account.clone()).or_default();
                        account.1.push(copy);
                    }
                }
                Err(reason) => {
                    out.insert(key(target), reason);
                }
            }
        }
        let key_of = |action: &ActionPlan| match &action.shared {
            Some(shared) => asked[&shared.id].clone(),
            None => (action.account.clone(), action.subscription.clone(), false),
        };
        let mut obstacles = BTreeMap::new();
        let mut planned = Vec::new();
        for (account, (targets, copies)) in selected {
            let account = AccountId::new(&account)
                .and_then(|id| {
                    repo.load(&id)
                        .map_err(|_| crate::census::CensusError::Storage)
                })
                .map_err(|_| "Account unavailable")?;
            let store = repo
                .store(&account)
                .map_err(|_| "Account storage unavailable")?;
            if store.recovery_pending() {
                let own = targets.iter().map(|t| key(t));
                let keys = own.chain(copies.iter().map(key_of));
                out.extend(keys.map(|key| (key, Reason::AccountRecovering)));
                continue;
            }
            let mut saved = journal.load(&account.id, &store)?;
            sync_ledger(
                &mut saved,
                &store,
                &repo
                    .workspace_context(&account, &store)
                    .map_err(|e| e.to_string())?,
                guard.as_ref(),
            )?;
            let mut selections = Vec::new();
            for target in targets {
                match facts.refuse_requests() {
                    Some(reason) if unsubscribe::is_request(&target.method) => {
                        out.insert(key(target), reason);
                    }
                    _ => selections.push(Selection {
                        subscription: target.subscription.clone(),
                        method: target.method.clone(),
                        filing: target.filing.clone(),
                    }),
                }
            }
            let mut draft = unsubscribe::plan(
                &saved,
                account.provider,
                store.keys(),
                &ReviewInput {
                    as_of: input.as_of,
                    selections,
                    folders: input.folders.clone(),
                },
                trust(state, repo, &account, &store, &saved),
                &facts.unsettled,
            )?;
            let id = || account.id.as_str().to_owned();
            obstacles.extend(
                std::mem::take(&mut draft.obstacles)
                    .into_iter()
                    .map(|(subscription, obstacle)| ((id(), subscription, false), obstacle)),
            );
            out.extend(
                draft
                    .set_aside
                    .drain(..)
                    .map(|(selection, reason)| ((id(), selection.subscription, false), reason)),
            );
            draft.actions.extend(copies);
            // A **Keep** still holds for its own account after the alias left it.
            let own_keeps: Vec<_> = (facts.lifted.iter())
                .filter(|(name, _, _)| name.account == account.id.as_str())
                .map(|(_, keep, _)| keep.clone())
                .collect();
            draft.actions.retain_mut(|action| {
                let reason = if let Err(why) = facts.alone(action, journal.now) {
                    withheld.extend(why.map(|why| (key_of(action), why)));
                    why.map_or(Reason::Unavailable, Withheld::reason)
                } else if unsubscribe::meets(action, &facts.kept)
                    || unsubscribe::meets(action, &own_keeps)
                {
                    Reason::Kept
                } else if unsubscribe::meets(action, &facts.requested) {
                    Reason::SameList
                } else {
                    for (name, keep, until) in &facts.lifted {
                        if unsubscribe::meets(action, std::slice::from_ref(keep))
                            && name.account != action.account
                        {
                            action.lift_keep(name, *until);
                        }
                    }
                    return true;
                };
                out.insert(key_of(action), reason);
                false
            });
            planned.push(Planned {
                account,
                store,
                saved,
                draft,
            });
        }
        // In the order of the selection, which decides between two requests.
        let actions: Vec<_> = input
            .selections
            .iter()
            .filter(|t| !out.contains_key(&key(t)))
            .map(|t| {
                let actions = planned.iter().flat_map(|p: &Planned| &p.draft.actions);
                (t, copies_of(t, actions))
            })
            .collect();
        let (targets, plans): (Vec<_>, Vec<_>) = actions.into_iter().unzip();
        let left = |keep: &ActionPlan| {
            left_account(&facts.sides, &keep.account, keep.address(), journal.now)
        };
        for (i, reason) in unsubscribe::conflicts(&plans, |keep| left(keep).is_some()) {
            out.insert(key(targets[i]), reason);
        }
        // A **Keep** of the same selection is saved with it, so it counts like the
        // earlier ones.
        let keeps: Vec<_> = (planned.iter())
            .flat_map(|p| p.draft.actions.iter().map(|a| (name(&p.account), a)))
            .filter(|(_, a)| a.method == Method::Keep)
            .filter_map(|(name, keep)| Some((name, left(keep)?, keep.clone())))
            .collect();
        for p in &mut planned {
            p.draft.actions.retain(|a| !out.contains_key(&key_of(a)));
            for action in (p.draft.actions.iter_mut()).filter(|a| unsubscribe::stops(&a.method)) {
                if let Ok(proven) = shared::proven(&facts.sides, action.address(), journal.now) {
                    action.reach(proven);
                }
            }
            for action in
                (p.draft.actions.iter_mut()).filter(|a| unsubscribe::is_request(&a.method))
            {
                let lifted = keeps
                    .iter()
                    .filter(|(name, _, k)| name.account != action.account && k.overlaps(action));
                for (name, until, _) in lifted.collect::<Vec<_>>() {
                    action.lift_keep(name, *until);
                }
            }
        }
        let set_aside = input
            .selections
            .iter()
            .filter_map(|target| {
                Some(SetAside {
                    reason: *out.get(&key(target))?,
                    withheld: (facts.offer(target))
                        .filter(|_| target.shared)
                        .and_then(|o| o.withheld)
                        .or_else(|| withheld.get(&key(target)).copied()),
                    obstacle: obstacles.remove(&key(target)),
                    target: target.clone(),
                })
            })
            .collect();
        Ok((planned, set_aside))
    }

    fn prepare(&self, input: &Input, facts: &Facts) -> Result<Prepared, String> {
        let (planned, set_aside) = self.plan(input, facts)?;
        let mut reviews = Vec::new();
        for Planned {
            account,
            store,
            saved,
            draft,
        } in planned
        {
            if draft.actions.is_empty() {
                continue;
            }
            let single = ReviewInput {
                as_of: input.as_of,
                selections: draft.actions.iter().map(selection).collect(),
                folders: input.folders.clone(),
            };
            let trust = trust(self.state, self.repo, &account, &store, &saved);
            let preview = unsubscribe::seal(
                &saved,
                account.provider,
                store.keys(),
                &single,
                trust,
                draft,
            )?;
            reviews.push(AccountReview {
                account,
                store,
                saved,
                input: single,
                preview,
            });
        }
        let mut left = input.clone();
        left.selections
            .retain(|t| !set_aside.iter().any(|s| s.target == *t));
        let receipt = match reviews.first() {
            Some(first) => receipt(
                self.state,
                &left,
                &first.store,
                reviews.iter().map(|r| (&r.account.id, &r.preview)),
            )?,
            None => String::new(),
        };
        Ok(Prepared {
            reviews,
            input: left,
            receipt,
            set_aside,
        })
    }

    /// Offers `prepared` for confirmation and remembers what the user sees.
    fn offer(
        &self,
        prepared: Prepared,
        known: BTreeSet<String>,
    ) -> Result<serde_json::Value, Refusal> {
        if prepared.reviews.is_empty() {
            return Err(Refusal::NothingLeft(prepared.set_aside));
        }
        let previews: Vec<_> = prepared.reviews.iter().map(|r| &r.preview).collect();
        let accounts = &self.state.accounts;
        let plan = confirmation_plan(previews.iter().copied(), &prepared.receipt);
        let (handle, request) = accounts.offer(plan, summary(&prepared))?;
        let mut shown = Shown {
            input: prepared.input.clone(),
            receipt: prepared.receipt.clone(),
            facts: prepared.shown_facts()?,
            known,
            at: Instant::now(),
        };
        shown
            .input
            .selections
            .extend(prepared.set_aside.iter().map(|s| s.target.clone()));
        let mut open = accounts.subscriptions.shown.lock().expect("reviews");
        open.retain(|_, s| s.at.elapsed() < crate::confirmation::LIFETIME);
        open.insert(handle.clone(), shown);
        Ok(json!({
            "previews": previews,
            "set_aside": prepared.set_aside,
            "input": prepared.input,
            "receipt": handle,
            "confirmation_action": CONFIRM,
            "local_mail_confirmation": previews.iter().find_map(|p| p.local_mail_confirmation),
            "confirmation": request,
        }))
    }

    /// Runs the reviewed batch. When a fact changed since the review, it saves and
    /// sends nothing and answers with what is left for a new confirmation.
    fn confirm(
        &self,
        input: Input,
        handle: &str,
        confirmation_action: &str,
        mail_action: Option<&str>,
    ) -> Result<Option<serde_json::Value>, Refusal> {
        let Self { state, repo, .. } = self;
        let shown = state
            .accounts
            .subscriptions
            .shown
            .lock()
            .expect("reviews")
            .remove(handle)
            .ok_or("Unknown or consumed confirmation request")?;
        if confirmation_action != CONFIRM || !shown.covers(&input) {
            return Err("Exact multi-account subscription list changed".into());
        }
        // Before the receipt, which belongs to the session of the review.
        let session = state.accounts.armed_session();
        let mut facts = self.facts(input.as_of)?;
        let choices = facts.choices();
        let known = facts.leave_out(|id| shown.known.contains(id));
        let prepared = self.prepare(&input, &facts)?;
        let changed = changed_since(&shown, &prepared)?;
        if !changed.is_empty() || prepared.receipt != shown.receipt {
            drop(prepared);
            let mut left = input;
            left.selections.retain(|t| {
                shown.facts.contains_key(&key(t)) && !changed.iter().any(|s| s.target == *t)
            });
            let review = if left.selections.is_empty() {
                None
            } else {
                let prepared = self.prepare(&left, &facts)?;
                Some(self.offer(prepared, choices)?)
            };
            return Ok(Some(json!({"set_aside": changed, "review": review})));
        }
        let mail = |p: &Preview| p.local_mail_confirmation;
        if prepared
            .reviews
            .iter()
            .any(|r| mail(&r.preview).is_some_and(|a| mail_action != Some(a)))
        {
            return Err("Exact multi-account subscription list changed".into());
        }
        let current = confirmation_plan(
            prepared.reviews.iter().map(|r| &r.preview),
            &prepared.receipt,
        );
        let consent = state
            .accounts
            .confirmations_for(summary(&prepared).is_some())
            .lock()
            .expect("confirmations")
            .confirm(handle, &current, || self.revalidate(&prepared, &facts))?;
        if consent
            .receipt()
            .as_bytes()
            .ct_eq(prepared.receipt.as_bytes())
            .unwrap_u8()
            != 1
        {
            return Err("Exact subscription receipt changed".into());
        }
        let now = now();
        let id = format!("{:032x}", rand::random::<u128>());
        let actions = || prepared.reviews.iter().flat_map(|r| &r.preview.actions);
        let known = known
            .iter()
            .filter(|c| actions().any(|a| unsubscribe::meets(a, std::slice::from_ref(c))))
            .map(|c| c.id.clone())
            .collect();
        let snapshots: Vec<_> = prepared.reviews.iter().map(|r| r.saved.clone()).collect();
        let mut runs = Vec::new();
        for mut r in prepared.reviews {
            let ids = unsubscribe::confirm(
                &mut r.saved,
                &id,
                &prepared.receipt,
                &r.preview,
                &r.preview.receipt,
                r.preview.confirmation_action,
                mail_action,
                now,
            )?;
            runs.push(AccountRun {
                account: r.account,
                store: r.store,
                saved: r.saved,
                actions: ids.into_iter().zip(r.preview.actions).collect(),
                set_aside: Vec::new(),
            });
        }
        let mut batch = SubscriptionBatch {
            id,
            created_at: now,
            as_of: Some(prepared.input.as_of),
            phase: BatchPhase::Staged,
            cancelled: false,
            actions: runs
                .iter()
                .flat_map(|r| {
                    r.actions.iter().map(|(entry, _)| BatchAction {
                        account: r.account.id.clone(),
                        entry: entry.clone(),
                        progress: Progress::Waiting,
                    })
                })
                .collect(),
            known,
        };
        save_approvals(&repo.paths.data, &mut runs, &snapshots, &mut batch)?;
        run(
            state,
            repo,
            self.guard.as_ref(),
            &mut runs,
            batch,
            false,
            session,
        )?;
        Ok(None)
    }

    /// Continues the waiting actions of the batch `id` under its original approval.
    /// The journal must show that an action never started, and the account must hold
    /// its approval, still in time, and nothing after it.
    fn resume(&self, id: &str) -> Result<(), String> {
        const OVER: &str = "Nothing in this batch can continue. Review the actions again";
        let Self {
            state,
            repo,
            journal,
            ..
        } = self;
        // The first approval still counts in a later session, but the rest of the batch
        // stays in this one.
        let session = state.accounts.armed_session();
        let batch = find(journal, id)?;
        if batch.phase != BatchPhase::Executing || batch.cancelled {
            return Err(OVER.into());
        }
        let standing = self.standing(&self.records()?)?;
        let chosen = batch.entries(|id| standing.get(id).is_some_and(|s| s.can_continue));
        let facts = self.facts(batch.as_of.ok_or(OVER)?)?;
        let mut runs = self.replan(batch, facts, &chosen)?;
        if runs.is_empty() {
            return Err(OVER.into());
        }
        run(
            state,
            repo,
            self.guard.as_ref(),
            &mut runs,
            batch.clone(),
            true,
            session,
        )
    }

    /// Plans the `chosen` actions of `batch` again, as the accounts are
    /// now. Whatever is no longer as the user approved it is set aside. A shared
    /// request counts only while every one of its accounts holds a chosen copy.
    fn replan(
        &self,
        batch: &SubscriptionBatch,
        mut facts: Facts,
        chosen: &BTreeSet<&str>,
    ) -> Result<Vec<AccountRun>, String> {
        let mut entries: BTreeMap<Key, String> = BTreeMap::new();
        let mut input = Input {
            as_of: batch.as_of.ok_or("This batch cannot continue")?,
            selections: Vec::new(),
            // Only local choices name a folder, and those never wait.
            folders: Folders {
                personal: "Muted".into(),
                business: "Muted".into(),
            },
        };
        // The same for a shared request, by its offer.
        let mut offered: BTreeMap<String, String> = BTreeMap::new();
        let mut open = Open::default();
        let mut copies: BTreeMap<String, Target> = BTreeMap::new();
        let accounts: BTreeSet<&str> = batch.actions.iter().map(|a| a.account.as_str()).collect();
        for account in accounts {
            let account = AccountId::new(account).map_err(|_| "Invalid account")?;
            let opened = self.repo.load(&account).map_err(|e| e.to_string());
            let Ok(store) = opened.and_then(|account| open_reconciled(self.repo, &account)) else {
                // Its actions keep waiting, and the other accounts go on.
                continue;
            };
            let saved = self.journal.load(&account, &store)?;
            for action in &saved.unsubscribe.actions {
                if !chosen.contains(action.id.as_str()) {
                    continue;
                }
                let target = Target {
                    account: account.clone(),
                    subscription: action.subscription.clone(),
                    method: action.method.clone(),
                    shared: action.shared.is_some(),
                    filing: action.filing().and_then(|(_, choice)| choice.cloned()),
                };
                open.add(&action.id, action.shared.as_ref());
                if action.shared.is_some() {
                    copies.entry(action.id.clone()).or_insert(target);
                    continue;
                }
                entries.insert(key(&target), action.id.clone());
                input.selections.push(target);
            }
        }
        for (entry, target) in copies {
            if open.can_continue(&entry) {
                entries.insert(key(&target), entry);
                input.selections.push(target);
            }
        }
        if input.selections.is_empty() {
            return Ok(Vec::new());
        }
        // By ID, because two batches can overlap in time.
        facts.leave_out(|id| batch.known.iter().any(|k| k == id));
        for target in input.selections.iter().filter(|t| t.shared) {
            offered.extend(
                (facts.offer(target)).map(|o| (o.id.clone(), entries[&key(target)].clone())),
            );
        }
        let (planned, set_aside) = self.plan(&input, &facts)?;
        let mut runs: Vec<AccountRun> = Vec::new();
        for p in planned {
            let mut run = AccountRun {
                actions: Vec::new(),
                set_aside: set_aside
                    .iter()
                    .filter(|s| !s.target.shared && s.target.account == p.account.id)
                    .map(|s| (entries[&key(&s.target)].clone(), s.reason))
                    .collect(),
                account: p.account,
                store: p.store,
                saved: p.saved,
            };
            for action in p.draft.actions {
                let entry = match &action.shared {
                    Some(part) => &offered[&part.id],
                    None => &entries[&(action.account.clone(), action.subscription.clone(), false)],
                }
                .clone();
                if unsubscribe::matches_approval(&run.saved, &entry, &action) {
                    run.actions.push((entry, action));
                } else {
                    run.set_aside.push((entry, Reason::Changed));
                }
            }
            runs.push(run);
        }
        // What stops one copy of a shared request stops all of them.
        let mut stopped: BTreeMap<String, Reason> = (set_aside.iter())
            .filter(|s| s.target.shared)
            .map(|s| (entries[&key(&s.target)].clone(), s.reason))
            .collect();
        for run in &runs {
            let copies = |entry: &String| offered.values().any(|shared| shared == entry);
            let copies = run.set_aside.iter().filter(|(entry, _)| copies(entry));
            stopped.extend(copies.cloned());
        }
        for (entry, reason) in stopped {
            for id in (batch.actions.iter())
                .filter(|a| a.entry == entry)
                .map(|a| &a.account)
            {
                let known = runs.iter().position(|r| r.account.id == *id);
                let i = match known {
                    Some(i) => i,
                    None => {
                        let account = self.repo.load(id).map_err(|_| "Account unavailable")?;
                        let store = open_reconciled(self.repo, &account)?;
                        runs.push(AccountRun {
                            saved: self.journal.load(id, &store)?,
                            account,
                            store,
                            actions: Vec::new(),
                            set_aside: Vec::new(),
                        });
                        runs.len() - 1
                    }
                };
                runs[i].actions.retain(|(e, _)| *e != entry);
                runs[i].set_aside.retain(|(e, _)| *e != entry);
                runs[i].set_aside.push((entry.clone(), reason));
            }
        }
        Ok(runs)
    }

    /// What may still happen to each action in `records`. The page counts by this
    /// and `resume` picks by it, so both mean the same requests.
    fn standing(&self, records: &Records) -> Result<BTreeMap<String, Standing>, String> {
        let mut standing: BTreeMap<_, _> = (records.by_id.values())
            .filter(|record| !record.earlier)
            .map(|record| {
                let about = Standing {
                    subscriptions: records.subscriptions[&record.entry.id].clone(),
                    ..Standing::default()
                };
                (record.entry.id.clone(), about)
            })
            .collect();
        standing.extend(records.filings.iter().map(|(id, change)| {
            let about = Standing {
                subscriptions: records.subscriptions[id].clone(),
                filing: change.report.clone(),
                ..Standing::default()
            };
            (id.clone(), about)
        }));
        if let Some(journal) = &self.journal.batches {
            open_requests(journal, &records.by_id, &mut standing);
            open_filings(journal, &records.filings, &mut standing);
            self.compare(&journal.batches, records, &mut standing)?;
        }
        for (id, standing) in &mut standing {
            // Only an approval in time that nothing followed has not started.
            standing.can_continue =
                standing.open && standing.changed.is_none() && records.not_started(id);
        }
        Ok(standing)
    }

    /// The records of every account that Mailroom can read now, by ID.
    fn records(&self) -> Result<Records, String> {
        let mut records = Records::default();
        for account in self.repo.list().map_err(|_| "Accounts unavailable")? {
            let Ok(store) = open_reconciled(self.repo, &account) else {
                continue;
            };
            if scanned(&store)? {
                records.add(&account.id, &self.journal.load(&account.id, &store)?);
            }
        }
        Ok(records)
    }

    /// Records that the user leaves out the request `entry` or has seen its
    /// problem. That also settles the older requests it replaced, which would
    /// otherwise ask again. One that still waits is cancelled first.
    fn dismiss(&self, account: &AccountId, entry: &str) -> Result<(), String> {
        let mut left = vec![(account.clone(), entry.to_owned())];
        let mut waiting = BTreeSet::new();
        if let Some(journal) = &self.journal.batches {
            left.extend(replaced_by(journal, &self.records()?, entry));
            let mut journal = journal.clone();
            for batch in &mut journal.batches {
                for (_, id) in &left {
                    if batch.waiting().any(|a| a.entry == *id) {
                        let reason = Reason::Cancelled;
                        batch.set(id, Progress::NotSent { reason });
                        waiting.insert(id.clone());
                    }
                }
            }
            // The journal goes first, because only it holds the reason.
            if !waiting.is_empty() {
                save_batches(&self.repo.paths.data, &journal)?;
            }
        }
        // Each note reaches every copy of a shared request.
        let mut noted = BTreeSet::new();
        left.retain(|(_, id)| noted.insert(id.clone()));
        // The newest goes last. If an older one cannot be saved, it still asks.
        for (account, id) in left.iter().rev() {
            if waiting.contains(id) {
                self.note(account, id, |_| {
                    Ok(Some(unsubscribe::not_sent(Reason::Cancelled, now())))
                })?;
            }
            self.note(account, id, |saved| unsubscribe::dismiss(saved, id))?;
        }
        Ok(())
    }

    /// Notes what changed since the user approved each open request.
    fn compare(
        &self,
        batches: &[SubscriptionBatch],
        records: &Records,
        standing: &mut BTreeMap<String, Standing>,
    ) -> Result<(), String> {
        for batch in batches {
            let open = batch.entries(|id| standing.get(id).is_some_and(|s| s.open));
            let (false, Some(as_of)) = (open.is_empty(), batch.as_of) else {
                continue;
            };
            // The page says separately that Mailroom sends no request now.
            let facts = Facts {
                refused: None,
                ..self.facts(as_of)?
            };
            let runs = self.replan(batch, facts, &open)?;
            // Without one of its accounts, a shared request cannot be judged or sent.
            let planned = |id: &str| {
                (runs.iter()).any(|r| {
                    r.actions.iter().any(|(e, _)| e == id)
                        || r.set_aside.iter().any(|(e, _)| e == id)
                })
            };
            let lost: Vec<String> = (open.iter())
                .filter(|id| {
                    let shared = records.by_id.get(**id).is_some_and(|r| r.shared.is_some());
                    shared && !planned(id)
                })
                .map(|id| (*id).to_owned())
                .collect();
            for id in lost {
                standing.entry(id).or_default().changed = Some(Reason::Unavailable);
            }
            for (id, reason) in runs.into_iter().flat_map(|r| r.set_aside) {
                standing.entry(id).or_default().changed = Some(reason);
            }
        }
        Ok(())
    }
}

/// What the accounts say about each action, by the ID of its record.
#[derive(Default)]
struct Records {
    /// The copies of a shared request are one record.
    by_id: BTreeMap<String, Record>,
    /// The row each action is about, in every account that holds a copy of it.
    subscriptions: BTreeMap<String, BTreeMap<String, String>>,
    /// The changes to filing rules, which are no records of a request.
    filings: BTreeMap<String, FilingChange>,
}
struct FilingChange {
    /// The account and the rule that it changes.
    rule: (String, String),
    waiting: bool,
    report: Option<serde_json::Value>,
}
impl Records {
    /// Whether the user approved the action `id` and nothing followed.
    fn not_started(&self, id: &str) -> bool {
        let request = self.by_id.get(id).map(|r| r.claim);
        request == Some(unsubscribe::Claim::NotStarted)
            || self.filings.get(id).is_some_and(|change| change.waiting)
    }
    fn add(&mut self, account: &AccountId, saved: &AccountState) {
        for action in &saved.unsubscribe.actions {
            let Some((rule, _)) = action.filing() else {
                continue;
            };
            (self.subscriptions.entry(action.id.clone()).or_default())
                .insert(account.as_str().into(), action.subscription.clone());
            let change = FilingChange {
                rule: (account.as_str().into(), rule.into()),
                waiting: saved.unsubscribe.not_started.contains(&action.id),
                report: filing::report(saved, action),
            };
            self.filings.insert(action.id.clone(), change);
        }
        for record in saved.unsubscribe.records() {
            let id = record.entry.id.clone();
            (self.subscriptions.entry(id.clone()).or_default())
                .insert(account.as_str().into(), record.entry.subscription.clone());
            // A shared request has not started only while no copy says otherwise.
            let started =
                |r: &Record| r.shared.is_some() && r.claim != unsubscribe::Claim::NotStarted;
            if !self.by_id.get(&id).is_some_and(started) {
                self.by_id.insert(id, record);
            }
        }
    }
}

/// Finds the requests of `batches` that have not gone out and that the user has
/// yet to decide about. They dismiss one to leave it. A later batch with a
/// request or a **Keep** for the same list decides about it too.
fn open_requests(
    batches: &unsubscribe::batch::BatchJournal,
    records: &BTreeMap<String, Record>,
    standing: &mut BTreeMap<String, Standing>,
) {
    let last = batches.last_batches();
    let mut decided = BTreeSet::new();
    for (i, batch) in batches.batches.iter().enumerate().rev() {
        let own: Vec<_> = (batch.actions.iter())
            .filter(|a| last[&a.entry] == i)
            .filter_map(|a| Some((a, records.get(&a.entry)?)))
            .collect();
        for (action, record) in &own {
            let unsent = matches!(
                action.progress,
                Progress::Waiting | Progress::NotSent { .. }
            );
            let undecided = record.needs_attention
                || record.stopped()
                || record.claim == unsubscribe::Claim::NotStarted;
            if let Some(standing) = standing.get_mut(&action.entry) {
                standing.open = unsent
                    && undecided
                    && batch.as_of.is_some()
                    && unsubscribe::is_request(&record.entry.method)
                    && !decided.contains(&record.list_key());
            }
        }
        decided.extend(
            own.iter()
                .filter(|(_, r)| {
                    unsubscribe::is_request(&r.entry.method) || unsubscribe::keep_in_force(r)
                })
                .map(|(_, r)| r.list_key()),
        );
    }
}
/// Finds the changes to filing rules that never started. A later change to the
/// same rule decides about it instead.
fn open_filings(
    journal: &unsubscribe::batch::BatchJournal,
    filings: &BTreeMap<String, FilingChange>,
    standing: &mut BTreeMap<String, Standing>,
) {
    let mut decided = BTreeSet::new();
    for batch in journal.batches.iter().rev() {
        for action in &batch.actions {
            let Some(change) = filings.get(&action.entry) else {
                continue;
            };
            let undecided = decided.insert(&change.rule);
            if let Some(standing) = standing.get_mut(&action.entry) {
                standing.open = change.waiting && undecided && batch.as_of.is_some();
            }
        }
    }
}
/// The unsent requests for the same list in batches older than the one of `entry`.
fn replaced_by(
    journal: &unsubscribe::batch::BatchJournal,
    records: &Records,
    entry: &str,
) -> Vec<(AccountId, String)> {
    use unsubscribe::Claim::{NotSent, NotStarted};
    let last = journal.last_batches();
    let (Some(newest), Some(record)) = (last.get(entry), records.by_id.get(entry)) else {
        return Vec::new();
    };
    if !unsubscribe::is_request(&record.entry.method) {
        return Vec::new();
    }
    let unsent = |r: &Record| r.claim == NotStarted || (r.claim == NotSent && r.needs_attention);
    let older = journal.batches[..*newest].iter().enumerate();
    older
        .flat_map(|(i, batch)| batch.actions.iter().map(move |action| (i, action)))
        .filter(|(i, action)| {
            last[&action.entry] == *i
                && (records.subscriptions.get(&action.entry))
                    .is_some_and(|held| held.contains_key(action.account.as_str()))
                && records.by_id.get(&action.entry).is_some_and(|r| {
                    unsent(r)
                        && unsubscribe::is_request(&r.entry.method)
                        && r.list_key() == record.list_key()
                })
        })
        .map(|(_, action)| (action.account.clone(), action.entry.clone()))
        .collect()
}
/// How many accounts hold each request that never started. One that several
/// accounts share continues only while every one of them still holds its copy.
#[derive(Default)]
struct Open(BTreeMap<String, (usize, usize)>);
impl Open {
    fn add(&mut self, entry: &str, shared: Option<&Shared>) {
        let needed = shared.map_or(1, |s| s.accounts.len());
        self.0.entry(entry.into()).or_insert((0, needed)).0 += 1;
    }
    fn can_continue(&self, entry: &str) -> bool {
        (self.0.get(entry)).is_some_and(|(held, needed)| held == needed)
    }
}
/// Opens the store of an account that has no recovery left to reconcile.
pub(super) fn open_reconciled(
    repo: &Accounts,
    account: &Account,
) -> Result<EncryptedStore, String> {
    let store = repo
        .store(account)
        .map_err(|_| "Account storage unavailable")?;
    if store.recovery_pending() {
        return Err("Fresh provider evidence and reconciliation required after recovery".into());
    }
    Ok(store)
}

/// Which actions of the review can no longer run as the user saw them.
fn changed_since(shown: &Shown, prepared: &Prepared) -> Result<Vec<SetAside>, String> {
    let now = prepared.shown_facts()?;
    Ok(shown
        .input
        .selections
        .iter()
        .filter_map(|target| {
            let before = shown.facts.get(&key(target))?;
            let stopped = match now.get(&key(target)) {
                Some(facts) if facts == before => return None,
                Some(_) => None,
                None => prepared.set_aside.iter().find(|s| s.target == *target),
            };
            Some(stopped.cloned().unwrap_or_else(|| SetAside {
                target: target.clone(),
                reason: Reason::Changed,
                withheld: None,
                obstacle: None,
            }))
        })
        .collect())
}

/// A record with the key it shares with the rows of its list.
#[derive(Serialize)]
struct HistoryRecord {
    list_key: String,
    /// The list's name as the record saved it, in lowercase.
    list_name: Option<String>,
    #[serde(flatten)]
    record: Record,
}

/// Judges follow-up over all accounts, because one list can reach one address
/// through several of them.
fn follow_up_together<'r>(
    accounts: impl Iterator<Item = (&'r mut unsubscribe::Report, Vec<Record>)>,
    as_of: i64,
) {
    let mut rows = Vec::new();
    let mut history = Vec::new();
    // The accounts of a shared request hold one record, and each knew its own mail.
    let mut shared: BTreeMap<String, usize> = BTreeMap::new();
    for (report, records) in accounts {
        rows.extend(&mut report.rows);
        for record in records {
            if record.shared.is_some() {
                if let Some(&i) = shared.get(&record.entry.id) {
                    let copy: &mut Record = &mut history[i];
                    copy.entry.source_ids.extend(record.entry.source_ids);
                    continue;
                }
                shared.insert(record.entry.id.clone(), history.len());
            }
            history.push(record);
        }
    }
    history.sort_by_key(|record| record.entry.time);
    unsubscribe::judge_follow_up(&mut rows, &history, as_of);
}

/// The accepted requests whose list has sent mail after the 14 days in which
/// that is expected. Accounts that Mailroom cannot read now say nothing.
pub(super) fn late_requests(state: &AppState, repo: &Accounts) -> BTreeSet<String> {
    let journal = Journal::read(repo);
    let now = journal.now;
    let mut accounts = Vec::new();
    for account in repo.list().unwrap_or_default() {
        let read = open_reconciled(repo, &account).and_then(|store| {
            let saved = journal.load(&account.id, &store)?;
            let trust = trust(state, repo, &account, &store, &saved);
            let report = unsubscribe::report(&saved, account.provider, store.keys(), now, trust)?;
            Ok((report, saved.unsubscribe.records()))
        });
        accounts.extend(read);
    }
    follow_up_together(
        accounts.iter_mut().map(|(r, h)| (r, std::mem::take(h))),
        now,
    );
    (accounts.into_iter())
        .flat_map(|(report, _)| report.rows)
        .filter(|row| row.follow_up.needs_attention())
        .filter_map(|row| row.follow_up_request)
        .collect()
}

fn view(state: &AppState, as_of: i64) -> Result<serde_json::Value, String> {
    let repo = state
        .accounts
        .repository()
        .map_err(|_| "Account repository unavailable")?;
    let journal = Journal::settle(&repo);
    let mut batches = journal.batches.clone();
    let mut accounts = Vec::new();
    let mut unsettled_requests = Vec::new();
    let mut recovering_accounts = Vec::new();
    // What the accounts say about the actions of the batches.
    let mut approved_at = BTreeMap::new();
    let mut records = Records::default();
    let mut leftovers = BTreeSet::new();
    let mut unproven = false;
    let mut sides = Vec::new();
    for account in repo.list().map_err(|_| "Accounts unavailable")? {
        let store = repo
            .store(&account)
            .map_err(|_| "Account storage unavailable")?;
        if store.recovery_pending() {
            // Skipped only when its state cannot be read, and then the page names it.
            let saved = journal.load(&account.id, &store).ok();
            let found = (saved.as_ref())
                .and_then(|saved| unsettled(state, &repo, &account, &store, saved, as_of).ok());
            unsettled_requests.extend(found.unwrap_or_default());
            let name = name(&account);
            sides.push(Side::new(name, saved.as_ref(), None, true, as_of));
            recovering_accounts.push(account.id.clone());
            continue;
        }
        if !scanned(&store)? {
            sides.push(Side::new(name(&account), None, None, false, as_of));
            continue;
        }
        let mut saved = store.load_state().map_err(|_| "Census unavailable")?;
        let snapshot = state
            .accounts
            .ledger()
            .map_err(|e| e.to_string())?
            .map(|l| l.lock())
            .transpose()?;
        sync_ledger(
            &mut saved,
            &store,
            &repo
                .workspace_context(&account, &store)
                .map_err(|e| e.to_string())?,
            snapshot.as_ref(),
        )?;
        drop(snapshot);
        let recorded = batches
            .as_mut()
            .is_some_and(|b| b.settle(&account.id, &mut saved, journal.now));
        if recorded {
            store
                .save_state(&mut saved)
                .map_err(|_| "Persist unsent subscription requests")?;
        }
        journal.join(&account.id, &mut saved);
        for action in &saved.unsubscribe.actions {
            approved_at.extend(action.events.first().map(|e| (action.id.clone(), e.at)));
            if unsubscribe::local_change(&saved, &action.id) {
                leftovers.insert(action.id.clone());
            }
        }
        unproven |= unsubscribe::has_unproven_request(&saved);
        records.add(&account.id, &saved);
        if saved.census.folders.is_empty() {
            let name = name(&account);
            sides.push(Side::new(name, Some(&saved), None, false, as_of));
            continue;
        }
        let trust = trust(state, &repo, &account, &store, &saved);
        let mut report = unsubscribe::report(&saved, account.provider, store.keys(), as_of, trust)?;
        if unsubscribe::match_earlier_records(&mut saved, &report.rows) {
            store
                .save_state(&mut saved)
                .map_err(|_| "Persist matched subscription records")?;
            report.revision = saved.revision;
        }
        let name = name(&account);
        sides.push(Side::new(name, Some(&saved), Some(&report), false, as_of));
        unsettled_requests.append(&mut report.unsettled);
        let filing = filing::view(
            &saved,
            account.provider,
            trust.filing,
            unsubscribe::setup::filing_ended(&saved),
            &report.rows,
        );
        accounts.push((account.id, report, saved.unsubscribe, filing));
    }
    let offers = offers(&sides, &unsettled_requests, journal.now);
    let now = journal.now;
    follow_up_together(
        accounts.iter_mut().map(|(_, r, s, _)| (r, s.records())),
        as_of,
    );
    // Who gets each list, by the same rule as the approvals. It leaves out every list
    // whose address no current check proves.
    let mut reaches = BTreeMap::new();
    for (_, report, saved, _) in &accounts {
        let mut add = |key: String, address: &str| {
            if let (Entry::Vacant(entry), Ok(proven)) =
                (reaches.entry(key), shared::proven(&sides, address, now))
            {
                entry.insert(proven.reach);
            }
        };
        for row in &report.rows {
            add(row.list_key.clone(), row.address());
        }
        for record in saved.records() {
            if let Some(address) = record.address() {
                add(record.list_key(), address);
            }
        }
        // A rule can outlive the mail and the records of its list.
        for rule in saved.filings.values() {
            add(rule.list_key(), &rule.recipient);
        }
    }
    let standing = {
        let guard = state.accounts.ledger().map_err(|e| e.to_string())?;
        let session = Session {
            state,
            repo: &repo,
            journal,
            guard: guard.map(|l| l.lock()).transpose()?,
        };
        session.standing(&records)?
    };
    let accounts: Vec<_> = accounts
        .into_iter()
        .map(|(account, mut report, saved, filing)| {
            report.block(&unsettled_requests);
            report.share(&sides, &offers, now);
            let history: Vec<_> = (saved.records().into_iter())
                .map(|record| HistoryRecord {
                    list_key: record.list_key(),
                    list_name: record.list_name(),
                    record,
                })
                .collect();
            json!({
                "account": account,
                "report": report,
                "history": history,
                "mutes": saved.mutes,
                "filing": filing,
            })
        })
        .collect();
    let review_available = made_up(state) || state.accounts.vault_live() || permit(state).is_ok();
    let journal_unreadable = batches.is_none() || unproven && !journal_exists(&repo.paths.data);
    let last = batches
        .as_ref()
        .map(|journal| journal.last_batches())
        .unwrap_or_default();
    let batches: Vec<_> = batches
        .iter()
        .flat_map(|journal| journal.batches.iter().enumerate())
        .map(|(i, batch)| {
            let entries = || batch.actions.iter().map(|a| &a.entry);
            BatchView {
                batch,
                standing: &standing,
                approved_at: entries()
                    .filter_map(|e| approved_at.get(e).copied())
                    .min()
                    .unwrap_or(batch.created_at),
                running: false,
                leftovers: batch.phase == BatchPhase::RollbackFailed
                    && entries().any(|e| last[e] == i && leftovers.contains(e)),
            }
            .json()
        })
        .collect();
    Ok(json!({
        "accounts": accounts,
        "shared": offers,
        "reaches": reaches,
        "recovering_accounts": recovering_accounts,
        "synthetic": made_up(state),
        "review_available": review_available,
        "requests_refused": requests_refused(state),
        "batches": batches,
        "journal_unreadable": journal_unreadable,
    }))
}
pub(in crate::server) async fn handle(
    State(state): State<Arc<AppState>>,
    body: Result<Json<Request>, JsonRejection>,
) -> Response {
    let request = match input(body) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if needs_permit(&state, &request.command)
        && let Err(reason) = permit(&state)
    {
        return (StatusCode::FORBIDDEN, Json(json!({"error":reason}))).into_response();
    }
    match tokio::task::spawn_blocking(move || answer(&state, request.command)).await {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(refusal)) => {
            (StatusCode::UNPROCESSABLE_ENTITY, Json(refusal.json())).into_response()
        }
        Err(_) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"error":"Separate subscription review rejected. Refresh the exact list. No additional subscription is authorized; reconcile uncertain intents without retry."})),
        )
            .into_response(),
    }
}
fn answer(state: &AppState, command: Action) -> Result<serde_json::Value, Refusal> {
    // These two take no lock that a running batch holds.
    if matches!(command, Action::Progress | Action::Cancel { .. }) && state.accounts.vault_locked()
    {
        return Err("Account repository unavailable".into());
    }
    match &command {
        Action::Progress => return Ok(state.accounts.subscriptions.progress()),
        Action::Cancel { batch } => return Ok(state.accounts.subscriptions.cancel(batch)?),
        _ => {}
    }
    if let Action::Confirm { receipt, .. } = &command {
        if state.accounts.job_running() {
            return Err(Refusal::JobRunning);
        }
        state.accounts.ask_outside(receipt)?;
    }
    let _operation = state.accounts.operation.lock().expect("account operation");
    if state.accounts.job_running() {
        return Err(Refusal::JobRunning);
    }
    let ledger = state.accounts.ledger().map_err(|e| e.to_string())?;
    let guard = ledger.map(|l| l.lock()).transpose()?;
    let repo = state
        .accounts
        .repository()
        .map_err(|_| "Account repository unavailable")?;
    let session = Session {
        state,
        repo: &repo,
        journal: Journal::settle(&repo),
        guard,
    };
    let as_of = match command {
        Action::Progress | Action::Cancel { .. } => unreachable!("answered above"),
        Action::Open { as_of } => as_of,
        Action::Preview { input } => {
            let mut facts = session.facts(input.as_of)?;
            let choices = facts.choices();
            facts.leave_out(|_| true);
            return session.offer(session.prepare(&input, &facts)?, choices);
        }
        Action::Confirm {
            input,
            receipt,
            confirmation_action,
            mail_confirmation_action,
        } => {
            let as_of = input.as_of;
            let mail_action = mail_confirmation_action.as_deref();
            if let Some(changed) =
                session.confirm(input, &receipt, &confirmation_action, mail_action)?
            {
                return Ok(changed);
            }
            as_of
        }
        Action::Resolve {
            account,
            entry,
            resolution,
            as_of,
        } => {
            session.note(&account, &entry, |saved| {
                unsubscribe::resolve(saved, &entry, resolution).map(Some)
            })?;
            as_of
        }
        Action::ClearKeep {
            account,
            entry,
            as_of,
        } => {
            session.change(&account, |saved, account, store| {
                let trust = trust(state, &repo, account, store, saved);
                let (provider, keys) = (account.provider, store.keys());
                unsubscribe::clear_keep(saved, provider, keys, &entry, as_of, trust)
            })?;
            as_of
        }
        Action::Dismiss {
            account,
            entry,
            as_of,
        } => {
            session.dismiss(&account, &entry)?;
            as_of
        }
        Action::CheckFiling { account, as_of } => {
            session.check_filing(&account)?;
            as_of
        }
        Action::RecordFiling {
            account,
            filing,
            as_of,
        } => {
            session.change(&account, |saved, _, _| {
                filing::record(saved, &filing, now())
            })?;
            as_of
        }
        Action::ForgetFiling {
            account,
            filing,
            as_of,
        } => {
            session.change(&account, |saved, _, _| filing::forget(saved, &filing))?;
            as_of
        }
        Action::Resume { batch, as_of } => {
            session.resume(&batch)?;
            as_of
        }
        Action::RemoveLeftovers { batch, as_of } => {
            take_back(&repo, &session.journal, &batch)?;
            as_of
        }
    };
    drop(session);
    Ok(view(state, as_of)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acquisition::{Cancellation, SecretValue};
    use crate::send::smtp::tests::DUMMY;
    use crate::unsubscribe::batch::load_batches;
    use axum::body::to_bytes;

    const AS_OF: i64 = 1_792_886_400;

    fn setup_two_account_state() -> (tempfile::TempDir, Arc<AppState>, Account, Account) {
        let root = tempfile::tempdir().unwrap();
        let repo = Arc::new(acquisition::synthetic::accounts(root.path()));
        let sample: serde_json::Value =
            serde_json::from_str(include_str!("../../../examples/sample.json")).unwrap();
        let mut documents: crate::engine::Documents =
            serde_json::from_value(sample["documents"].clone()).unwrap();
        documents.override_yaml = documents
            .override_yaml
            .replace("home.example.test: personal", "home.example.test: business")
            .replace(
                "- address: invoices@work.example.test",
                "- address: team@home.example.test",
            );
        let workspace = Workspace {
            revision: 1,
            input: WorkspaceInput {
                documents,
                pins: vec![],
                as_of: sample["as_of"].as_i64().unwrap(),
                baseline: crate::rules::proof::Baseline::Current,
            },
        };
        let mut accounts_created = Vec::new();
        for login in ["first@example.test", "second@example.test"] {
            let account = repo
                .create(
                    Provider::MailboxOrg,
                    login.into(),
                    &SecretValue::new(DUMMY.as_bytes().to_vec()),
                )
                .unwrap();
            repo.connection_observed(&account.id, true).unwrap();
            acquisition::synthetic::scan(&repo, &account.id, Cancellation::default(), |_| {})
                .unwrap();
            let account = repo.load(&account.id).unwrap();
            let store = repo.store(&account).unwrap();
            let mut saved = store.load_state().unwrap();
            saved.workspace = Some(workspace.clone());
            store.save_state(&mut saved).unwrap();
            drop(store);
            accounts_created.push(account);
        }
        let mut app = AppState::new(true);
        app.accounts.source = AccountSource::Synthetic {
            accounts: repo,
            _directory: tempfile::tempdir().unwrap(),
            mailboxes: root.path().join("mailboxes"),
        };
        app.accounts.installed_ledger =
            Some(crate::ledger::InstalledLedger::install(root.path().join("ledger")).unwrap());
        let second = accounts_created.pop().unwrap();
        let first = accounts_created.pop().unwrap();
        (root, Arc::new(app), first, second)
    }

    async fn call_route(
        state: Arc<AppState>,
        command: serde_json::Value,
    ) -> (StatusCode, serde_json::Value) {
        let req: Request = serde_json::from_value(json!({ "command": command })).unwrap();
        let resp = handle(State(state), Ok(Json(req))).await;
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    fn build_keep_input(view: &serde_json::Value) -> Input {
        let selections = view["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|acct| {
                let row = acct["report"]["rows"][0]["id"].as_str().unwrap();
                Target {
                    account: AccountId::new(acct["account"].as_str().unwrap()).unwrap(),
                    subscription: row.into(),
                    method: Method::Keep,
                    shared: false,
                    filing: None,
                }
            })
            .collect();
        Input {
            as_of: AS_OF,
            selections,
            folders: Folders {
                personal: "Muted".into(),
                business: "Quiet".into(),
            },
        }
    }

    #[tokio::test]
    async fn multi_account_confirm_persists_completed_batch_and_exposes_it_in_view() {
        let (_root, state, _, _) = setup_two_account_state();
        let (status, opened) =
            call_route(state.clone(), json!({ "action": "open", "as_of": AS_OF })).await;
        assert_eq!(status, StatusCode::OK);
        let input = build_keep_input(&opened);
        let (status, preview) = call_route(
            state.clone(),
            json!({ "action": "preview", "input": input }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, done) = call_route(
            state.clone(),
            json!({
                "action": "confirm",
                "input": input,
                "receipt": preview["receipt"],
                "confirmation_action": preview["confirmation_action"],
                "mail_confirmation_action": preview["local_mail_confirmation"],
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let repo = state.accounts.repository().unwrap();
        assert_eq!(repo.list().unwrap().len(), 2);
        let journal = load_batches(&repo.paths.data).unwrap();
        assert_eq!(journal.batches.len(), 1);
        assert_eq!(journal.batches[0].phase, BatchPhase::Completed);
        assert_eq!(journal.batches[0].actions.len(), 2);
        assert_eq!(done["batches"].as_array().unwrap().len(), 1);
        for action in done["batches"][0]["actions"].as_array().unwrap() {
            assert_eq!(action["state"], "done");
        }
    }

    #[tokio::test]
    async fn forget_prunes_forgotten_account_from_subscription_batch_journal() {
        let (root, state, first, second) = setup_two_account_state();
        let (_, opened) =
            call_route(state.clone(), json!({ "action": "open", "as_of": AS_OF })).await;
        let input = build_keep_input(&opened);
        let (_, preview) = call_route(
            state.clone(),
            json!({ "action": "preview", "input": input }),
        )
        .await;
        let (status, _) = call_route(
            state.clone(),
            json!({
                "action": "confirm",
                "input": input,
                "receipt": preview["receipt"],
                "confirmation_action": preview["confirmation_action"],
                "mail_confirmation_action": preview["local_mail_confirmation"],
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let repo = state.accounts.repository().unwrap();
        let effects = root.path().join("mailboxes");
        let fp = repo.forget_preview(&first.id, &effects).unwrap();
        repo.forget(&first.id, &effects, &fp, true).unwrap();

        let journal = load_batches(&repo.paths.data).unwrap();
        assert_eq!(journal.batches.len(), 1);
        assert_eq!(journal.batches[0].actions.len(), 1);
        assert_eq!(journal.batches[0].actions[0].account, second.id);
    }

    /// Rows of the trial list at `domain`, in the order of the accounts.
    fn trial_rows<'a>(view: &'a serde_json::Value, domain: &str) -> Vec<&'a serde_json::Value> {
        let list = format!("<news.{domain}>");
        let accounts = view["accounts"].as_array().unwrap().iter();
        accounts
            .flat_map(|a| a["report"]["rows"].as_array().unwrap())
            .filter(|row| {
                row["list_id"]
                    .as_str()
                    .is_some_and(|id| id.ends_with(&list))
            })
            .collect()
    }

    #[tokio::test]
    async fn the_trial_shows_every_kind_of_answer_and_one_interruption() {
        let (_root, state, first, second) = setup_two_account_state();
        let repo = state.accounts.repository().unwrap();
        for id in [&first.id, &second.id] {
            let cancel = Cancellation::default();
            acquisition::synthetic::scan_with_trial(&repo, id, cancel, |_| {}).unwrap();
        }
        let as_of = now();
        let open = json!({ "action": "open", "as_of": as_of });
        let (_, view) = call_route(state.clone(), open.clone()).await;
        let kitchen = trial_rows(&view, "kitchen.example")[0];
        let methods = kitchen["methods"].as_array().unwrap();
        assert!(!methods.contains(&json!("local_mail")), "{kitchen}");
        // The user has sent a test message from the receiving address.
        for account in [&first, &second] {
            let store = repo.store(account).unwrap();
            let mut saved = store.load_state().unwrap();
            let address = kitchen["recipient"].as_str().unwrap();
            unsubscribe::setup::tests::prove(&mut saved, account.provider, &[address]);
            store.save_state(&mut saved).unwrap();
        }
        let (status, view) = call_route(state.clone(), open).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(view["requests_refused"], serde_json::Value::Null);

        // One list with two senders and two names in two accounts is one list.
        let garden = trial_rows(&view, "garden.example");
        assert_eq!(garden.len(), 4);
        for row in garden {
            assert_eq!(
                row["list_key"],
                trial_rows(&view, "garden.example")[0]["list_key"]
            );
            assert_eq!(row["suggestion"]["state"], "suggested", "{row}");
            assert_eq!(row["suggestion"]["count"], 6);
        }
        let kitchen = trial_rows(&view, "kitchen.example")[0];
        assert_eq!(kitchen["suggestion"]["state"], "not_suggested");

        let selections: Vec<_> = [
            ("garden.example", "one_click"),
            ("books.example", "one_click"),
            ("travel.example", "one_click"),
            ("kitchen.example", "local_mail"),
            ("music.example", "one_click"),
        ]
        .map(|(domain, method)| {
            let row = trial_rows(&view, domain)[0];
            json!({"account": row["account"], "subscription": row["id"], "method": method})
        })
        .into();
        let input = json!({"as_of": as_of, "selections": selections, "folders": {"personal": "Muted", "business": "Quiet"}});
        let (status, preview) = call_route(
            state.clone(),
            json!({ "action": "preview", "input": input }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        let confirm = json!({
            "action": "confirm",
            "input": input,
            "receipt": preview["receipt"],
            "confirmation_action": preview["confirmation_action"],
            "mail_confirmation_action": preview["local_mail_confirmation"],
        });
        let (status, done) = call_route(state.clone(), confirm).await;
        assert_eq!(status, StatusCode::OK, "{done}");
        let states = |view: &serde_json::Value| {
            let actions = view["batches"][0]["actions"].as_array().unwrap().clone();
            let mut states: Vec<_> = (actions.iter())
                .map(|a| a["state"].as_str().unwrap().to_owned())
                .collect();
            states.sort();
            states
        };
        assert!(
            states(&done).contains(&"waiting".into()),
            "{:?}",
            states(&done)
        );
        let actions = done["batches"][0]["actions"].as_array().unwrap();
        assert!(actions.iter().any(|a| a["can_continue"] == true));
        let resume = json!({"action": "resume", "batch": done["batches"][0]["id"], "as_of": as_of});
        let (status, done) = call_route(state.clone(), resume).await;
        assert_eq!(status, StatusCode::OK, "{done}");
        assert_eq!(states(&done), ["done"; 5]);
        let history = |domain: &str| {
            let key = &trial_rows(&view, domain)[0]["list_key"];
            let accounts = done["accounts"].as_array().unwrap().iter();
            accounts
                .flat_map(|a| a["history"].as_array().unwrap())
                .find(|r| r["list_key"] == *key)
                .unwrap()["claim"]
                .clone()
        };
        assert_eq!(history("garden.example"), "accepted_for_processing");
        assert_eq!(history("books.example"), "refused");
        assert_eq!(history("travel.example"), "outcome_unknown");
        assert_eq!(history("kitchen.example"), "mail_accepted");
        assert_eq!(history("music.example"), "accepted_for_processing");
    }
}
