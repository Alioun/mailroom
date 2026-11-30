use super::*;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Preview {},
    Confirm {
        receipt: String,
        confirmed: bool,
    },
    Status {},
    Cancel {},
    Reconcile {
        operation: String,
    },
    CompensationPreview {
        operation: String,
    },
    CompensationConfirm {
        operation: String,
        receipt: String,
        confirmed: bool,
    },
    RecordPlacement {
        placement: Option<crate::rules::composition::Placement>,
    },
    RemovalPreview {},
    RemovalConfirm {
        receipt: String,
        confirmed: bool,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::server) struct Request {
    account: AccountId,
    command: Action,
}
pub(in crate::server) async fn handle(
    State(state): State<Arc<AppState>>,
    body: Result<Json<Request>, JsonRejection>,
) -> Response {
    if let Err(resp) = state.accounts.authorize_feature(
        |a, _| a.sieve_write_installed(),
        None,
        true,
        false,
        "ManageSieve writes require a separately installed fixture ownership source. Production and read-only installations deny before repository, credentials, helper or network access.",
        "",
    ) {
        return resp;
    }
    let request = match input(body) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let is_write = matches!(
        request.command,
        Action::Confirm { .. } | Action::CompensationConfirm { .. } | Action::RemovalConfirm { .. }
    );
    if let Err(resp) = state.accounts.authorize_feature(
        |a, id| id.is_some_and(|id| a.sieve_write_account(id)),
        Some(&request.account),
        false,
        is_write,
        "",
        "Live provider writes are locked in Read-only mode. Enable Live writes in Settings to deploy or remove Sieve scripts.",
    ) {
        return resp;
    }
    if matches!(request.command, Action::Cancel {}) {
        state.accounts.cancel_job_if(|j| {
            matches!(&j.kind, controller::JobKind::Sieve(id) | controller::JobKind::SieveProbe(id) if id == &request.account)
        });
        return Json(json!({"cancel_requested":true})).into_response();
    }
    if is_write {
        let kind = controller::JobKind::Sieve(request.account.clone());
        return match AccountController::spawn_account_job(state, kind, move |worker, cancel| {
            execute(&worker, &request, cancel).map(|_| ())
        }) {
            Ok(_) => Json(json!({"started":true})).into_response(),
            Err(resp) => resp,
        };
    }
    AccountController::run_blocking_account_op(state, false, move |state| {
        execute(state, &request, Cancellation::default())
    })
    .await
}
fn execute(
    state: &Arc<AppState>,
    request: &Request,
    cancel: Cancellation,
) -> Result<serde_json::Value, AcquisitionError> {
    let repo = state.accounts.repository()?;
    let account = repo.load(&request.account)?;
    let store = repo.store(&account)?;
    let mut saved = store.load_state()?;
    if matches!(request.command, Action::Status {}) {
        let recommendation = crate::acquisition::sieve_discovery::recommend_sieve_placement(&saved);
        return Ok(
            json!({"installed":true,"live_writes":state.accounts.live_writes(),"recovery_hold":store.recovery_pending(),"placement":saved.sieve_placement,"recommendation":recommendation,"journal":saved.sieve_transactions,"limitations":acquisition::sieve_transaction::LIMITATIONS}),
        );
    }
    if store.recovery_pending() {
        return Err(AcquisitionError::LifecyclePending);
    }
    let guard = state
        .accounts
        .ledger()?
        .map(|l| l.lock())
        .transpose()
        .map_err(|_| AcquisitionError::Storage)?;
    sync_ledger(
        &mut saved,
        &store,
        &repo.workspace_context(&account, &store)?,
        guard.as_ref(),
    )
    .map_err(|_| AcquisitionError::InvalidInput)?;
    ledger_fresh(&saved, guard.as_ref()).map_err(|_| AcquisitionError::InvalidInput)?;
    use acquisition::sieve_transaction::Request as R;
    match &request.command {
        Action::Preview {} => Ok(json!(repo.transaction_review(
            &account,
            &store,
            &saved,
            R::Deploy,
            cancel
        )?)),
        Action::RemovalPreview {} => Ok(json!(repo.transaction_review(
            &account,
            &store,
            &saved,
            R::Removal,
            cancel
        )?)),
        Action::CompensationPreview { operation } => Ok(json!(repo.transaction_review(
            &account,
            &store,
            &saved,
            R::Compensation(operation),
            cancel
        )?)),
        Action::Confirm { receipt, confirmed }
        | Action::RemovalConfirm { receipt, confirmed }
        | Action::CompensationConfirm {
            receipt, confirmed, ..
        } => {
            if !confirmed {
                return Err(AcquisitionError::InvalidInput);
            }
            AccountController::check_write_still_armed(state, &cancel)?;
            let kind = match &request.command {
                Action::CompensationConfirm { operation, .. } => R::Compensation(operation),
                Action::RemovalConfirm { .. } => R::Removal,
                _ => R::Deploy,
            };
            let operation = match kind {
                R::Compensation(_) => "Apply the previewed Sieve compensation",
                R::Removal => "Remove the previewed Sieve script",
                _ => "Upload and activate the previewed Sieve script",
            };
            mailbox_consent(&state, &account.id, operation, receipt)?;
            repo.transaction_confirm(&account, &store, &mut saved, kind, receipt, cancel, |s| {
                ledger_fresh(s, guard.as_ref())
            })?;
            Ok(json!({"journal":saved.sieve_transactions}))
        }
        Action::RecordPlacement { placement } => {
            repo.record_placement(&account, &store, &mut saved, placement.clone())?;
            Ok(
                json!({"installed":true,"recovery_hold":false,"placement":saved.sieve_placement,"journal":saved.sieve_transactions,"limitations":acquisition::sieve_transaction::LIMITATIONS}),
            )
        }
        Action::Reconcile { operation } => {
            repo.transaction_reconcile(&account, &store, &mut saved, operation, cancel)?;
            Ok(
                json!({"installed":true,"recovery_hold":false,"placement":saved.sieve_placement,"journal":saved.sieve_transactions,"limitations":acquisition::sieve_transaction::LIMITATIONS}),
            )
        }
        Action::Status {} | Action::Cancel {} => unreachable!(),
    }
}

