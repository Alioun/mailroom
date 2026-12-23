pub(super) mod agent_edits;
pub(super) mod assistant;
pub(super) mod backlog;
pub(super) mod backlog_protocol;
pub(super) mod census_routes;
mod controller;
mod disclosure;
pub(super) mod events;
#[cfg(test)]
mod fixtures_tests;
pub(super) mod folder_provisioning;
pub(super) mod invoices;
pub(super) mod ledger;
pub(super) mod lifecycle;
mod local;
pub(super) mod managesieve;
pub(super) mod overview;
pub(super) mod proposals;
pub(super) mod recovery;
pub(super) mod sieve_transactions;
mod subscription_filing;
pub(super) mod subscription_review;
mod subscription_run;
pub(super) mod subscription_setup;
#[cfg(test)]
mod subscription_setup_tests;
pub(super) mod web;
pub(super) mod winddown;
#[cfg(test)]
mod wiring_tests;
pub(super) mod workspace_routes;

pub(super) use census_routes::{confirm, export_summary, open, report, review_summary};
pub(in crate::server) use controller::AccountController;
use controller::{AccountSource, failure, input, mailbox_consent, valid_timeout_secs};
use workspace_routes::{ledger_fresh, sync_ledger};
pub(super) use workspace_routes::{proof_download, proof_preview, workspace_open, workspace_save};

use super::{AppState, EmptyRequest};
use crate::{
    acquisition::{
        self, Account, AccountPaths, Accounts, AcquisitionError, Cancellation, OsCredentials,
        Provider, ScanProgress, SecretValue,
    },
    census::{AccountId, Census, ScanState},
    policy::{self, Operation},
    rules::workspace::{self, Workspace, WorkspaceInput},
};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex;

