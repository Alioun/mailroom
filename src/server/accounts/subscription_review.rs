use super::*;
use crate::{
    census::{AccountState, EncryptedStore},
    unsubscribe::{
        self, Folders, InstalledSynthetic, Method, Preview, ReviewInput, Selection, Wired,
        batch::{
            AccountBatchRecord, AccountBatchStatus, BatchPhase, SubscriptionBatch, load_batches,
            persist_and_execute,
        },
    },
};
use std::collections::{BTreeMap, BTreeSet};
use subtle::ConstantTimeEq;
const CONFIRM: &str = "Confirm exactly this list of separate subscription actions (synthetic only)";
const WIRED_CONFIRM: &str = "Confirm exactly this list of separate subscription actions";
fn confirmation_action(state: &AppState) -> &'static str {
    if super::unsubscribe::wired(state) {
        WIRED_CONFIRM
    } else {
        CONFIRM
    }
}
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
    installed: Option<InstalledSynthetic>,
    preview: Preview,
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
fn revalidate(
    state: &AppState,
    reviews: &[AccountReview],
    input: &Input,
    guard: Option<&crate::ledger::file::LockedLedger<'_>>,
) -> Result<crate::confirmation::Plan, String> {
    let mut previews = Vec::new();
    for r in reviews {
        let saved = r
            .store
            .load_state()
            .map_err(|_| "Revalidate subscription state")?;
        ledger_fresh(&saved, guard)?;
        let single = ReviewInput {
            as_of: input.as_of,
            selections: input
                .selections
                .iter()
                .filter(|t| t.account == r.account.id)
                .map(|t| Selection {
                    subscription: t.subscription.clone(),
                    method: t.method.clone(),
                })
                .collect(),
            folders: input.folders.clone(),
        };
        let wiring = Wired {
            trusted_recipients: state.accounts.synthetic() || state.accounts.vault_live(),
            authserv: state.accounts.writes.authserv(r.account.provider),
        };
        previews.push((
            &r.account.id,
            unsubscribe::preview(
                &saved,
                r.account.provider,
                r.store.keys(),
                &single,
                super::unsubscribe::pick(super::unsubscribe::wired(state), &wiring, &r.installed),
            )?,
        ));
    }
    let payload = zeroize::Zeroizing::new(
        serde_json::to_vec(&("separate-subscriptions-v1", input, &previews))
            .map_err(|_| "Review encoding")?,
    );
    Ok(crate::confirmation::Plan {
        exact_receipt: reviews[0]
            .store
            .keys()
            .binding_for(b"mailroom/unsubscribe-list-confirm/v1", &payload),
        actions: previews
            .iter()
            .flat_map(|(_, p)| unsubscribe::confirmation_plan(p).actions)
            .collect(),
    })
}
fn prepare(
    state: &AppState,
    input: &Input,
    guard: Option<&crate::ledger::file::LockedLedger<'_>>,
) -> Result<(Vec<AccountReview>, String), String> {
    if input.selections.is_empty() || input.selections.len() > 64 {
        return Err("Choose 1..64 separate subscriptions".into());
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
    let wired = super::unsubscribe::wired(state);
    let mut reviews = Vec::new();
    for (id, selections) in selected {
        let account = repo
            .load(&AccountId::new(&id).map_err(|_| "Invalid account")?)
            .map_err(|_| "Account unavailable")?;
        let store = repo
            .store(&account)
            .map_err(|_| "Account storage unavailable")?;
        if store.recovery_pending() {
            return Err(
                "Fresh provider evidence and reconciliation required after recovery".into(),
            );
        }
        let mut saved = store.load_state().map_err(|_| "Census unavailable")?;
        sync_ledger(
            &mut saved,
            &store,
            &repo
                .workspace_context(&account, &store)
                .map_err(|e| e.to_string())?,
            guard,
        )?;
        let installed = match &state.accounts.source {
            AccountSource::Synthetic { mailboxes, .. } if !wired => {
                Some(InstalledSynthetic::open(mailboxes, &store, &saved)?)
            }
            _ => None,
        };
        let wiring = Wired {
            trusted_recipients: state.accounts.synthetic() || state.accounts.vault_live(),
            authserv: state.accounts.writes.authserv(account.provider),
        };
        let single = ReviewInput {
            as_of: input.as_of,
            selections,
            folders: input.folders.clone(),
        };
        let preview = unsubscribe::preview(
            &saved,
            account.provider,
            store.keys(),
            &single,
            super::unsubscribe::pick(wired, &wiring, &installed),
        )?;
        reviews.push(AccountReview {
            account,
            store,
            saved,
            installed,
            preview,
        });
    }
    let payload = zeroize::Zeroizing::new(
        serde_json::to_vec(&(
            "separate-subscriptions-v1",
            input,
            reviews
                .iter()
                .map(|r| (&r.account.id, &r.preview))
                .collect::<Vec<_>>(),
        ))
        .map_err(|_| "Review encoding")?,
    );
    let receipt = reviews[0]
        .store
        .keys()
        .binding_for(b"mailroom/unsubscribe-list-confirm/v1", &payload);
    Ok((reviews, receipt))
}
fn view(state: &AppState, as_of: i64) -> Result<serde_json::Value, String> {
    let wired = super::unsubscribe::wired(state);
    let repo = state
        .accounts
        .repository()
        .map_err(|_| "Account repository unavailable")?;
    let mut accounts = Vec::new();
    let mut recovering_accounts = Vec::new();
    for account in repo.list().map_err(|_| "Accounts unavailable")? {
        let store = repo
            .store(&account)
            .map_err(|_| "Account storage unavailable")?;
        if !store.path().exists() {
            continue;
        }
        if store.recovery_pending() {
            recovering_accounts.push(account.id.clone());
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
        let installed = match &state.accounts.source {
            AccountSource::Synthetic { mailboxes, .. } if !wired => {
                Some(InstalledSynthetic::open(mailboxes, &store, &saved)?)
            }
            _ => None,
        };
        let wiring = Wired {
            trusted_recipients: state.accounts.synthetic() || state.accounts.vault_live(),
            authserv: state.accounts.writes.authserv(account.provider),
        };
        let mut report = unsubscribe::report(
            &saved,
            account.provider,
            store.keys(),
            as_of,
            super::unsubscribe::pick(wired, &wiring, &installed),
        )?;
        if unsubscribe::match_earlier_records(&mut saved, &report.rows) {
            store
                .save_state(&mut saved)
                .map_err(|_| "Persist matched subscription records")?;
            report.revision = saved.revision;
        }
        accounts.push(json!({"account":account.id,"report":report,"history":saved.unsubscribe.records(),"mutes":saved.unsubscribe.mutes,"synthetic":installed.is_some(),"wired":wired,"production_available":state.accounts.vault_live(),"q20_scope":"separate_subscriptions"}));
    }
    let review_available = !wired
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
        "synthetic": !wired,
        "review_available": review_available,
        "batches": batches,
        "q20_scope": "separate_subscriptions",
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
    let wired = super::unsubscribe::wired(&state);
    let vault_local_only = state.accounts.vault_live()
        && match &request.command {
            Action::Preview { .. } => true,
            Action::Confirm { input, .. } => !input.selections.iter().any(|s| {
                matches!(
                    s.method,
                    Method::OneClick | Method::LocalMail | Method::MailAppPreparation
                )
            }),
            Action::Open { .. } => true,
        };
    let permit = if wired && !matches!(request.command, Action::Open { .. }) && !vault_local_only {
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
        let as_of=match request.command {
            Action::Open {as_of}=>as_of,
            Action::Preview {input}=>{
                let (reviews,receipt)=prepare(&state,&input,ledger_guard.as_ref())?;
                let mail=reviews.iter().find_map(|r|r.preview.local_mail_confirmation);
                let (handle,request)=state.accounts.confirmations.lock().expect("confirmations").offer(confirmation_plan(&reviews,&receipt))?;
                return Ok(json!({"previews":reviews.iter().map(|r|&r.preview).collect::<Vec<_>>(),"receipt":handle,"confirmation_action":confirmation_action(&state),"local_mail_confirmation":mail,"confirmation":request}));
            },
            Action::Confirm {input,receipt,confirmation_action,mail_confirmation_action}=>{
                let (mut reviews,current)=prepare(&state,&input,ledger_guard.as_ref())?;
                if confirmation_action!=self::confirmation_action(&state) || reviews.iter().any(|r|r.preview.local_mail_confirmation.is_some_and(|a|mail_confirmation_action.as_deref()!=Some(a))) {return Err("Exact multi-account subscription list changed".into());}
                let current_plan=confirmation_plan(&reviews,&current);
                let consent=state.accounts.confirmations.lock().expect("confirmations").confirm(&receipt,&current_plan,|| {
                    revalidate(&state,&reviews,&input,ledger_guard.as_ref())
                })?;
                if consent.receipt().as_bytes().ct_eq(current.as_bytes()).unwrap_u8()!=1 {return Err("Exact subscription receipt changed".into());}
                let executions = reviews.iter().map(|r| {
                    permit.as_ref().map(|p| super::unsubscribe::PreparedWired::new(&state, p, r.account.provider, &r.preview)).transpose()
                }).collect::<Result<Vec<_>, _>>()?;
                let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_| "Invalid clock")?.as_secs() as i64;
                let snapshots: Vec<AccountState> = reviews.iter().map(|r| r.saved.clone()).collect();
                let mut intents=Vec::new();
                for r in &mut reviews {
                    let ids=unsubscribe::confirm(&mut r.saved,&r.preview,&r.preview.receipt,r.preview.confirmation_action,mail_confirmation_action.as_deref(),now)?;
                    intents.push(ids);
                }
                let mut batch = SubscriptionBatch {
                    id: format!("{:032x}", rand::random::<u128>()),
                    created_at: now,
                    receipt: current.clone(),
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
                let repo = state.accounts.repository().map_err(|_| "Account repository unavailable")?;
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
                    || unsubscribe::boundary("before"),
                    |idx, r| {
                        let ids = &intents[idx];
                        if wired {
                            if let Some(execution) = executions[idx].as_ref() {
                                execution.execute(&repo, &r.account, &r.store, &mut r.saved, &r.preview, ids, input.as_of)?;
                            }
                            return Ok(());
                        }
                        for (id, action) in ids.iter().zip(&r.preview.actions) {
                            if matches!(action.method, Method::OneClick | Method::LocalMail) {
                                let entry=r.saved.unsubscribe.record(id).ok_or("Missing intent")?.entry;
                                let source=unsubscribe::source(&r.saved,&action.source).ok_or("Source changed")?;
                                let installed = r.installed.as_mut().ok_or("No installed fake transport")?;
                                installed.submit(id,&entry,source,&action.recipient)?;
                                unsubscribe::boundary("effect");
                                unsubscribe::observe(&mut r.saved,installed,id)?;
                                r.store.save_state(&mut r.saved).map_err(|_| "Persist effect observation")?;
                            }
                        }
                        Ok(())
                    },
                )?;
                input.as_of
            },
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
        let (mut reviews, receipt) = prepare(&state, &input, None).unwrap();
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
            || {},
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
        let (mut reviews, receipt) = prepare(&state, &input, None).unwrap();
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
            || {},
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
        let (mut reviews, receipt) = prepare(&state, &input, None).unwrap();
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
            || {},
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
