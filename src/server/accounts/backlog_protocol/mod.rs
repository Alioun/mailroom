mod execute;
use execute::execute;
#[cfg(test)]
mod copy_tests;
#[cfg(test)]
mod tests;

use super::*;
use crate::backlog::{
    Options, gmail_journal,
    protocol::{self, Status},
    read_state::{Approval, MarksRead, UndoPart},
};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum CopyUndoSelection {
    Initial {
        run: String,
    },
    AfterClear {
        run: String,
        forward: usize,
        clear: usize,
    },
}

impl CopyUndoSelection {
    fn target(&self) -> acquisition::CopyUndoTarget<'_> {
        match self {
            Self::Initial { run } => acquisition::CopyUndoTarget::Initial { run },
            Self::AfterClear {
                run,
                forward,
                clear,
            } => acquisition::CopyUndoTarget::AfterClear {
                run,
                forward: *forward,
                clear: *clear,
            },
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Preview {
        options: Options,
    },
    Confirm {
        options: Options,
        receipt: String,
        confirmed: bool,
        /// The user knows that the read state cannot be undone.
        #[serde(default)]
        without_undo: bool,
    },
    Status {},
    Cancel {},
    Reconcile {
        run: String,
    },
    Resume {
        run: String,
    },
    UndoPreview {
        run: String,
        #[serde(default)]
        part: UndoPart,
    },
    Undo {
        run: String,
        receipt: String,
        confirmed: bool,
        #[serde(default)]
        part: UndoPart,
    },
    ResumeUndo {
        run: String,
        #[serde(default)]
        part: UndoPart,
    },
    CopyConfirm {
        options: Options,
        receipt: String,
        confirmed: bool,
    },
    CopyContinue {
        run: String,
        work: acquisition::CopyContinuationWork,
    },
    CopyUndoPreview {
        target: CopyUndoSelection,
    },
    CopyUndoConfirm {
        target: CopyUndoSelection,
        receipt: String,
        confirmed: bool,
    },
    ClosePreview {
        run: String,
    },
    Close {
        run: String,
        receipt: String,
        confirmed: bool,
    },
    LabelPreview {
        options: Options,
    },
    LabelConfirm {
        options: Options,
        receipt: String,
        confirmed: bool,
    },
    LabelReconcile {
        operation: String,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::server) struct Request {
    account: AccountId,
    command: Action,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Move,
    Gmail,
}
impl Kind {
    fn installed(self, accounts: &acquisition::Accounts) -> bool {
        match self {
            Self::Move => accounts.backlog_installed(None),
            Self::Gmail => accounts.labels_installed(None),
        }
    }
    fn account_allowed(self, accounts: &acquisition::Accounts, id: &AccountId) -> bool {
        match self {
            Self::Move => accounts.backlog_installed(Some(id)),
            Self::Gmail => accounts.labels_installed(Some(id)),
        }
    }
    fn denial(self) -> &'static str {
        match self {
            Self::Move => {
                "Protocol MOVE requires a separately installed loopback message source. Production and ordinary read/create installations deny before repository or credential access."
            }
            Self::Gmail => {
                "Gmail label sorting requires a separately installed loopback X-GM-EXT-1 source. Production and ordinary read/create installations deny before repository or credential access."
            }
        }
    }
}
pub(in crate::server) async fn handle(
    state: State<Arc<AppState>>,
    body: Result<Json<Request>, JsonRejection>,
) -> Response {
    serve(state, body, Kind::Move).await
}
pub(in crate::server) async fn handle_gmail(
    state: State<Arc<AppState>>,
    body: Result<Json<Request>, JsonRejection>,
) -> Response {
    serve(state, body, Kind::Gmail).await
}
async fn serve(
    State(state): State<Arc<AppState>>,
    body: Result<Json<Request>, JsonRejection>,
    kind: Kind,
) -> Response {
    if matches!(
        &body,
        Ok(Json(Request {
            command: Action::CopyConfirm { .. }
                | Action::CopyContinue { .. }
                | Action::CopyUndoPreview { .. }
                | Action::CopyUndoConfirm { .. },
            ..
        }))
    ) {
        return (StatusCode::FORBIDDEN, Json(json!({"error":"COPY workflow installation is held pending connected-runtime and interface acceptance."}))).into_response();
    }
    let status_only = matches!(
        &body,
        Ok(Json(Request {
            command: Action::Status {},
            ..
        }))
    );
    if !status_only {
        if let Err(resp) = state
            .accounts
            .require_feature_installed(|a| kind.installed(a), kind.denial())
        {
            return resp;
        }
    }
    let request = match input(body) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let is_write = matches!(
        request.command,
        Action::Confirm { .. }
            | Action::Resume { .. }
            | Action::Undo { .. }
            | Action::ResumeUndo { .. }
            | Action::Close { .. }
            | Action::LabelConfirm { .. }
    );
    if !status_only {
        if let Err(resp) = state.accounts.require_feature_account(
            |a| kind.account_allowed(a, &request.account),
            is_write.then_some(
                "Live provider writes are locked in Read-only mode. Enable Live writes in Settings to move messages or update Gmail labels.",
            ),
        ) {
            return resp;
        }
    }
    if matches!(request.command, Action::Cancel {}) {
        return match tokio::task::spawn_blocking(move || {
            let _admission = state.accounts.admission.lock().expect("account admission");
            let target = request.account.clone();
            state.accounts.cancel_and_join(
                &_admission,
                |j| matches!(&j.kind, controller::JobKind::Backlog(id) if id == &target),
                |matching| {
                    if matching && kind == Kind::Gmail {
                        crate::acquisition::gmail_backlog::boundary("gmail_cancel_signalled");
                    }
                },
            )?;
            let _operation = state.accounts.operation.lock().expect("operation");
            crate::acquisition::backlog::boundary("move_cancel_before_save");
            execute(&state, &request, Cancellation::default(), kind)
        })
        .await
        {
            Ok(Ok(value)) => Json(value).into_response(),
            Ok(Err(error)) => failure(error),
            Err(_) => failure(AcquisitionError::Storage),
        };
    }
    if matches!(
        request.command,
        Action::Confirm { .. }
            | Action::CopyConfirm { .. }
            | Action::CopyContinue {
                work: acquisition::CopyContinuationWork::Resume
                    | acquisition::CopyContinuationWork::ResumeUndo,
                ..
            }
            | Action::Resume { .. }
            | Action::Undo { .. }
            | Action::CopyUndoConfirm { .. }
            | Action::ResumeUndo { .. }
            | Action::LabelConfirm { .. }
    ) {
        let job_kind = controller::JobKind::Backlog(request.account.clone());
        return match AccountController::spawn_account_job(
            state,
            job_kind,
            controller::OperationAdmission::RequireIdleNow,
            move |worker, cancel| execute(&worker, &request, cancel, kind).map(|_| ()),
        ) {
            Ok(_) => Json(json!({"started":true})).into_response(),
            Err(resp) => resp,
        };
    }
    AccountController::run_blocking_account_op(state, status_only, move |state| {
        execute(state, &request, Cancellation::default(), kind)
    })
    .await
}
