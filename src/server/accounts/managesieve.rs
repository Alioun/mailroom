use super::*;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Open {},
    Start {},
    Cancel {},
    Status {},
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
    let installed = matches!(&state.accounts.source, AccountSource::Synthetic { accounts, .. } if accounts.sieve_installed())
        || state.accounts.vault_live();
    if !installed {
        return (StatusCode::FORBIDDEN, Json(json!({"error":"Production ManageSieve installation is unavailable. Access denied before repository, credentials or network.", "installed":false}))).into_response();
    }
    let request = match input(body) {
        Ok(r) => r,
        Err(e) => return e,
    };
    if matches!(request.command, Action::Status {}) {
        let (running, error) = state.accounts.sieve_job_status(&request.account);
        return Json(json!({"installed":true,"running":running,"error":error})).into_response();
    }
    if matches!(request.command, Action::Cancel {}) {
        if !state.accounts.cancel_job_if(|j| {
            matches!(&j.kind, controller::JobKind::SieveProbe(id) | controller::JobKind::Sieve(id) if id == &request.account)
        }) {
            return failure(AcquisitionError::InvalidInput);
        }
        return Json(json!({"cancel_requested":true})).into_response();
    }
    if matches!(request.command, Action::Start {}) {
        let kind = controller::JobKind::SieveProbe(request.account.clone());
        return match AccountController::spawn_account_job(
            state,
            kind,
            controller::OperationAdmission::RequireIdleNow,
            move |worker, cancel| {
                let repo = worker.accounts.repository()?;
                repo.discover_sieve(&request.account, cancel)
            },
        ) {
            Ok(_) => Json(json!({"started":true})).into_response(),
            Err(resp) => resp,
        };
    }
    AccountController::run_blocking_account_op(state, false, move |state| {
        let repo = state.accounts.repository()?;
        let account = repo.load(&request.account)?;
        let store = repo.store(&account)?;
        let saved = store.load_state()?;
        let context = repo.sieve_context(&account, &store)?;
        let recommendation = crate::acquisition::sieve_discovery::recommend_sieve_placement(&saved);
        Ok(json!({"installed":true,"current":saved.sieve.current(Some(&context), store.recovery_pending()),"recovery_hold":store.recovery_pending(),"facts":saved.sieve,"recommendation":recommendation,"limits":{"script_bytes":1048576,"attempt_bytes":4194304,"names":256},"limitations":"Matching observations are not a server transaction and cannot exclude change-and-revert. Include dependencies remain uncaptured. Compiler trust is unchanged."}))
    })
    .await
}

#[cfg(test)]
#[tokio::test]
async fn no_installed_source_denies_all_actions_before_repository_access() {
    use tower::ServiceExt;
    for synthetic in [false, true] {
        let state = Arc::new(AppState::new(synthetic));
        for action in ["open", "start", "cancel", "status"] {
            let response = super::super::router(state.clone())
                .oneshot(
                    axum::http::Request::builder()
                        .method("POST")
                        .uri("/api/accounts/managesieve")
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
    }
}