#[cfg(test)]
#[tokio::test]
async fn absent_write_installation_denies_every_action_without_repository_access() {
    use tower::ServiceExt;
    for installation in 0..3 {
        let fake = (installation == 2).then(|| acquisition::SieveFake::start("normal", None));
        let mut app = AppState::new(installation != 0);
        if let (Some(fake), AccountSource::Synthetic { accounts, .. }) =
            (&fake, &mut app.accounts.source)
        {
            Arc::get_mut(accounts).unwrap().install_sieve_fixture(fake);
        }
        let state = Arc::new(app);
        for action in [
            "preview",
            "confirm",
            "status",
            "cancel",
            "reconcile",
            "compensation_preview",
            "compensation_confirm",
            "record_placement",
            "removal_preview",
            "removal_confirm",
        ] {
            let response = super::super::router(state.clone())
                .oneshot(
                    axum::http::Request::builder()
                        .method("POST")
                        .uri("/api/accounts/sieve-transactions")
                        .header("Host", super::super::ADDRESS)
                        .header("Origin", super::super::ORIGIN)
                        .header("Content-Type", "application/json")
                        .header("X-Mailroom-Token", state.token.as_str())
                        .body(axum::body::Body::from(
                            json!({"account":"invented","command":{"action":action}}).to_string(),
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
        assert_eq!(
            state
                .accounts
                .repository_accesses
                .load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        if let Some(fake) = fake {
            assert!(fake.commands.lock().unwrap().is_empty());
        }
    }
}