pub(super) async fn status(State(state): State<Arc<AppState>>) -> Response {
    Json(events::status_json(&state)).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ConnectRequest {
    provider: Provider,
    login: String,
    password: SecretValue,
}

pub(super) async fn connect(
    State(state): State<Arc<AppState>>,
    body: Result<Json<ConnectRequest>, JsonRejection>,
) -> Response {
    if state.accounts.vault().is_none() {
        if state.accounts.synthetic() {
            return failure(AcquisitionError::InvalidInput);
        }
        return (StatusCode::FORBIDDEN, Json(json!({"error":"Protected account installation is unavailable. Production account creation is denied before credential or provider access."}))).into_response();
    }
    let request = match input(body) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if !policy::authorize(Operation::Connect).allowed {
        return failure(AcquisitionError::InvalidInput);
    }
    launch_connection(state, move |repo| {
        repo.create_reviewed(request.provider, request.login, &request.password, |_| {
            web::connect_allowed()
        })
    })
    .await
}

pub(super) async fn synthetic(
    State(state): State<Arc<AppState>>,
    body: Result<Json<EmptyRequest>, JsonRejection>,
) -> Response {
    if let Err(error) = input(body) {
        return error;
    }
    if !state.accounts.synthetic() {
        return failure(AcquisitionError::InvalidInput);
    }
    synthetic_connection(state, Provider::MailboxOrg, FIRST_MAILBOX).await
}

pub(super) async fn synthetic_gmail(
    State(state): State<Arc<AppState>>,
    body: Result<Json<EmptyRequest>, JsonRejection>,
) -> Response {
    if let Err(error) = input(body) {
        return error;
    }
    if !state.accounts.synthetic() {
        return failure(AcquisitionError::InvalidInput);
    }
    synthetic_connection(state, Provider::Gmail, SECOND_MAILBOX).await
}

/// The logins of the made-up accounts, where the made-up aliases also lead.
const FIRST_MAILBOX: &str = "owner@example.test";
const SECOND_MAILBOX: &str = "second@example.test";
async fn synthetic_connection(
    state: Arc<AppState>,
    provider: Provider,
    login: &'static str,
) -> Response {
    launch_connection(state, move |repo| {
        repo.create(
            provider,
            login.into(),
            &SecretValue::new(b"synthetic-account-password".to_vec()),
        )
    })
    .await
}

/// Records what `outcome` shows about the login, and returns it. Only a refused
/// login or a missing credential counts against it. Any other error shows
/// nothing, unless `signed_in` says that a session was open before it.
fn note_login<T>(
    repo: &Accounts,
    account: &AccountId,
    outcome: Result<T, AcquisitionError>,
    signed_in: impl FnOnce() -> bool,
) -> Result<T, AcquisitionError> {
    let accepted = match &outcome {
        Ok(_) => Some(true),
        Err(AcquisitionError::Authentication | AcquisitionError::CredentialMissing) => Some(false),
        Err(_) => signed_in().then_some(true),
    };
    let noted = accepted.map_or(Ok(()), |a| repo.connection_observed(account, a));
    outcome.and_then(|value| noted.map(|()| value))
}

/// Runs `establish` in the account worker, then probes the account it returns read-only and
/// records what that shows about the login.
async fn launch_connection(
    state: Arc<AppState>,
    establish: impl FnOnce(&Accounts) -> Result<Account, AcquisitionError> + Send + 'static,
) -> Response {
    let reply_state = state.clone();
    match AccountController::spawn_account_job(
        state,
        controller::JobKind::Connect,
        controller::OperationAdmission::WaitInWorker,
        move |worker, cancel| {
            let repo = worker.accounts.repository()?;
            let account = establish(&repo)?;
            worker.accounts.update_job(|job| {
                job.account = Some(account.clone());
            });
            let probe = if worker.accounts.synthetic() {
                Ok(1)
            } else {
                repo.probe(&account.id, cancel)
            };
            let folders = note_login(&repo, &account.id, probe, || false)?;
            worker.accounts.update_job(|job| {
                job.progress.folders = folders;
            });
            Ok(())
        },
    ) {
        Ok(_) => status(State(reply_state)).await,
        Err(resp) => resp,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AccountRequest {
    account: AccountId,
}

pub(super) async fn scan(
    State(state): State<Arc<AppState>>,
    body: Result<Json<AccountRequest>, JsonRejection>,
) -> Response {
    let request = match input(body) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if !policy::authorize(Operation::Census).allowed {
        return failure(AcquisitionError::InvalidInput);
    }
    let reply_state = state.clone();
    match AccountController::spawn_account_job(
        state,
        controller::JobKind::Scan,
        controller::OperationAdmission::WaitInWorker,
        move |worker, cancel| {
            let repo = worker.accounts.repository()?;
            let account = repo.load(&request.account)?;
            worker.accounts.update_job(|job| {
                job.account = Some(account.clone());
            });
            let progress = |mut progress: ScanProgress| {
                progress.state = ScanState::Running;
                worker.accounts.update_job(|job| {
                    job.progress = progress;
                });
            };
            let begun = crate::census::acquisition::now();
            let scanned = if worker.accounts.synthetic() && !repo.installed_test_transport() {
                acquisition::synthetic::scan_with_trial(&repo, &account.id, cancel, progress)
            } else {
                repo.scan(&account.id, cancel, progress)
            };
            note_login(&repo, &account.id, scanned, || {
                // An open session means the login worked, whatever stopped the scan later.
                let census = repo.store(&account).ok().and_then(|s| s.load().ok());
                census
                    .and_then(|c| c.acquisition.latest)
                    .is_some_and(|a| a.started_at >= begun && a.session.is_some())
            })
            .map(|_| ())
        },
    ) {
        Ok(_) => status(State(reply_state)).await,
        Err(resp) => resp,
    }
}

pub(super) async fn cancel(
    State(state): State<Arc<AppState>>,
    body: Result<Json<EmptyRequest>, JsonRejection>,
) -> Response {
    if let Err(error) = input(body) {
        return error;
    }
    state.accounts.cancel_job();
    status(State(state)).await
}

pub(super) async fn list(
    State(state): State<Arc<AppState>>,
    body: Result<Json<EmptyRequest>, JsonRejection>,
) -> Response {
    if let Err(error) = input(body) {
        return error;
    }
    match tokio::task::spawn_blocking(move || {
        let _operation = state.accounts.operation.lock().expect("account operation");
        state.accounts.repository()?.list()
    })
    .await
    {
        Ok(Ok(accounts)) => Json(accounts).into_response(),
        Ok(Err(e)) => failure(e),
        Err(_) => failure(AcquisitionError::Storage),
    }
}
