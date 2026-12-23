use super::{subscription_run::*, *};
use crate::{
    census::{AccountState, EncryptedStore},
    confirmation::dialog::Summary,
    policy::WritePermit,
    unsubscribe::{
        self, Choice, Draft, Folders, Method, Preview, Reason, Record, ReviewInput, Selection,
        Trust, Unsettled,
        batch::{
            BatchAction, BatchPhase, Progress, SubscriptionBatch, journal_exists, save_batches,
        },
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Instant,
};
use subtle::ConstantTimeEq;
/// The user first tries the new screens with made-up mail. Until then this route
/// sends no real request, whatever the user confirms. To allow real requests,
/// delete this constant, its one use and `Reason::TrialPending`.
const TRIAL_PENDING: bool = true;
const CONFIRM: &str = "Confirm exactly this list of separate subscription actions";
#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Target {
    account: AccountId,
    subscription: String,
    method: Method,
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
    /// The facts of each action, by account and subscription.
    facts: BTreeMap<(String, String), String>,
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
fn key(target: &Target) -> (String, String) {
    (target.account.as_str().into(), target.subscription.clone())
}

struct AccountReview {
    account: Account,
    store: EncryptedStore,
    saved: AccountState,
    input: ReviewInput,
    preview: Preview,
}
impl AccountReview {
    fn targets(&self) -> impl Iterator<Item = (Target, &unsubscribe::ActionPlan)> {
        self.preview.actions.iter().map(|a| {
            let target = Target {
                account: self.account.id.clone(),
                subscription: a.subscription.clone(),
                method: a.method.clone(),
            };
            (target, a)
        })
    }
}

/// Whether requests go to the made-up mailbox, which contacts nothing.
pub(super) fn made_up(state: &AppState) -> bool {
    state.accounts.synthetic() && !state.accounts.writes.fake()
}
fn trust(state: &AppState, provider: Provider) -> Trust<'_> {
    Trust {
        recipients: state.accounts.synthetic() || state.accounts.vault_live(),
        authserv: if made_up(state) {
            Some(acquisition::synthetic::AUTHSERV)
        } else {
            state.accounts.writes.authserv(provider)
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
/// The permission to send a real request, or why none goes out now. Fake servers
/// in tests stand in for real ones.
pub(super) fn request_permit(state: &AppState) -> Result<WritePermit, Reason> {
    if TRIAL_PENDING && !state.accounts.writes.fake() {
        return Err(Reason::TrialPending);
    }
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
        Action::Open { .. } | Action::ClearKeep { .. } | Action::Dismiss { .. } => false,
        Action::Resume { .. } => true,
        _ => !state.accounts.vault_live(),
    }
}
/// One account's requests with an unknown outcome.
fn unsettled(
    state: &AppState,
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
        trust(state, account.provider),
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
}
impl Facts {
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
        };
        for account in repo.list().map_err(|_| "Accounts unavailable")? {
            let store = repo
                .store(&account)
                .map_err(|_| "Account storage unavailable")?;
            if !store.recovery_pending() && !scanned(&store)? {
                continue;
            }
            let read = journal.load(&account.id, &store).and_then(|saved| {
                Ok((
                    unsettled(state, &account, &store, &saved, as_of)?,
                    saved.unsubscribe.records(),
                ))
            });
            match read {
                Ok((unsettled, history)) => {
                    facts.unsettled.extend(unsettled);
                    facts.kept.extend(unsubscribe::kept(&history));
                    facts.requested.extend(unsubscribe::requested(&history));
                }
                Err(_) if store.recovery_pending() => facts.unreadable = true,
                Err(error) => return Err(error),
            }
        }
        Ok(facts)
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
/// What the macOS dialog says about `prepared`, if any action contacts someone.
fn summary(prepared: &Prepared) -> Option<Summary> {
    let actions = prepared.reviews.iter().flat_map(|r| {
        let login = r.account.login.as_str();
        r.preview.actions.iter().map(move |a| (login, a))
    });
    unsubscribe::approval::summary(&actions.collect::<Vec<_>>())
}
/// Binds the whole list to the first account's key. A list with a request also
/// belongs to the armed session, so switching live writes needs a fresh review.
fn receipt<'a>(
    state: &AppState,
    input: &Input,
    store: &EncryptedStore,
    previews: impl Iterator<Item = (&'a AccountId, &'a Preview)>,
) -> Result<String, String> {
    let previews: Vec<_> = previews.collect();
    let requests =
        (previews.iter().flat_map(|(_, p)| &p.actions)).any(|a| unsubscribe::is_request(&a.method));
    let session = (requests && !made_up(state))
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
            previews.push(unsubscribe::preview(
                &saved,
                r.account.provider,
                r.store.keys(),
                &r.input,
                trust(self.state, r.account.provider),
                &facts.unsettled,
            )?);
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
        let mut selected: BTreeMap<&str, Vec<&Target>> = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for target in &input.selections {
            if !seen.insert(key(target)) {
                return Err("Duplicate exact subscription".into());
            }
            selected
                .entry(target.account.as_str())
                .or_default()
                .push(target);
        }
        let mut out: BTreeMap<(String, String), Reason> = BTreeMap::new();
        let mut planned = Vec::new();
        for targets in selected.into_values() {
            let account = repo
                .load(&targets[0].account)
                .map_err(|_| "Account unavailable")?;
            let store = repo
                .store(&account)
                .map_err(|_| "Account storage unavailable")?;
            if store.recovery_pending() {
                out.extend(targets.iter().map(|t| (key(t), Reason::AccountRecovering)));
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
                trust(state, account.provider),
                &facts.unsettled,
            )?;
            let id = || account.id.as_str().to_owned();
            out.extend(
                draft
                    .set_aside
                    .drain(..)
                    .map(|(selection, reason)| ((id(), selection.subscription), reason)),
            );
            draft.actions.retain(|action| {
                let reason = if unsubscribe::meets(action, &facts.kept) {
                    Reason::Kept
                } else if unsubscribe::meets(action, &facts.requested) {
                    Reason::SameList
                } else {
                    return true;
                };
                out.insert((id(), action.subscription.clone()), reason);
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
            .filter_map(|t| {
                let p = planned.iter().find(|p| p.account.id == t.account)?;
                let mut actions = p.draft.actions.iter();
                Some((t, actions.find(|a| a.subscription == t.subscription)?))
            })
            .collect();
        let plans: Vec<_> = actions.iter().map(|(_, action)| *action).collect();
        for (i, reason) in unsubscribe::conflicts(&plans) {
            out.insert(key(actions[i].0), reason);
        }
        for p in &mut planned {
            let id = p.account.id.as_str();
            p.draft
                .actions
                .retain(|a| !out.contains_key(&(id.to_owned(), a.subscription.clone())));
        }
        let set_aside = input
            .selections
            .iter()
            .filter_map(|target| {
                Some(SetAside {
                    reason: *out.get(&key(target))?,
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
                selections: draft
                    .actions
                    .iter()
                    .map(|a| Selection {
                        subscription: a.subscription.clone(),
                        method: a.method.clone(),
                    })
                    .collect(),
                folders: input.folders.clone(),
            };
            let trust = trust(self.state, account.provider);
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
            facts: BTreeMap::new(),
            known,
            at: Instant::now(),
        };
        for (target, action) in prepared.reviews.iter().flat_map(AccountReview::targets) {
            shown
                .facts
                .insert(key(&target), unsubscribe::shown_facts(action)?);
        }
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
        run(state, repo, &mut runs, batch, false)?;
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
        run(state, repo, &mut runs, batch.clone(), true)
    }

    /// Plans the `chosen` actions of `batch` again, as the accounts are
    /// now. Whatever is no longer as the user approved it is set aside.
    fn replan(
        &self,
        batch: &SubscriptionBatch,
        mut facts: Facts,
        chosen: &BTreeSet<&str>,
    ) -> Result<Vec<AccountRun>, String> {
        let mut entries: BTreeMap<(String, String), String> = BTreeMap::new();
        let mut input = Input {
            as_of: batch.as_of.ok_or("This batch cannot continue")?,
            selections: Vec::new(),
            // Only local choices name a folder, and those never wait.
            folders: Folders {
                personal: "Muted".into(),
                business: "Muted".into(),
            },
        };
        let accounts: BTreeSet<&str> = batch.actions.iter().map(|a| a.account.as_str()).collect();
        for account in accounts {
            let account = AccountId::new(account).map_err(|_| "Invalid account")?;
            let opened = self.repo.load(&account).map_err(|e| e.to_string());
            let Ok(store) = opened.and_then(|account| open_reconciled(self.repo, &account)) else {
                // Its actions keep waiting, and the other accounts go on.
                continue;
            };
            let saved = self.journal.load(&account, &store)?;
            for record in saved.unsubscribe.records() {
                if !chosen.contains(record.entry.id.as_str()) {
                    continue;
                }
                let target = Target {
                    account: account.clone(),
                    subscription: record.entry.subscription,
                    method: record.entry.method,
                };
                entries.insert(key(&target), record.entry.id);
                input.selections.push(target);
            }
        }
        if input.selections.is_empty() {
            return Ok(Vec::new());
        }
        // By ID, because two batches can overlap in time.
        facts.leave_out(|id| batch.known.iter().any(|k| k == id));
        let (planned, set_aside) = self.plan(&input, &facts)?;
        let runs = planned.into_iter().map(|p| {
            let mut run = AccountRun {
                actions: Vec::new(),
                set_aside: set_aside
                    .iter()
                    .filter(|s| s.target.account == p.account.id)
                    .map(|s| (entries[&key(&s.target)].clone(), s.reason))
                    .collect(),
                account: p.account,
                store: p.store,
                saved: p.saved,
            };
            for action in p.draft.actions {
                let entry = entries[&(action.account.clone(), action.subscription.clone())].clone();
                if unsubscribe::matches_approval(&run.saved, &entry, &action) {
                    run.actions.push((entry, action));
                } else {
                    run.set_aside.push((entry, Reason::Changed));
                }
            }
            run
        });
        Ok(runs.collect())
    }

    /// What may still happen to each action in `records`. The page counts by this
    /// and `resume` picks by it, so both mean the same requests.
    fn standing(
        &self,
        records: &BTreeMap<String, Record>,
    ) -> Result<BTreeMap<String, Standing>, String> {
        let mut standing: BTreeMap<_, _> = (records.values())
            .filter(|record| !record.earlier)
            .map(|record| {
                let about = Standing {
                    subscription: record.entry.subscription.clone(),
                    ..Standing::default()
                };
                (record.entry.id.clone(), about)
            })
            .collect();
        if let Some(journal) = &self.journal.batches {
            open_requests(journal, records, &mut standing);
            self.compare(&journal.batches, &mut standing)?;
        }
        for (id, standing) in &mut standing {
            // Only an approval in time that nothing followed has not started.
            standing.can_continue = standing.open
                && standing.changed.is_none()
                && records[id].claim == unsubscribe::Claim::NotStarted;
        }
        Ok(standing)
    }

    /// The records of every account that Mailroom can read now, by ID.
    fn records(&self) -> Result<BTreeMap<String, Record>, String> {
        let mut records = BTreeMap::new();
        for account in self.repo.list().map_err(|_| "Accounts unavailable")? {
            let Ok(store) = open_reconciled(self.repo, &account) else {
                continue;
            };
            if scanned(&store)? {
                records.extend(by_id(&self.journal.load(&account.id, &store)?));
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
        // The newest goes last. If an older one cannot be saved, it still asks.
        for (account, id) in left.iter().rev() {
            self.change(account, |saved, _, _| {
                if waiting.contains(id) {
                    unsubscribe::record_not_sent(saved, id, Reason::Cancelled, now())?;
                }
                unsubscribe::dismiss(saved, id)
            })?;
        }
        Ok(())
    }

    /// Notes what changed since the user approved each open request.
    fn compare(
        &self,
        batches: &[SubscriptionBatch],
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
            for (id, reason) in runs.into_iter().flat_map(|r| r.set_aside) {
                standing.entry(id).or_default().changed = Some(reason);
            }
        }
        Ok(())
    }
}

fn by_id(saved: &AccountState) -> impl Iterator<Item = (String, Record)> {
    let records = saved.unsubscribe.records().into_iter();
    records.map(|record| (record.entry.id.clone(), record))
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
/// The unsent requests for the same list in batches older than the one of `entry`.
fn replaced_by(
    journal: &unsubscribe::batch::BatchJournal,
    records: &BTreeMap<String, Record>,
    entry: &str,
) -> Vec<(AccountId, String)> {
    use unsubscribe::Claim::{NotSent, NotStarted};
    let last = journal.last_batches();
    let (Some(newest), Some(record)) = (last.get(entry), records.get(entry)) else {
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
                && records.get(&action.entry).is_some_and(|r| {
                    unsent(r)
                        && unsubscribe::is_request(&r.entry.method)
                        && r.list_key() == record.list_key()
                })
        })
        .map(|(_, action)| (action.account.clone(), action.entry.clone()))
        .collect()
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
    let mut now = BTreeMap::new();
    for (target, action) in prepared.reviews.iter().flat_map(AccountReview::targets) {
        now.insert(key(&target), unsubscribe::shown_facts(action)?);
    }
    Ok(shown
        .input
        .selections
        .iter()
        .filter_map(|target| {
            let before = shown.facts.get(&key(target))?;
            let reason = match now.get(&key(target)) {
                Some(facts) if facts == before => return None,
                Some(_) => Reason::Changed,
                None => prepared
                    .set_aside
                    .iter()
                    .find(|s| s.target == *target)
                    .map_or(Reason::Changed, |s| s.reason),
            };
            Some(SetAside {
                target: target.clone(),
                reason,
            })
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
    for (report, records) in accounts {
        rows.extend(&mut report.rows);
        history.extend(records);
    }
    history.sort_by_key(|record| record.entry.time);
    unsubscribe::judge_follow_up(&mut rows, &history, as_of);
}

/// The accepted requests whose list has sent mail after the 14 days in which
/// that is expected. Accounts that Mailroom cannot read now say nothing.
pub(super) fn late_requests(state: &AppState, repo: &Accounts) -> BTreeSet<String> {
    let now = now();
    let mut accounts = Vec::new();
    for account in repo.list().unwrap_or_default() {
        let read = open_reconciled(repo, &account).and_then(|store| {
            let mut saved = store.load_state().map_err(|_| "Census unavailable")?;
            with_journal(repo, &account.id, &mut saved);
            let (provider, trust) = (account.provider, trust(state, account.provider));
            let report = unsubscribe::report(&saved, provider, store.keys(), now, trust)?;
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
    let mut records = BTreeMap::new();
    let mut leftovers = BTreeSet::new();
    let mut unproven = false;
    for account in repo.list().map_err(|_| "Accounts unavailable")? {
        let store = repo
            .store(&account)
            .map_err(|_| "Account storage unavailable")?;
        if store.recovery_pending() {
            // Skipped only when its state cannot be read, and then the page names it.
            unsettled_requests.extend(
                journal
                    .load(&account.id, &store)
                    .and_then(|saved| unsettled(state, &account, &store, &saved, as_of))
                    .unwrap_or_default(),
            );
            recovering_accounts.push(account.id.clone());
            continue;
        }
        if !scanned(&store)? {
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
        for action in &saved.unsubscribe.actions {
            approved_at.extend(action.events.first().map(|e| (action.id.clone(), e.at)));
            if unsubscribe::local_change(&saved, &action.id) {
                leftovers.insert(action.id.clone());
            }
        }
        unproven |= unsubscribe::has_unproven_request(&saved);
        records.extend(by_id(&saved));
        if saved.census.folders.is_empty() {
            continue;
        }
        let mut report = unsubscribe::report(
            &saved,
            account.provider,
            store.keys(),
            as_of,
            trust(state, account.provider),
        )?;
        if unsubscribe::match_earlier_records(&mut saved, &report.rows) {
            store
                .save_state(&mut saved)
                .map_err(|_| "Persist matched subscription records")?;
            report.revision = saved.revision;
        }
        unsettled_requests.append(&mut report.unsettled);
        accounts.push((account.id, report, saved.unsubscribe));
    }
    follow_up_together(accounts.iter_mut().map(|(_, r, s)| (r, s.records())), as_of);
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
        .map(|(account, mut report, saved)| {
            report.block(&unsettled_requests);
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
            session.change(&account, |saved, _, _| {
                unsubscribe::resolve(saved, &entry, resolution)
            })?;
            as_of
        }
        Action::ClearKeep {
            account,
            entry,
            as_of,
        } => {
            session.change(&account, |saved, account, store| {
                let trust = trust(state, account.provider);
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
