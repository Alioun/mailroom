use super::*;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Preview {
        #[serde(default)]
        intent: crate::backlog::Intent,
    },
    Confirm {
        receipt: String,
        confirmed: bool,
        #[serde(default)]
        intent: crate::backlog::Intent,
    },
    Status {},
    Cancel {},
    Reconcile {
        operation: String,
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
    if let Err(resp) = state.accounts.require_feature_installed(
        |a| a.folders_installed(),
        "Folder creation requires a separately installed synthetic create source. Production and read-only installations deny before repository, credential, helper or network access.",
    ) {
        return resp;
    }
    let request = match input(body) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if let Err(resp) = state.accounts.require_feature_account(
        |a| a.folders_account(&request.account),
        matches!(request.command, Action::Confirm { .. }).then_some(
            "Live provider writes are locked in Read-only mode. Enable Live writes in Settings to create IMAP folders.",
        ),
    ) {
        return resp;
    }
    if matches!(request.command, Action::Cancel {}) {
        state.accounts.cancel_job_if(
            |j| matches!(&j.kind, controller::JobKind::Folders(id) if id == &request.account),
        );
        return Json(json!({"cancel_requested":true})).into_response();
    }
    if matches!(request.command, Action::Confirm { .. }) {
        let kind = controller::JobKind::Folders(request.account.clone());
        return match AccountController::spawn_account_job(
            state,
            kind,
            controller::OperationAdmission::RequireIdleNow,
            move |worker, cancel| execute(&worker, &request, cancel).map(|_| ()),
        ) {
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
        return Ok(
            json!({"installed":true,"recovery_hold":store.recovery_pending(),"journal":saved.folder_provisioning,"limitations":acquisition::folder_provisioning::LIMITATIONS}),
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
    match &request.command {
        Action::Preview { intent } => Ok(json!(repo.folder_preview_for(
            &account,
            &store,
            &saved,
            intent.clone(),
            cancel
        )?)),
        Action::Confirm {
            receipt,
            confirmed,
            intent,
        } => {
            if !confirmed {
                return Err(AcquisitionError::InvalidInput);
            }
            AccountController::check_write_still_armed(state, &cancel)?;
            mailbox_consent(
                &state,
                &account.id,
                if *intent == crate::backlog::Intent::ArchiveUnmatched {
                    "Create the previewed archive folders"
                } else {
                    "Create the previewed folders"
                },
                receipt,
            )?;
            repo.folder_confirm_for(
                &account,
                &store,
                &mut saved,
                receipt,
                intent.clone(),
                cancel,
                |s| ledger_fresh(s, guard.as_ref()),
            )?;
            Ok(json!({"journal":saved.folder_provisioning}))
        }
        Action::Reconcile { operation } => {
            repo.folder_reconcile(&account, &store, &mut saved, operation, cancel)?;
            Ok(
                json!({"installed":true,"recovery_hold":false,"journal":saved.folder_provisioning,"limitations":acquisition::folder_provisioning::LIMITATIONS}),
            )
        }
        Action::Status {} | Action::Cancel {} => unreachable!(),
    }
}
#[cfg(test)]
#[tokio::test]
async fn absent_read_only_and_wrong_account_deny_without_repository_credentials_helper_or_network()
{
    use tower::ServiceExt;
    for installation in 0..4 {
        let mut app = AppState::new(installation != 0);
        let root = tempfile::tempdir().unwrap();
        let mut folder_fake = None;
        let mut read_fake = None;
        if installation == 2 {
            let fake = acquisition::SieveFake::start("normal", None);
            if let AccountSource::Synthetic { accounts, .. } = &mut app.accounts.source {
                Arc::get_mut(accounts).unwrap().install_sieve_fixture(&fake);
            }
            read_fake = Some(fake);
        }
        if installation == 3 {
            let (repo, _, fake) = acquisition::folder_provisioning::tests::install(root.path());
            app.accounts.source = AccountSource::Synthetic {
                accounts: Arc::new(repo),
                _directory: tempfile::tempdir().unwrap(),
                mailboxes: root.path().join("mailboxes"),
            };
            folder_fake = Some(fake);
        }
        let credential_accesses = match &mut app.accounts.source {
            AccountSource::Synthetic { accounts, .. } => {
                Some(Arc::get_mut(accounts).unwrap().track_credential_accesses())
            }
            AccountSource::Os
            | AccountSource::Installed { .. }
            | AccountSource::Unavailable
            | AccountSource::Vault { .. } => None,
        };
        let state = Arc::new(app);
        for action in ["preview", "confirm", "status", "cancel", "reconcile"] {
            let command = match action {
                "confirm" => json!({"action":action,"receipt":"a".repeat(64),"confirmed":true}),
                "reconcile" => json!({"action":action,"operation":"a".repeat(64)}),
                _ => json!({"action":action}),
            };
            let response = super::super::router(state.clone())
                .oneshot(
                    axum::http::Request::builder()
                        .method("POST")
                        .uri("/api/accounts/folders")
                        .header("Host", super::super::ADDRESS)
                        .header("Origin", super::super::ORIGIN)
                        .header("Content-Type", "application/json")
                        .header("X-Mailroom-Token", state.token.as_str())
                        .body(axum::body::Body::from(
                            json!({"account":"invented","command":command}).to_string(),
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                response.status(),
                if installation == 3 {
                    StatusCode::UNPROCESSABLE_ENTITY
                } else {
                    StatusCode::FORBIDDEN
                }
            );
        }
        assert_eq!(
            state
                .accounts
                .repository_accesses
                .load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        assert_eq!(state.accounts.confirmations.lock().unwrap().accesses, 0);
        if let Some(accesses) = credential_accesses {
            assert_eq!(accesses.load(std::sync::atomic::Ordering::SeqCst), 0);
        }
        if let Some(fake) = &folder_fake {
            assert_eq!(
                fake.connections.load(std::sync::atomic::Ordering::SeqCst),
                0
            );
        }
        if let Some(fake) = &read_fake {
            assert!(fake.commands.lock().unwrap().is_empty());
        }
        drop(folder_fake);
    }
}
