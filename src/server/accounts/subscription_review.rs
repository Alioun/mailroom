use super::*;
use crate::{
    census::{AccountState, EncryptedStore},
    unsubscribe::{
        self, Delivery, Folders, Live, Method, Preview, ReviewInput, Selection, Synthetic, Trust,
        Unsettled,
        batch::{
            AccountBatchRecord, AccountBatchStatus, BatchPhase, SubscriptionBatch, load_batches,
            persist_and_execute,
        },
    },
};
use std::collections::{BTreeMap, BTreeSet};
use subtle::ConstantTimeEq;
const CONFIRM: &str = "Confirm exactly this list of separate subscription actions";
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Target {
    account: AccountId,
    subscription: String,
    method: Method,
}
#[derive(Deserialize, Serialize)]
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
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::server) struct Request {
    command: Action,
}
struct AccountReview {
    account: Account,
    store: EncryptedStore,
    saved: AccountState,
    input: ReviewInput,
    preview: Preview,
}

/// Whether requests go to the made-up mailbox, which contacts nothing.
fn made_up(state: &AppState) -> bool {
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
/// Whether `command` may run only with a permit for live requests.
fn needs_permit(state: &AppState, command: &Action) -> bool {
    match command {
        _ if made_up(state) => false,
        Action::Open { .. } => false,
        Action::Confirm { input, .. }
            if input
                .selections
                .iter()
                .any(|s| unsubscribe::is_request(&s.method)) =>
        {
            true
        }
        _ => !state.accounts.vault_live(),
    }
}
/// One account's requests with an unknown outcome.
fn unsettled(
    state: &AppState,
    account: &Account,
    store: &EncryptedStore,
    as_of: i64,
) -> Result<Vec<Unsettled>, String> {
    let saved = store.load_state().map_err(|_| "Census unavailable")?;
    unsubscribe::unsettled(
        &saved,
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
/// Every account's requests with an unknown outcome, because the same list may
/// reach the same address through two of them.
#[derive(Default)]
struct EarlierRequests {
    unsettled: Vec<Unsettled>,
    /// Whether an account in recovery could not be read, so it may hide some.
    unreadable: bool,
}
fn earlier_requests(
    state: &AppState,
    repo: &Accounts,
    as_of: i64,
) -> Result<EarlierRequests, String> {
    let mut earlier = EarlierRequests::default();
    for account in repo.list().map_err(|_| "Accounts unavailable")? {
        let store = repo
            .store(&account)
            .map_err(|_| "Account storage unavailable")?;
        if !store.recovery_pending() && !scanned(&store)? {
            continue;
        }
        match unsettled(state, &account, &store, as_of) {
            Ok(requests) => earlier.unsettled.extend(requests),
            Err(_) if store.recovery_pending() => earlier.unreadable = true,
            Err(error) => return Err(error),
        }
    }
    Ok(earlier)
}

fn restore_review_snapshot(r: &mut AccountReview, snapshot: &AccountState) -> Result<(), String> {
    let mut original = snapshot.clone();
    original.revision = r.saved.revision;
    r.store
        .save_state(&mut original)
        .map_err(|_| "Restore prior account state".to_owned())?;
    r.saved = original;
    Ok(())
}
fn confirmation_plan(reviews: &[AccountReview], receipt: &str) -> crate::confirmation::Plan {
    crate::confirmation::Plan {
        exact_receipt: receipt.into(),
        actions: reviews
            .iter()
            .flat_map(|r| unsubscribe::confirmation_plan(&r.preview).actions)
            .collect(),
    }
}
fn preview(
    state: &AppState,
    account: &Account,
    store: &EncryptedStore,
    saved: &AccountState,
    input: &ReviewInput,
    unsettled: &[Unsettled],
) -> Result<Preview, String> {
    unsubscribe::preview(
        saved,
        account.provider,
        store.keys(),
        input,
        trust(state, account.provider),
        unsettled,
    )
}
/// Binds the whole list to the first account's key.
fn receipt<'a>(
    input: &Input,
    store: &EncryptedStore,
    previews: impl Iterator<Item = (&'a AccountId, &'a Preview)>,
) -> Result<String, String> {
    let payload = zeroize::Zeroizing::new(
        serde_json::to_vec(&(
            "separate-subscriptions-v1",
            input,
            previews.collect::<Vec<_>>(),
        ))
        .map_err(|_| "Review encoding")?,
    );
    Ok(store
        .keys()
        .binding_for(b"mailroom/unsubscribe-list-confirm/v1", &payload))
}
/// Builds the plan again from what is saved now. `unsettled` still holds,
/// because the operation lock keeps every account unchanged since `prepare`.
fn revalidate(
    state: &AppState,
    reviews: &[AccountReview],
    input: &Input,
    unsettled: &[Unsettled],
    guard: Option<&crate::ledger::file::LockedLedger<'_>>,
) -> Result<crate::confirmation::Plan, String> {
    let mut previews = Vec::new();
    for r in reviews {
        let saved = r
            .store
            .load_state()
            .map_err(|_| "Revalidate subscription state")?;
        ledger_fresh(&saved, guard)?;
        previews.push(preview(
            state, &r.account, &r.store, &saved, &r.input, unsettled,
        )?);
    }
    let ids = reviews.iter().map(|r| &r.account.id);
    Ok(crate::confirmation::Plan {
        exact_receipt: receipt(input, &reviews[0].store, ids.zip(&previews))?,
        actions: previews
            .iter()
            .flat_map(|p| unsubscribe::confirmation_plan(p).actions)
            .collect(),
    })
}
fn prepare(
    state: &AppState,
    input: &Input,
    earlier: &EarlierRequests,
    guard: Option<&crate::ledger::file::LockedLedger<'_>>,
) -> Result<(Vec<AccountReview>, String), String> {
    if input.selections.is_empty() || input.selections.len() > 64 {
        return Err("Choose 1..64 separate subscriptions".into());
    }
    if earlier.unreadable
        && input
            .selections
            .iter()
            .any(|s| unsubscribe::is_request(&s.method))
    {
        return Err("An account in recovery may hold an earlier request to this list. Finish its recovery first".into());
    }
    let mut selected: BTreeMap<String, Vec<Selection>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for t in &input.selections {
        if !seen.insert((t.account.as_str(), &t.subscription)) {
            return Err("Duplicate exact subscription".into());
        }
        selected
            .entry(t.account.as_str().into())
            .or_default()
            .push(Selection {
                subscription: t.subscription.clone(),
                method: t.method.clone(),
            });
    }
    let repo = state
        .accounts
        .repository()
        .map_err(|_| "Account repository unavailable")?;
    let mut reviews = Vec::new();
    for (id, selections) in selected {
        let account = repo
            .load(&AccountId::new(&id).map_err(|_| "Invalid account")?)
            .map_err(|_| "Account unavailable")?;
        let store = open_reconciled(&repo, &account)?;
        let mut saved = store.load_state().map_err(|_| "Census unavailable")?;
        sync_ledger(
            &mut saved,
            &store,
            &repo
                .workspace_context(&account, &store)
                .map_err(|e| e.to_string())?,
            guard,
        )?;
        let single = ReviewInput {
            as_of: input.as_of,
            selections,
            folders: input.folders.clone(),
        };
        let preview = preview(state, &account, &store, &saved, &single, &earlier.unsettled)?;
        reviews.push(AccountReview {
            account,
            store,
            saved,
            input: single,
            preview,
        });
    }
    unsubscribe::ensure_distinct_requests(reviews.iter().flat_map(|r| &r.preview.actions))?;
    let receipt = receipt(
        input,
        &reviews[0].store,
        reviews.iter().map(|r| (&r.account.id, &r.preview)),
    )?;
    Ok((reviews, receipt))
}
/// Opens the store of an account that has no recovery left to reconcile.
fn open_reconciled(repo: &Accounts, account: &Account) -> Result<EncryptedStore, String> {
    let store = repo
        .store(account)
        .map_err(|_| "Account storage unavailable")?;
    if store.recovery_pending() {
        return Err("Fresh provider evidence and reconciliation required after recovery".into());
    }
    Ok(store)
}
/// Sends every approved request that `delivery` can carry, saving each answer
/// before the next request starts.
fn execute(
    r: &mut AccountReview,
    ids: &[String],
    delivery: Option<&dyn Delivery>,
) -> Result<(), String> {
    for (id, action) in ids.iter().zip(&r.preview.actions) {
        if !unsubscribe::is_request(&action.method) {
            continue;
        }
        let delivery = delivery.ok_or("No permitted way to send this request")?;
        unsubscribe::carry_out(&mut r.saved, id, action, r.input.as_of, delivery)?;
        r.store
            .save_state(&mut r.saved)
            .map_err(|_| "Persist unsubscribe effect")?;
    }
    Ok(())
}
fn view(state: &AppState, as_of: i64) -> Result<serde_json::Value, String> {
    let repo = state
        .accounts
        .repository()
        .map_err(|_| "Account repository unavailable")?;
    let mut accounts = Vec::new();
    let mut unsettled_requests = Vec::new();
    let mut recovering_accounts = Vec::new();
    for account in repo.list().map_err(|_| "Accounts unavailable")? {
        let store = repo
            .store(&account)
            .map_err(|_| "Account storage unavailable")?;
        if store.recovery_pending() {
            // Skipped only when its state cannot be read, and then the page names it.
            unsettled_requests
                .extend(unsettled(state, &account, &store, as_of).unwrap_or_default());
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
    let accounts: Vec<_> = accounts
        .into_iter()
        .map(|(account, mut report, saved)| {
            report.block(&unsettled_requests);
            json!({
                "account": account,
                "report": report,
                "history": saved.records(),
                "mutes": saved.mutes,
            })
        })
        .collect();
    let review_available = made_up(state)
        || state.accounts.vault_live()
        || state
            .accounts
            .writes
            .permit_with_mode(Operation::Unsubscribe, state.accounts.live_writes())
            .is_ok();
    let batches = load_batches(&repo.paths.data).unwrap_or_default().batches;
    Ok(json!({
        "accounts": accounts,
        "recovering_accounts": recovering_accounts,
        "synthetic": made_up(state),
        "review_available": review_available,
        "batches": batches,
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
    let permit = if needs_permit(&state, &request.command) {
        match state
            .accounts
            .writes
            .permit_with_mode(Operation::Unsubscribe, state.accounts.live_writes())
        {
            Ok(permit) => Some(permit),
            Err(reason) => {
                return (StatusCode::FORBIDDEN, Json(json!({"error":reason}))).into_response();
            }
        }
    } else {
        None
    };
    match tokio::task::spawn_blocking(move || {
        let _operation=state.accounts.operation.lock().expect("account operation");
        if state.accounts.job_running() {
            return Err("Wait for census completion".to_owned());
        }
        let ledger_guard = state.accounts.ledger().map_err(|e| e.to_string())?.map(|l| l.lock()).transpose()?;
        let repo = state.accounts.repository().map_err(|_| "Account repository unavailable")?;
        let as_of = match request.command {
            Action::Open { as_of } => as_of,
            Action::Preview { input } => {
                let earlier = earlier_requests(&state, &repo, input.as_of)?;
                let (reviews, receipt) = prepare(&state, &input, &earlier, ledger_guard.as_ref())?;
                let mail = reviews.iter().find_map(|r| r.preview.local_mail_confirmation);
                let (handle, request) = state.accounts.confirmations.lock().expect("confirmations").offer(confirmation_plan(&reviews, &receipt))?;
                return Ok(json!({"previews":reviews.iter().map(|r|&r.preview).collect::<Vec<_>>(),"receipt":handle,"confirmation_action":CONFIRM,"local_mail_confirmation":mail,"confirmation":request}));
            }
            Action::Confirm { input, receipt, confirmation_action, mail_confirmation_action } => {
                let earlier = earlier_requests(&state, &repo, input.as_of)?;
                let (mut reviews, current) = prepare(&state, &input, &earlier, ledger_guard.as_ref())?;
                if confirmation_action != CONFIRM || reviews.iter().any(|r| r.preview.local_mail_confirmation.is_some_and(|a| mail_confirmation_action.as_deref() != Some(a))) {
                    return Err("Exact multi-account subscription list changed".into());
                }
                let current_plan = confirmation_plan(&reviews, &current);
                let consent = state.accounts.confirmations.lock().expect("confirmations").confirm(&receipt, &current_plan, || {
                    revalidate(&state, &reviews, &input, &earlier.unsettled, ledger_guard.as_ref())
                })?;
                if consent.receipt().as_bytes().ct_eq(current.as_bytes()).unwrap_u8() != 1 {
                    return Err("Exact subscription receipt changed".into());
                }
                let accounts: Vec<Account> = reviews.iter().map(|r| r.account.clone()).collect();
                let deliveries = reviews.iter().zip(&accounts).map(|(r, account)| -> Result<Option<Box<dyn Delivery + '_>>, String> {
                    Ok(match &permit {
                        Some(permit) => Some(Box::new(Live::new(&state.accounts.writes, permit, account.provider, repo.smtp_login(account), &r.preview.actions)?)),
                        None if made_up(&state) => Some(Box::new(Synthetic)),
                        None => None,
                    })
                }).collect::<Result<Vec<_>, _>>()?;
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_| "Invalid clock")?.as_secs() as i64;
                let snapshots: Vec<AccountState> = reviews.iter().map(|r| r.saved.clone()).collect();
                let mut intents = Vec::new();
                for r in &mut reviews {
                    intents.push(unsubscribe::confirm(&mut r.saved, &r.preview, &r.preview.receipt, r.preview.confirmation_action, mail_confirmation_action.as_deref(), now)?);
                }
                let mut batch = SubscriptionBatch {
                    id: format!("{:032x}", rand::random::<u128>()),
                    created_at: now,
                    receipt: current.clone(),
                    phase: BatchPhase::Staged,
                    accounts: accounts
                        .iter()
                        .zip(&intents)
                        .map(|(account, ids)| AccountBatchRecord {
                            account: account.id.clone(),
                            intent_ids: ids.clone(),
                            status: AccountBatchStatus::Staged,
                        })
                        .collect(),
                };
                persist_and_execute(
                    &repo.paths.data,
                    &mut reviews,
                    &mut batch,
                    |_, r| {
                        r.store
                            .save_state(&mut r.saved)
                            .map_err(|_| "Persist exact subscription intents".into())
                    },
                    |idx, r| restore_review_snapshot(r, &snapshots[idx]),
                    |idx, r| execute(r, &intents[idx], deliveries[idx].as_deref()),
                )?;
                input.as_of
            }
            Action::Resolve { account, entry, resolution, as_of } => {
                let account = repo.load(&account).map_err(|_| "Account unavailable")?;
                let store = open_reconciled(&repo, &account)?;
                let mut saved = store.load_state().map_err(|_| "Account state unavailable")?;
                unsubscribe::resolve(&mut saved, &entry, resolution)?;
                store.save_state(&mut saved).map_err(|_| "Persist resolution")?;
                as_of
            }
        };
        drop(ledger_guard);
        view(&state,as_of)
    }).await {
        Ok(Ok(value))=>Json(value).into_response(),
        Ok(Err(reason))=>(StatusCode::UNPROCESSABLE_ENTITY,Json(json!({"error":reason}))).into_response(),
        Err(_)=>(StatusCode::UNPROCESSABLE_ENTITY,Json(json!({"error":"Separate subscription review rejected. Refresh the exact list. No additional subscription is authorized; reconcile uncertain intents without retry."}))).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acquisition::{Cancellation, SecretValue};
    use crate::send::smtp::tests::DUMMY;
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
        assert_eq!(journal.batches[0].accounts.len(), 2);
        assert!(
            journal.batches[0]
                .accounts
                .iter()
                .all(|a| a.status == AccountBatchStatus::Completed)
        );
        assert_eq!(done["batches"].as_array().unwrap().len(), 1);
        assert_eq!(done["batches"][0]["phase"], "completed");
    }

    #[test]
    fn pre_execution_save_failure_rolls_back_earlier_accounts_and_records_rolled_back_batch() {
        let (_root, state, first, second) = setup_two_account_state();
        let opened = view(&state, AS_OF).unwrap();
        let input = build_keep_input(&opened);
        let (mut reviews, receipt) = prepare(&state, &input, &Default::default(), None).unwrap();
        assert_eq!(reviews.len(), 2);
        let snapshots: Vec<AccountState> = reviews.iter().map(|r| r.saved.clone()).collect();
        let mut intents = Vec::new();
        for r in &mut reviews {
            intents.push(
                unsubscribe::confirm(
                    &mut r.saved,
                    &r.preview,
                    &r.preview.receipt,
                    r.preview.confirmation_action,
                    None,
                    AS_OF,
                )
                .unwrap(),
            );
        }
        let mut batch = SubscriptionBatch {
            id: "batch-rollback-test".into(),
            created_at: AS_OF,
            receipt,
            phase: BatchPhase::Staged,
            accounts: reviews
                .iter()
                .zip(&intents)
                .map(|(r, ids)| AccountBatchRecord {
                    account: r.account.id.clone(),
                    intent_ids: ids.clone(),
                    status: AccountBatchStatus::Staged,
                })
                .collect(),
        };
        let repo = state.accounts.repository().unwrap();
        let err = persist_and_execute(
            &repo.paths.data,
            &mut reviews,
            &mut batch,
            |idx, r| {
                if idx == 1 {
                    Err("disk full".into())
                } else {
                    r.store.save_state(&mut r.saved).map_err(|_| "save".into())
                }
            },
            |idx, r| restore_review_snapshot(r, &snapshots[idx]),
            |_, _| Ok(()),
        )
        .unwrap_err();
        assert_eq!(err, "Persist exact subscription intents");
        drop(reviews);

        assert_eq!(repo.list().unwrap().len(), 2);
        for acct in [&first, &second] {
            let saved = repo.store(acct).unwrap().load_state().unwrap();
            assert!(
                saved.unsubscribe.records().is_empty(),
                "account {} intents were not rolled back",
                acct.id.as_str()
            );
        }
        let journal = load_batches(&repo.paths.data).unwrap();
        assert_eq!(journal.batches.len(), 1);
        assert_eq!(journal.batches[0].phase, BatchPhase::RolledBack);
        assert_eq!(
            journal.batches[0].accounts[0].status,
            AccountBatchStatus::Staged
        );
        assert_eq!(
            journal.batches[0].accounts[1].status,
            AccountBatchStatus::Failed {
                error: "disk full".into()
            }
        );
    }

    #[test]
    fn mid_execution_failure_preserves_prior_completion_and_records_partially_failed_batch() {
        let (_root, state, first, second) = setup_two_account_state();
        let opened = view(&state, AS_OF).unwrap();
        let input = build_keep_input(&opened);
        let (mut reviews, receipt) = prepare(&state, &input, &Default::default(), None).unwrap();
        let snapshots: Vec<AccountState> = reviews.iter().map(|r| r.saved.clone()).collect();
        let mut intents = Vec::new();
        for r in &mut reviews {
            intents.push(
                unsubscribe::confirm(
                    &mut r.saved,
                    &r.preview,
                    &r.preview.receipt,
                    r.preview.confirmation_action,
                    None,
                    AS_OF,
                )
                .unwrap(),
            );
        }
        let mut batch = SubscriptionBatch {
            id: "batch-partial-test".into(),
            created_at: AS_OF,
            receipt,
            phase: BatchPhase::Staged,
            accounts: reviews
                .iter()
                .zip(&intents)
                .map(|(r, ids)| AccountBatchRecord {
                    account: r.account.id.clone(),
                    intent_ids: ids.clone(),
                    status: AccountBatchStatus::Staged,
                })
                .collect(),
        };
        let repo = state.accounts.repository().unwrap();
        let err = persist_and_execute(
            &repo.paths.data,
            &mut reviews,
            &mut batch,
            |_, r| r.store.save_state(&mut r.saved).map_err(|_| "save".into()),
            |idx, r| restore_review_snapshot(r, &snapshots[idx]),
            |idx, _| {
                if idx == 1 {
                    Err("provider timeout".into())
                } else {
                    Ok(())
                }
            },
        )
        .unwrap_err();
        assert_eq!(err, "provider timeout");
        drop(reviews);

        assert_eq!(repo.list().unwrap().len(), 2);
        for acct in [&first, &second] {
            let saved = repo.store(acct).unwrap().load_state().unwrap();
            assert_eq!(saved.unsubscribe.records().len(), 1);
        }
        let journal = load_batches(&repo.paths.data).unwrap();
        assert_eq!(journal.batches.len(), 1);
        assert_eq!(journal.batches[0].phase, BatchPhase::PartiallyFailed);
        assert_eq!(
            journal.batches[0].accounts[0].status,
            AccountBatchStatus::Completed
        );
        assert_eq!(
            journal.batches[0].accounts[1].status,
            AccountBatchStatus::Failed {
                error: "provider timeout".into()
            }
        );
    }

    #[test]
    fn rollback_restore_failure_records_rollback_failed_when_persisted_intent_remains() {
        let (_root, state, _first, _second) = setup_two_account_state();
        let opened = view(&state, AS_OF).unwrap();
        let input = build_keep_input(&opened);
        let (mut reviews, receipt) = prepare(&state, &input, &Default::default(), None).unwrap();
        let persisted_account = reviews[0].account.clone();
        let failed_account = reviews[1].account.clone();
        let mut intents = Vec::new();
        for r in &mut reviews {
            intents.push(
                unsubscribe::confirm(
                    &mut r.saved,
                    &r.preview,
                    &r.preview.receipt,
                    r.preview.confirmation_action,
                    None,
                    AS_OF,
                )
                .unwrap(),
            );
        }
        let mut batch = SubscriptionBatch {
            id: "batch-restore-fail-test".into(),
            created_at: AS_OF,
            receipt,
            phase: BatchPhase::Staged,
            accounts: reviews
                .iter()
                .zip(&intents)
                .map(|(r, ids)| AccountBatchRecord {
                    account: r.account.id.clone(),
                    intent_ids: ids.clone(),
                    status: AccountBatchStatus::Staged,
                })
                .collect(),
        };
        let repo = state.accounts.repository().unwrap();
        let err = persist_and_execute(
            &repo.paths.data,
            &mut reviews,
            &mut batch,
            |idx, r| {
                if idx == 1 {
                    Err("disk full".into())
                } else {
                    r.store.save_state(&mut r.saved).map_err(|_| "save".into())
                }
            },
            |_, _| Err("restore failed".into()),
            |_, _| Ok(()),
        )
        .unwrap_err();
        assert!(err.contains("rollback incomplete"), "{err}");
        drop(reviews);

        assert_eq!(
            repo.store(&persisted_account)
                .unwrap()
                .load_state()
                .unwrap()
                .unsubscribe
                .records()
                .len(),
            1
        );
        assert!(
            repo.store(&failed_account)
                .unwrap()
                .load_state()
                .unwrap()
                .unsubscribe
                .records()
                .is_empty()
        );
        let journal = load_batches(&repo.paths.data).unwrap();
        assert_eq!(journal.batches[0].phase, BatchPhase::RollbackFailed);
        assert_eq!(
            journal.batches[0].accounts[0].status,
            AccountBatchStatus::RollbackFailed {
                error: "restore failed".into()
            }
        );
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
        assert_eq!(journal.batches[0].accounts.len(), 1);
        assert_eq!(journal.batches[0].accounts[0].account, second.id);
    }
}
