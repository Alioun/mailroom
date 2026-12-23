use super::super::AppState;
use super::local;
use crate::{
    acquisition::{
        self, Account, AccountPaths, Accounts, AcquisitionError, Cancellation, OsCredentials,
        ScanProgress, vault::Vault,
    },
    census::{AccountId, ScanState},
    confirmation::{
        Boundary, Plan, Request,
        dialog::{Dialog, Summary, SystemDialog},
    },
};
use axum::{
    Json,
    extract::rejection::JsonRejection,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use serde_json::json;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub(super) const DEFAULT_LIVE_WRITES_TIMEOUT_SECS: u64 = 15 * 60;
pub(super) const DEFAULT_VAULT_IDLE_TIMEOUT_SECS: u64 = 30 * 60;
pub(super) const MIN_TIMEOUT_SECS: u64 = 60;
pub(super) const MAX_TIMEOUT_SECS: u64 = 24 * 60 * 60;

#[derive(Clone, Copy, Debug)]
enum ArmedTimer {
    /// Counting down toward `deadline`.
    Running { deadline: Instant },
    /// Frozen while a background job runs, preserving remaining duration.
    Paused { remaining: Duration },
    /// Live writes armed without an auto-disarm timeout (`timeout_secs == 0`).
    Untimed,
}

#[derive(Clone, Debug)]
pub(super) struct SafetyAuditEvent {
    pub(super) id: String,
    pub(super) status: &'static str,
    pub(super) summary: String,
    pub(super) timestamp: u64,
}

#[derive(Clone, Debug)]
pub(super) struct SafetyState {
    live_writes_timer: Option<ArmedTimer>,
    /// How often live writes were turned on. Names the current armed session.
    armed_sessions: u64,
    pub(super) live_writes_timeout_secs: u64,
    pub(super) vault_idle_timeout_secs: u64,
    pub(super) last_activity: Instant,
    audit_seq: u64,
    audit_events: Vec<SafetyAuditEvent>,
}

impl SafetyState {
    fn record_audit(&mut self, status: &'static str, summary: impl Into<String>) {
        self.audit_seq = self.audit_seq.wrapping_add(1);
        let timestamp = crate::backlog::retention::now();
        self.audit_events.push(SafetyAuditEvent {
            id: format!("safety-{}-{}", timestamp, self.audit_seq),
            status,
            summary: summary.into(),
            timestamp,
        });
        if self.audit_events.len() > 32 {
            let excess = self.audit_events.len() - 32;
            self.audit_events.drain(..excess);
        }
    }
}

impl Default for SafetyState {
    fn default() -> Self {
        Self {
            live_writes_timer: None,
            armed_sessions: 0,
            live_writes_timeout_secs: DEFAULT_LIVE_WRITES_TIMEOUT_SECS,
            vault_idle_timeout_secs: DEFAULT_VAULT_IDLE_TIMEOUT_SECS,
            last_activity: Instant::now(),
            audit_seq: 0,
            audit_events: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct SafetySnapshot {
    pub(super) live_writes: bool,
    pub(super) live_writes_expires_in_secs: Option<u64>,
    pub(super) live_writes_timeout_secs: u64,
    pub(super) vault_idle_timeout_secs: u64,
    pub(super) vault_locks_in_secs: Option<u64>,
}

pub(in crate::server) struct AccountController {
    #[cfg(test)]
    pub(super) assistant_cli: Option<crate::agent::t3::Client>,
    pub(super) source: AccountSource,
    job: Mutex<Option<Job>>,
    pub(super) operation: Mutex<()>,
    pub(super) admission: Mutex<()>,
    pub(super) worker: Mutex<Option<std::thread::JoinHandle<()>>>,
    /// Read only through `ledger()`, which refuses while the vault is locked.
    pub(super) installed_ledger: Option<crate::ledger::InstalledLedger>,
    pub(super) confirmations: Mutex<Boundary>,
    /// Only in local web mode, where `confirmations` trusts the page. No script in the
    /// page can approve here, because macOS asks.
    pub(super) outside: Option<Outside>,
    pub(super) subscriptions: super::subscription_run::Subscriptions,
    /// The real send, one-click and mail-app adapters, each behind a write permit.
    pub(super) writes: crate::send::wiring::Endpoints,
    /// Session-only safety toggle & inactivity timeouts. Always starts disarmed.
    safety: Mutex<SafetyState>,
    /// Monotonic event sequence for instant UI updates via `/api/accounts/events`.
    events: tokio::sync::watch::Sender<u64>,
    #[cfg(test)]
    pub(super) repository_accesses: std::sync::atomic::AtomicUsize,
}

pub(super) enum AccountSource {
    Os,
    Unavailable,
    Installed {
        accounts: Arc<Accounts>,
    },
    Synthetic {
        accounts: Arc<Accounts>,
        _directory: tempfile::TempDir,
        mailboxes: std::path::PathBuf,
    },
    /// The browser setup: its own roots, every credential in the vault.
    Vault {
        accounts: Arc<Accounts>,
        vault: Arc<Vault>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OperationAdmission {
    RequireIdleNow,
    WaitInWorker,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum JobKind {
    Connect,
    Scan,
    SieveProbe(AccountId),
    Folders(AccountId),
    Sieve(AccountId),
    Backlog(AccountId),
}

impl JobKind {
    pub(super) fn operation_name(&self) -> &'static str {
        match self {
            Self::Connect => "connect",
            Self::Scan => "scan",
            Self::SieveProbe(_) => "sieve_probe",
            Self::Folders(_) => "folders",
            Self::Sieve(_) => "sieve",
            Self::Backlog(_) => "backlog",
        }
    }

    pub(super) fn account_id(&self) -> Option<&AccountId> {
        match self {
            Self::Connect | Self::Scan => None,
            Self::SieveProbe(id) | Self::Folders(id) | Self::Sieve(id) | Self::Backlog(id) => {
                Some(id)
            }
        }
    }

    pub(super) fn is_provider_write(&self) -> bool {
        matches!(self, Self::Folders(_) | Self::Sieve(_) | Self::Backlog(_))
    }
}

#[derive(Clone, Serialize)]
pub(super) struct Job {
    pub(super) operation: &'static str,
    #[serde(skip)]
    pub(super) kind: JobKind,
    pub(super) account: Option<Account>,
    pub(super) progress: ScanProgress,
    pub(super) error: Option<AcquisitionError>,
    #[serde(skip)]
    pub(super) cancel: Cancellation,
}

impl Job {
    pub(super) fn matches_account(&self, id: &AccountId) -> bool {
        self.kind.account_id() == Some(id) || self.account.as_ref().is_some_and(|a| &a.id == id)
    }
}

/// Asks a person through the confirmation boundary before a previewed mailbox change runs.
/// The repository then recomputes the plan and requires this exact receipt.
pub(super) fn mailbox_consent(
    state: &AppState,
    account: &AccountId,
    operation: &str,
    receipt: &str,
) -> Result<(), AcquisitionError> {
    let plan = crate::confirmation::Plan {
        actions: vec![crate::confirmation::ExactAction::MailboxChange {
            account: account.as_str().into(),
            operation: operation.into(),
            plan_receipt: receipt.into(),
        }],
        exact_receipt: receipt.into(),
    };
    let mut boundary = state.accounts.confirmations.lock().expect("confirmations");
    let (handle, _) = boundary
        .offer(plan.clone())
        .map_err(|_| AcquisitionError::InvalidInput)?;
    boundary
        .confirm(&handle, &plan, || Ok(plan.clone()))
        .map(|_| ())
        .map_err(|_| AcquisitionError::InvalidInput)
}

/// Approvals in local web mode for everything that contacts someone. The page gives the
/// other ones there.
pub(super) struct Outside {
    pub(super) offered: Mutex<Boundary>,
    /// macOS shows one dialog at a time.
    pub(super) dialog: Mutex<Box<dyn Dialog>>,
}
impl Outside {
    fn of(source: &AccountSource) -> Option<Self> {
        let local_web = matches!(source, AccountSource::Vault { .. });
        local_web.then(|| Self {
            offered: Mutex::new(Boundary::dialog()),
            dialog: Mutex::new(Box::new(SystemDialog::new())),
        })
    }
}
fn boundary(source: &AccountSource) -> Boundary {
    match source {
        AccountSource::Synthetic { .. } => Boundary::synthetic(),
        AccountSource::Vault { .. } => Boundary::browser(),
        _ => Boundary::native(),
    }
}

impl AccountController {
    pub fn new(synthetic: bool) -> Self {
        let mut installed_ledger = None;
        let source = if synthetic {
            let directory = tempfile::tempdir().expect("synthetic account directory");
            AccountSource::Synthetic {
                accounts: Arc::new(acquisition::synthetic::accounts(directory.path())),
                mailboxes: directory.path().join("mailboxes"),
                _directory: directory,
            }
        } else {
            match local::installed() {
                Ok(Some(local::Services { accounts, ledger })) => {
                    installed_ledger = Some(ledger);
                    AccountSource::Installed { accounts }
                }
                Ok(None) => AccountSource::Os,
                Err(_) => AccountSource::Unavailable,
            }
        };
        let ledger = match &source {
            AccountSource::Synthetic { mailboxes, .. } => {
                std::fs::create_dir_all(mailboxes).expect("synthetic mailbox directory");
                Some(
                    crate::ledger::InstalledLedger::install(mailboxes.join("ledger"))
                        .expect("synthetic private ledger"),
                )
            }
            _ => installed_ledger,
        };
        Self::assemble(source, ledger)
    }

    pub(super) fn assemble(
        source: AccountSource,
        ledger: Option<crate::ledger::InstalledLedger>,
    ) -> Self {
        let (events, _) = tokio::sync::watch::channel(1u64);
        Self {
            #[cfg(test)]
            assistant_cli: None,
            confirmations: Mutex::new(boundary(&source)),
            outside: Outside::of(&source),
            subscriptions: Default::default(),
            writes: crate::send::wiring::Endpoints::Real,
            safety: Mutex::new(SafetyState::default()),
            events,
            #[cfg(test)]
            repository_accesses: std::sync::atomic::AtomicUsize::new(0),
            installed_ledger: ledger,
            source,
            job: Mutex::new(None),
            operation: Mutex::new(()),
            admission: Mutex::new(()),
            worker: Mutex::new(None),
        }
    }

    /// Offers `plan` for confirmation. A `summary` says that it contacts someone.
    pub(super) fn offer(
        &self,
        plan: Plan,
        summary: Option<Summary>,
    ) -> Result<(String, Request), String> {
        let boundary = self.confirmations_for(summary.is_some());
        // Only the macOS dialog shows the summary.
        let summary = summary.filter(|_| self.outside.is_some());
        let mut boundary = boundary.lock().expect("confirmations");
        boundary.offer_with(plan, summary)
    }
    /// The boundary that holds the offered plans, by whether they contact someone.
    pub(super) fn confirmations_for(&self, contacts: bool) -> &Mutex<Boundary> {
        match &self.outside {
            Some(outside) if contacts => &outside.offered,
            _ => &self.confirmations,
        }
    }
    /// Drops every open request, because a recovery replaced what they were about.
    pub(super) fn reset_confirmations(&self) {
        *self.confirmations.lock().expect("confirmations") = boundary(&self.source);
        if let Some(outside) = &self.outside {
            *outside.offered.lock().expect("confirmations") = Boundary::dialog();
        }
    }
    /// Asks in the macOS dialog when the request `handle` needs it. The dialog can stay
    /// open for minutes, so the caller holds no lock and rebuilds its plan afterwards.
    pub(super) fn ask_outside(&self, handle: &str) -> Result<(), String> {
        let Some(outside) = &self.outside else {
            return Ok(());
        };
        let offered = || outside.offered.lock().expect("confirmations");
        // A request without a question does not wait for another one's dialog.
        if offered().question(handle).is_none() {
            return Ok(());
        }
        let dialog = outside.dialog.lock().expect("approval dialog");
        let Some((summary, patience)) = offered().question(handle) else {
            return Ok(());
        };
        let answer = dialog.ask(&summary, patience);
        offered().answered(handle, answer)
    }

    pub(super) fn repository(&self) -> Result<Arc<Accounts>, AcquisitionError> {
        self.enforce_timeouts();
        #[cfg(test)]
        self.repository_accesses
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        match &self.source {
            AccountSource::Unavailable => Err(AcquisitionError::Storage),
            AccountSource::Os => Ok(Arc::new(Accounts::new(
                AccountPaths::per_user()?,
                Arc::new(OsCredentials),
            ))),
            AccountSource::Installed { accounts } | AccountSource::Synthetic { accounts, .. } => {
                Ok(accounts.clone())
            }
            AccountSource::Vault { accounts, vault } if vault.unlocked() => Ok(accounts.clone()),
            AccountSource::Vault { .. } => Err(AcquisitionError::VaultLocked),
        }
    }

    /// The installed ledger, refused while the vault is locked like every account route.
    pub(super) fn ledger(
        &self,
    ) -> Result<Option<&crate::ledger::InstalledLedger>, AcquisitionError> {
        if self.vault_locked() {
            return Err(AcquisitionError::VaultLocked);
        }
        Ok(self.installed_ledger.as_ref())
    }

    pub(super) fn vault(&self) -> Option<&Arc<Vault>> {
        match &self.source {
            AccountSource::Vault { vault, .. } => Some(vault),
            _ => None,
        }
    }

    pub(super) fn job_snapshot(&self) -> Option<Job> {
        self.job.lock().expect("account job").clone()
    }

    #[cfg(test)]
    pub(super) fn is_job_none(&self) -> bool {
        self.job.lock().expect("account job").is_none()
    }

    pub(super) fn job_running(&self) -> bool {
        self.job
            .lock()
            .expect("account job")
            .as_ref()
            .is_some_and(|j| j.progress.state == ScanState::Running)
    }

    pub(super) fn sieve_job_status(&self, account: &AccountId) -> (bool, Option<AcquisitionError>) {
        let job = self.job.lock().expect("account job");
        let matching = job.as_ref().filter(
            |j| matches!(&j.kind, JobKind::SieveProbe(id) | JobKind::Sieve(id) if id == account),
        );
        (
            matching.is_some_and(|j| j.progress.state == ScanState::Running),
            matching.and_then(|j| j.error),
        )
    }

    pub(super) fn update_job(&self, mutate: impl FnOnce(&mut Job)) {
        let mut updated = false;
        {
            let mut job = self.job.lock().expect("account job");
            if let Some(current) = job.as_mut() {
                mutate(current);
                updated = true;
            }
        }
        if updated {
            self.notify_change();
        }
    }

    pub(super) fn update_job_if(
        &self,
        predicate: impl FnOnce(&Job) -> bool,
        mutate: impl FnOnce(&mut Job),
    ) -> bool {
        let updated = {
            let mut job = self.job.lock().expect("account job");
            if let Some(current) = job.as_mut().filter(|j| predicate(j)) {
                mutate(current);
                true
            } else {
                false
            }
        };
        if updated {
            self.notify_change();
        }
        updated
    }

    pub(super) fn cancel_job(&self) {
        let cancelled = {
            let job = self.job.lock().expect("account job");
            if let Some(current) = job.as_ref() {
                current.cancel.cancel();
                true
            } else {
                false
            }
        };
        if cancelled {
            self.notify_change();
        }
    }

    pub(super) fn cancel_job_if(&self, predicate: impl FnOnce(&Job) -> bool) -> bool {
        let cancelled = {
            let job = self.job.lock().expect("account job");
            if let Some(current) = job.as_ref().filter(|j| predicate(j)) {
                current.cancel.cancel();
                true
            } else {
                false
            }
        };
        if cancelled {
            self.notify_change();
        }
        cancelled
    }

    pub(super) fn cancel_active_write_jobs(&self) -> bool {
        self.cancel_job_if(|j| j.progress.state == ScanState::Running && j.kind.is_provider_write())
    }

    pub(super) fn cancel_and_join(
        &self,
        _admission: &std::sync::MutexGuard<'_, ()>,
        predicate: impl FnOnce(&Job) -> bool,
        before_join: impl FnOnce(bool),
    ) -> Result<bool, AcquisitionError> {
        let matching = self.cancel_job_if(predicate);
        before_join(matching);
        if matching {
            if let Some(worker) = self.worker.lock().expect("account worker").take() {
                worker.join().map_err(|_| AcquisitionError::Storage)?;
            }
        }
        Ok(matching)
    }

    pub(super) fn require_feature_installed(
        &self,
        installed: impl FnOnce(&Accounts) -> bool,
        denied_msg: &'static str,
    ) -> Result<(), Response> {
        if self.vault_live() {
            return Ok(());
        }
        if matches!(&self.source, AccountSource::Synthetic { accounts, .. } if installed(accounts))
        {
            return Ok(());
        }
        Err((StatusCode::FORBIDDEN, Json(json!({"error": denied_msg}))).into_response())
    }

    pub(super) fn require_feature_account(
        &self,
        allowed: impl FnOnce(&Accounts) -> bool,
        live_write_denied_msg: Option<&'static str>,
    ) -> Result<(), Response> {
        let is_vault = self.vault_live();
        if !is_vault
            && !matches!(&self.source, AccountSource::Synthetic { accounts, .. } if allowed(accounts))
        {
            return Err(failure(AcquisitionError::InvalidInput));
        }
        if let Some(msg) = live_write_denied_msg
            && is_vault
            && !self.live_writes()
        {
            return Err((StatusCode::FORBIDDEN, Json(json!({"error": msg}))).into_response());
        }
        Ok(())
    }

    pub(super) fn check_write_still_armed(
        state: &AppState,
        cancel: &Cancellation,
    ) -> Result<(), AcquisitionError> {
        if cancel.is_cancelled() {
            return Err(AcquisitionError::Cancelled);
        }
        if state.accounts.vault_live() && !state.accounts.live_writes() {
            cancel.cancel();
            return Err(AcquisitionError::Cancelled);
        }
        Ok(())
    }

    pub(super) fn spawn_account_job(
        state: Arc<AppState>,
        kind: JobKind,
        operation_admission: OperationAdmission,
        run: impl FnOnce(Arc<AppState>, Cancellation) -> Result<(), AcquisitionError> + Send + 'static,
    ) -> Result<bool, Response> {
        let admission = match state.accounts.admission.try_lock() {
            Ok(g) => g,
            Err(_) => return Err(failure(AcquisitionError::LifecyclePending)),
        };
        let operation = match operation_admission {
            OperationAdmission::RequireIdleNow => match state.accounts.operation.try_lock() {
                Ok(g) => Some(g),
                Err(_) => return Err(failure(AcquisitionError::LifecyclePending)),
            },
            OperationAdmission::WaitInWorker => None,
        };
        let cancel = match state.accounts.reserve(kind) {
            Ok(c) => c,
            Err(e) => return Err(failure(e)),
        };
        drop(operation);
        let worker = state.clone();
        let handle = std::thread::spawn(move || {
            let operation = worker.accounts.operation.lock().expect("account operation");
            let result = run(worker.clone(), cancel);
            drop(operation);
            worker.accounts.finish(result);
        });
        *state.accounts.worker.lock().expect("account worker") = Some(handle);
        drop(admission);
        Ok(true)
    }

    pub(super) async fn run_blocking_account_op(
        state: Arc<AppState>,
        wait_for_operation_when_idle: bool,
        work: impl FnOnce(&Arc<AppState>) -> Result<serde_json::Value, AcquisitionError>
        + Send
        + 'static,
    ) -> Response {
        match tokio::task::spawn_blocking(move || {
            let _admission = state.accounts.admission.lock().expect("account admission");
            let _operation = if wait_for_operation_when_idle {
                if state.accounts.job_running() {
                    return Err(AcquisitionError::LifecyclePending);
                }
                state.accounts.operation.lock().expect("account operation")
            } else {
                state
                    .accounts
                    .operation
                    .try_lock()
                    .map_err(|_| AcquisitionError::LifecyclePending)?
            };
            work(&state)
        })
        .await
        {
            Ok(Ok(value)) => Json(value).into_response(),
            Ok(Err(error)) => failure(error),
            Err(_) => failure(AcquisitionError::Storage),
        }
    }

    pub(super) fn clear_job(&self) {
        let cleared = {
            let mut job = self.job.lock().expect("account job");
            job.take().is_some()
        };
        if cleared {
            self.notify_change();
        }
    }

    pub(super) fn clear_job_if(&self, predicate: impl FnOnce(&Job) -> bool) -> bool {
        let cleared = {
            let mut job = self.job.lock().expect("account job");
            if job.as_ref().is_some_and(predicate) {
                *job = None;
                true
            } else {
                false
            }
        };
        if cleared {
            self.notify_change();
        }
        cleared
    }

    pub(in crate::server) fn touch_activity(&self) {
        let mut safety = self.safety.lock().expect("safety state");
        safety.last_activity = Instant::now();
    }

    fn pause_timers_for_job(&self) {
        let now = Instant::now();
        let mut safety = self.safety.lock().expect("safety state");
        if let Some(ArmedTimer::Running { deadline }) = safety.live_writes_timer {
            safety.live_writes_timer = Some(ArmedTimer::Paused {
                remaining: deadline.saturating_duration_since(now),
            });
        }
        safety.last_activity = now;
    }

    fn resume_timers_after_job(&self) {
        let now = Instant::now();
        let mut safety = self.safety.lock().expect("safety state");
        if let Some(ArmedTimer::Paused { remaining }) = safety.live_writes_timer {
            safety.live_writes_timer = Some(ArmedTimer::Running {
                deadline: now + remaining,
            });
        }
        safety.last_activity = now;
    }

    pub(in crate::server) fn enforce_timeouts(&self) {
        if self.job_running() {
            return;
        }
        let now = Instant::now();
        let mut changed = false;
        let mut should_lock_vault = false;
        {
            let mut safety = self.safety.lock().expect("safety state");
            if let Some(ArmedTimer::Running { deadline }) = safety.live_writes_timer {
                if now >= deadline {
                    safety.live_writes_timer = None;
                    safety.record_audit("disarmed", "Live writes auto-disarmed after timeout");
                    changed = true;
                }
            }
            if safety.vault_idle_timeout_secs > 0
                && self.vault().is_some_and(|vault| vault.unlocked())
                && now.saturating_duration_since(safety.last_activity)
                    >= Duration::from_secs(safety.vault_idle_timeout_secs)
            {
                should_lock_vault = true;
            }
        }
        if should_lock_vault {
            if let Some(vault) = self.vault() {
                if vault.lock().is_ok() {
                    self.cancel_active_write_jobs();
                    let mut safety = self.safety.lock().expect("safety state");
                    safety.live_writes_timer = None;
                    safety.record_audit("locked", "Vault auto-locked after inactivity");
                    changed = true;
                }
            }
        }
        if changed {
            self.notify_change();
        }
    }

    pub(in crate::server) fn vault_locked(&self) -> bool {
        self.enforce_timeouts();
        self.vault().is_some_and(|vault| !vault.unlocked())
    }

    pub(in crate::server) fn live_writes(&self) -> bool {
        self.enforce_timeouts();
        self.safety
            .lock()
            .expect("safety state")
            .live_writes_timer
            .is_some()
    }

    /// The armed session a review belongs to, or `None` while live writes are off.
    /// Turning live writes on always starts another one.
    pub(super) fn armed_session(&self) -> Option<u64> {
        self.enforce_timeouts();
        let safety = self.safety.lock().expect("safety state");
        safety
            .live_writes_timer
            .is_some()
            .then_some(safety.armed_sessions)
    }

    pub(super) fn set_live_writes(&self, enabled: bool) {
        self.arm_live_writes(enabled, None);
    }

    fn new_armed_timer(timeout_secs: u64, job_running: bool, now: Instant) -> ArmedTimer {
        if timeout_secs == 0 {
            ArmedTimer::Untimed
        } else if job_running {
            ArmedTimer::Paused {
                remaining: Duration::from_secs(timeout_secs),
            }
        } else {
            ArmedTimer::Running {
                deadline: now + Duration::from_secs(timeout_secs),
            }
        }
    }

    pub(super) fn arm_live_writes(&self, enabled: bool, timeout_secs: Option<u64>) {
        let running = self.job_running();
        let now = Instant::now();
        {
            let mut safety = self.safety.lock().expect("safety state");
            let was_armed = safety.live_writes_timer.is_some();
            if let Some(secs) = timeout_secs {
                safety.live_writes_timeout_secs = secs;
            }
            safety.live_writes_timer = if enabled {
                Some(Self::new_armed_timer(
                    safety.live_writes_timeout_secs,
                    running,
                    now,
                ))
            } else {
                None
            };
            if enabled {
                safety.armed_sessions += 1;
                let summary = if safety.live_writes_timeout_secs == 0 {
                    "Live writes armed (until locked or quit)".to_owned()
                } else {
                    format!(
                        "Live writes armed ({}m auto-disarm)",
                        (safety.live_writes_timeout_secs / 60).max(1)
                    )
                };
                safety.record_audit("armed", summary);
            } else if was_armed {
                safety.record_audit("disarmed", "Returned to read-only mode");
            }
            safety.last_activity = now;
        }
        if !enabled {
            self.cancel_active_write_jobs();
        }
        self.notify_change();
    }

    pub(super) fn safety_audit_events(&self) -> Vec<SafetyAuditEvent> {
        self.safety
            .lock()
            .expect("safety state")
            .audit_events
            .clone()
    }

    pub(super) fn set_safety_timeouts(
        &self,
        live_writes_timeout_secs: Option<u64>,
        vault_idle_timeout_secs: Option<u64>,
    ) {
        let running = self.job_running();
        let now = Instant::now();
        {
            let mut safety = self.safety.lock().expect("safety state");
            if let Some(secs) = live_writes_timeout_secs {
                safety.live_writes_timeout_secs = secs;
                if safety.live_writes_timer.is_some() {
                    safety.live_writes_timer = Some(Self::new_armed_timer(secs, running, now));
                }
            }
            if let Some(secs) = vault_idle_timeout_secs {
                safety.vault_idle_timeout_secs = secs;
            }
            safety.last_activity = now;
        }
        self.notify_change();
    }

    pub(super) fn safety_snapshot(&self) -> SafetySnapshot {
        self.enforce_timeouts();
        let now = Instant::now();
        let vault_unlocked = self.vault().is_some_and(|v| v.unlocked());
        let safety = self.safety.lock().expect("safety state");
        let live_writes_expires_in_secs = match safety.live_writes_timer {
            Some(ArmedTimer::Running { deadline }) => {
                Some(deadline.saturating_duration_since(now).as_secs())
            }
            Some(ArmedTimer::Paused { remaining }) => Some(remaining.as_secs()),
            Some(ArmedTimer::Untimed) | None => None,
        };
        let vault_locks_in_secs = if vault_unlocked && safety.vault_idle_timeout_secs > 0 {
            let elapsed = now
                .saturating_duration_since(safety.last_activity)
                .as_secs();
            Some(safety.vault_idle_timeout_secs.saturating_sub(elapsed))
        } else {
            None
        };
        SafetySnapshot {
            live_writes: safety.live_writes_timer.is_some(),
            live_writes_expires_in_secs,
            live_writes_timeout_secs: safety.live_writes_timeout_secs,
            vault_idle_timeout_secs: safety.vault_idle_timeout_secs,
            vault_locks_in_secs,
        }
    }

    pub(super) fn notify_change(&self) {
        self.events.send_modify(|seq| *seq = seq.wrapping_add(1));
    }

    pub(super) fn subscribe_events(&self) -> tokio::sync::watch::Receiver<u64> {
        self.events.subscribe()
    }

    pub(super) fn event_seq(&self) -> u64 {
        *self.events.borrow()
    }

    #[cfg(test)]
    pub(super) fn rewind_safety_timers_for_test(&self, secs: u64) {
        let mut safety = self.safety.lock().expect("safety state");
        let delta = Duration::from_secs(secs);
        if let Some(ArmedTimer::Running { deadline }) = safety.live_writes_timer {
            safety.live_writes_timer = Some(ArmedTimer::Running {
                deadline: deadline.checked_sub(delta).unwrap_or(deadline),
            });
        }
        safety.last_activity = safety
            .last_activity
            .checked_sub(delta)
            .unwrap_or(safety.last_activity);
    }

    pub(super) fn vault_live(&self) -> bool {
        matches!(self.source, AccountSource::Vault { .. })
    }

    pub(super) fn synthetic(&self) -> bool {
        matches!(self.source, AccountSource::Synthetic { .. })
    }

    pub(super) fn local_bookkeeping(&self) -> bool {
        self.installed_ledger.is_some()
            && matches!(
                self.source,
                AccountSource::Installed { .. }
                    | AccountSource::Synthetic { .. }
                    | AccountSource::Vault { .. }
            )
    }

    pub(super) fn reserve(&self, kind: JobKind) -> Result<Cancellation, AcquisitionError> {
        let cancel = {
            let mut job = self.job.lock().expect("account job");
            if job
                .as_ref()
                .is_some_and(|j| j.progress.state == ScanState::Running)
            {
                return Err(AcquisitionError::InvalidInput);
            }
            let cancel = Cancellation::default();
            let next = Job {
                operation: kind.operation_name(),
                kind,
                account: None,
                progress: ScanProgress {
                    state: ScanState::Running,
                    saved: 0,
                    folders: 0,
                },
                error: None,
                cancel: cancel.clone(),
            };
            *job = Some(next);
            cancel
        };
        self.pause_timers_for_job();
        self.notify_change();
        Ok(cancel)
    }

    pub(super) fn finish(&self, result: Result<(), AcquisitionError>) {
        {
            let mut current = self.job.lock().expect("account job");
            let job = current.as_mut().expect("reserved account job");
            match result {
                Ok(()) => job.progress.state = ScanState::Complete,
                Err(error) => {
                    let error = if job.cancel.is_cancelled()
                        && matches!(
                            error,
                            AcquisitionError::Protocol
                                | AcquisitionError::Tls
                                | AcquisitionError::Authentication
                        ) {
                        AcquisitionError::Cancelled
                    } else {
                        error
                    };
                    job.progress.state = if error == AcquisitionError::Cancelled {
                        ScanState::Cancelled
                    } else {
                        ScanState::Failed
                    };
                    job.error = Some(error);
                }
            }
        }
        self.resume_timers_after_job();
        self.notify_change();
    }
}

pub(super) fn valid_timeout_secs(secs: u64) -> bool {
    secs == 0 || (MIN_TIMEOUT_SECS..=MAX_TIMEOUT_SECS).contains(&secs)
}

pub(super) fn failure(error: AcquisitionError) -> Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({"error": error.to_string(), "code": error.code()})),
    )
        .into_response()
}

pub(super) fn input<T>(value: Result<Json<T>, JsonRejection>) -> Result<T, Response> {
    match value {
        Ok(Json(value)) => Ok(value),
        Err(error) if error.status() == StatusCode::PAYLOAD_TOO_LARGE => Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(json!({"error":"Account request exceeds the body limit"})),
        )
            .into_response()),
        Err(_) => Err(failure(AcquisitionError::InvalidInput)),
    }
}
