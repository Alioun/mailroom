//! Lets approved filing rules reach the provider. Rules go through the ManageSieve
//! transaction and folders through folder provisioning, which keep the backup, the
//! readback and the journal. This file only says when, and what came back.
use super::{subscription_run::Call, *};
use crate::{
    acquisition::sieve_transaction::{Previewed, Request},
    census::{AccountState, EncryptedStore, folder_provisioning, sieve_transaction::Status},
    ledger::file::LockedLedger,
    rules::composition::Refusal,
    unsubscribe::{
        Reason,
        filing::{self, Access, FilingPlan, FolderOutcome, Outcome},
    },
};

/// Whether filing in this account changes only made-up state. A made-up Gmail
/// account shows the steps for the user instead, as a real one does.
pub(super) fn contacts_nothing(state: &AppState, account: &Account) -> bool {
    super::subscription_review::made_up(state) && account.provider == Provider::MailboxOrg
}
/// How rules get to the provider of `account`, as things are now.
pub(super) fn access(
    state: &AppState,
    repo: &Accounts,
    account: &Account,
    store: &EncryptedStore,
    saved: &AccountState,
) -> Access {
    if contacts_nothing(state, account) {
        return Access::MadeUp;
    }
    let mailroom = account.provider == Provider::MailboxOrg
        && super::subscription_setup::can_set_up(state)
        && repo.sieve_write_installed()
        && repo.sieve_write_account(&account.id);
    if !mailroom {
        return Access::User;
    }
    let context = repo.sieve_context(account, store).ok();
    Access::Mailroom {
        rules_current: (saved.sieve).current(context.as_ref(), store.recovery_pending()),
        live_writes: permitted(state, false).is_ok(),
    }
}
/// Whether Mailroom may change a rule right now, and create a folder with it.
pub(super) fn permitted(state: &AppState, folder: bool) -> Result<(), Reason> {
    super::subscription_review::tried(state)?;
    let writes = &state.accounts.writes;
    let permit = |operation| {
        (writes.permit_with_mode(operation, state.accounts.live_writes()))
            .map(|_| ())
            .map_err(|_| Reason::LiveWritesOff)
    };
    permit(Operation::ActivateRules)?;
    if folder {
        permit(Operation::CreateFolder)?;
    }
    Ok(())
}

fn reason(error: &AcquisitionError) -> Reason {
    match error {
        AcquisitionError::Authentication
        | AcquisitionError::Credentials
        | AcquisitionError::CredentialMissing => Reason::SignInFailed,
        AcquisitionError::Protocol | AcquisitionError::Tls => Reason::ServerUnreachable,
        _ => Reason::Unavailable,
    }
}

/// Changes the provider as `plan` says. An error means that its rule certainly
/// stayed as it was. The caller saved the approval before and saves the result after.
/// `stopped` says whether the user stopped the batch meanwhile. `session` is the armed
/// session that the batch belongs to.
pub(super) fn carry_out(
    state: &AppState,
    repo: &Accounts,
    account: &Account,
    store: &EncryptedStore,
    saved: &mut AccountState,
    guard: Option<&LockedLedger<'_>>,
    entry: &str,
    plan: &FilingPlan,
    session: Option<u64>,
    stopped: impl Fn() -> bool,
) -> Result<(), Reason> {
    let now = super::subscription_run::now();
    if contacts_nothing(state, account) {
        let first = plan.installed.is_none();
        if let Some(rule) = &plan.rule
            && first
            && acquisition::synthetic::trial::loses_answer(rule)
        {
            filing::begin(saved, entry, plan, now);
            return filing::finish(saved, entry, Outcome::NoAnswer, now)
                .map_err(|_| Reason::Unavailable);
        }
        filing::make_up(saved, plan, now);
        if let Some(rule) = plan.rule.as_ref().filter(|_| plan.create_folder) {
            let created = Some((rule.folder.as_str(), FolderOutcome::Created));
            filing::note_folder(saved, entry, created, now);
        }
        let outcome = match plan.rule {
            Some(_) => Outcome::Active,
            None => Outcome::Stopped,
        };
        return filing::finish(saved, entry, outcome, now).map_err(|_| Reason::Unavailable);
    }
    // Both checks run again right before every change at the provider.
    let fresh = |call: Call| {
        move |s: &AccountState| {
            ledger_fresh(s, guard)?;
            super::subscription_run::allowed(state, session, call)
                .map_err(|_| "Live writes are off, or they were meanwhile".to_owned())
        }
    };
    let failed = |error: &AcquisitionError| {
        let same = super::subscription_run::same_session(state, session);
        same.err().unwrap_or_else(|| reason(error))
    };
    if let Some(rule) = &plan.rule {
        let cancel = Cancellation::default();
        let tried = saved.folder_provisioning.history.len();
        // Folder creation saves this together with its own journal, so a crash or a
        // lost reply leaves the question open and not the folder unmentioned.
        if plan.create_folder {
            let asked = Some((rule.folder.as_str(), FolderOutcome::NoAnswer));
            filing::note_folder(saved, entry, asked, now);
        }
        let there = repo.filing_folder(
            account,
            store,
            saved,
            &rule.folder,
            plan.create_folder,
            cancel,
            fresh(Call::Folder),
        );
        let attempt = saved.folder_provisioning.history.get(tried);
        let refused = attempt.is_some_and(|op| op.status == folder_provisioning::Status::Refused);
        let result = attempt.map(|op| (rule.folder.as_str(), folder_outcome(op)));
        filing::note_folder(saved, entry, result, super::subscription_run::now());
        let there = there.map_err(|e| {
            if refused {
                Reason::Unavailable
            } else {
                failed(&e)
            }
        })?;
        if !there {
            return Err(Reason::Changed);
        }
        // The folder can take a while. It stays, and nothing files into it.
        if stopped() {
            return Err(Reason::Cancelled);
        }
        super::subscription_run::same_session(state, session)?;
    }
    filing::begin(saved, entry, plan, now);
    if store.save_state(saved).is_err() {
        filing::not_begun(saved, &plan.id);
        return Err(Reason::NotSaved);
    }
    // The rule already runs, and only its folder was missing. Reading it back is enough.
    if plan.rule.is_some() && plan.installed == plan.rule {
        let read = repo.read_sieve(account, store, saved, Cancellation::default());
        return read.map_err(|error| {
            filing::not_begun(saved, &plan.id);
            reason(&error)
        });
    }
    let change = plan.change();
    let request = || Request::Filing(&change);
    let cancel = Cancellation::default;
    let before = saved.sieve_transactions.history.len();
    let review = repo.transaction_review(account, store, saved, request(), cancel());
    let error = match review {
        Ok(Previewed::Ready(_)) if stopped() => Reason::Cancelled,
        Ok(Previewed::Ready(preview)) => {
            let receipt = &preview.receipt;
            // Also right before the upload, after the last read of the provider.
            let fresh = |s: &AccountState| {
                if stopped() {
                    return Err("The user stopped the batch".to_owned());
                }
                fresh(Call::Rule)(s)
            };
            let done = repo.transaction_confirm(
                account,
                store,
                saved,
                request(),
                receipt,
                cancel(),
                fresh,
            );
            match done {
                // The transaction read the active rule back and closed the action.
                Ok(()) => return Ok(()),
                Err(_) if stopped() => Reason::Cancelled,
                Err(error) => failed(&error),
            }
        }
        Ok(Previewed::Refused { refusal, .. }) => match refusal {
            Refusal::FilingEdited { .. } | Refusal::ExistingRulesChanged { .. } => Reason::Changed,
            _ => Reason::Unavailable,
        },
        Err(error) => reason(&error),
    };
    let tried = saved.sieve_transactions.history.get(before);
    if tried.is_some_and(|t| !t.steps.is_empty() && t.status != Status::Refused) {
        return filing::finish(saved, entry, Outcome::NoAnswer, now)
            .map_err(|_| Reason::Unavailable);
    }
    filing::not_begun(saved, &plan.id);
    match saved.sieve_transactions.history.get(before) {
        // The provider answered, so its other rules can still change.
        Some(t) if t.status == Status::Refused => Err(Reason::Unavailable),
        _ => Err(error),
    }
}

/// What one attempt to create a folder came to.
fn folder_outcome(op: &folder_provisioning::Operation) -> FolderOutcome {
    use folder_provisioning::{Outcome::Observed, Status::*};
    let between = op.steps.last().is_none_or(|s| s.outcome == Observed);
    match op.status {
        Complete => FolderOutcome::Created,
        Refused | Stopped => FolderOutcome::NotCreated,
        // It ended before Mailroom asked for the next folder.
        Conflict if between => FolderOutcome::NotCreated,
        _ => FolderOutcome::NoAnswer,
    }
}

/// Reads the provider's rules again and compares every filing rule with them. A
/// change without an answer gets its result here. Nothing is changed or repeated.
pub(super) fn check(
    repo: &Accounts,
    account: &Account,
    store: &EncryptedStore,
    saved: &mut AccountState,
) -> Result<(), AcquisitionError> {
    let open: Vec<_> = (saved.sieve_transactions.history.iter())
        .filter(|t| t.status == Status::Uncertain)
        .map(|t| t.id.clone())
        .collect();
    // The rules are read even when an earlier change stays open, so a failed check
    // shows on every rule.
    let mut settled = Ok(());
    for id in open {
        settled = settled.and(repo.transaction_reconcile(
            account,
            store,
            saved,
            &id,
            Cancellation::default(),
        ));
    }
    let open: Vec<_> = (saved.folder_provisioning.history.iter())
        .filter(|op| {
            use folder_provisioning::Status::*;
            matches!(op.status, Uncertain | Stopped | Refused)
        })
        .map(|op| op.id.clone())
        .collect();
    for id in open {
        settled =
            settled.and(repo.folder_reconcile(account, store, saved, &id, Cancellation::default()));
    }
    for name in filing::unclear_folders(saved) {
        let cancel = Cancellation::default();
        let there = repo.filing_folder(account, store, saved, &name, false, cancel, |_| Ok(()));
        settled = settled.and(there.map(|there| {
            filing::settle_folder(saved, &name, there, super::subscription_run::now());
        }));
    }
    settled.and(repo.read_sieve(account, store, saved, Cancellation::default()))
}
