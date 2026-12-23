//! What each account's subscription actions need: the state shown in account
//! settings, the alias provider connection and the sending test.
use super::subscription_review::made_up;
use super::*;
use crate::{
    census::{AccountState, EncryptedStore},
    confirmation::{ExactAction, Plan},
    send::smtp,
    unsubscribe::{
        Mail,
        setup::{self, Access, FailedCheck, Listing, ReadFailure},
    },
};

/// How long after its preview a sending test may still be sent.
const PREVIEW_SECONDS: i64 = 15 * 60;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Open,
    /// Reads the forwarding records with `key` and keeps it when that works.
    ConnectAliasProvider {
        key: SecretValue,
    },
    CheckAliasProvider,
    DisconnectAliasProvider,
    PreviewTest {
        alias: String,
    },
    SendTest {
        alias: String,
        code: String,
        at: i64,
        receipt: String,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::server) struct Request {
    account: AccountId,
    command: Action,
}
/// A refusal with a fixed code the workbench words itself.
#[derive(Debug)]
pub(super) struct Refusal(&'static str, String);
impl From<String> for Refusal {
    fn from(error: String) -> Self {
        let code = crate::confirmation::refusal_code(&error).unwrap_or("setup_refused");
        Self(code, error)
    }
}
impl From<AcquisitionError> for Refusal {
    fn from(error: AcquisitionError) -> Self {
        error.to_string().into()
    }
}
impl From<crate::census::CensusError> for Refusal {
    fn from(error: crate::census::CensusError) -> Self {
        AcquisitionError::from(error).into()
    }
}

fn view(
    state: &AppState,
    repo: &Accounts,
    store: &EncryptedStore,
    account: &Account,
    saved: &AccountState,
    test: Option<&'static str>,
) -> serde_json::Value {
    let context = repo.sieve_context(account, store).ok();
    let access = Access {
        connection: account.connection,
        one_click: made_up(state) || state.accounts.writes.authserv(account.provider).is_some(),
        rules_current: super::subscription_filing::contacts_nothing(state, account)
            || saved
                .sieve
                .current(context.as_ref(), store.recovery_pending()),
        writable: can_set_up(state),
    };
    json!({
        "account": account.id,
        "setup": setup::view(saved, account.provider, access),
        "test": test,
    })
}
fn permit(state: &AppState) -> Result<policy::WritePermit, &'static str> {
    state
        .accounts
        .writes
        .permit_with_mode(Operation::SendMessage, state.accounts.live_writes())
}
/// Whether Mailroom may do more for the accounts of this setup than read them.
/// Reading an alias provider follows the rule for reading a mailbox.
pub(super) fn can_set_up(state: &AppState) -> bool {
    (state.accounts.synthetic() || state.accounts.vault_live())
        && policy::authorize(Operation::Connect).allowed
}
/// Where every alias forwards now. The made-up provider moves the shop's alias to
/// another mailbox after the first check, so the change can be seen. Its other
/// alias forwards to all made-up accounts, which can share a request there, and to a
/// mailbox that Mailroom does not know.
fn listing(
    state: &AppState,
    repo: &Accounts,
    account: &Account,
    saved: &AccountState,
    key: &SecretValue,
) -> Result<Listing, ReadFailure> {
    if !made_up(state) {
        return state
            .accounts
            .writes
            .alias_provider()
            .map_err(|_| ReadFailure::Unreachable)?
            .listing(key);
    }
    let mailbox = match account.login.as_str() {
        login if saved.setup.forwarding.is_empty() => login,
        SECOND_MAILBOX => FIRST_MAILBOX,
        _ => SECOND_MAILBOX,
    };
    let accounts = repo.list().map_err(|_| ReadFailure::Unreachable)?;
    let mut shared: Vec<String> = accounts.into_iter().map(|a| a.login).collect();
    shared.push("family@example.test".into());
    shared.sort();
    shared.dedup();
    Ok([
        ("shop@alias.example.test".into(), vec![mailbox.into()]),
        ("alias@home.example.test".into(), shared),
    ]
    .into())
}
/// Whether live writes have been on without a break since `session`, right now.
fn still_armed(state: &AppState, session: Option<u64>) -> bool {
    made_up(state) || (permit(state).is_ok() && state.accounts.armed_session() == session)
}
/// The plan the user confirms: one message with exactly these bytes, reviewed in
/// the armed `session`.
fn test_plan(
    account: &Account,
    store: &EncryptedStore,
    saved: &AccountState,
    (alias, code): (&str, &str),
    at: i64,
    session: Option<u64>,
) -> Result<(Mail, Plan), String> {
    let mail = setup::test_mail(saved, alias, code)?;
    let message = mail.message(at).ok_or("Message framing")?;
    let content_digest = crate::unsubscribe::digest(&message);
    let reviewed = (
        account.id.as_str(),
        &mail.from,
        &mail.to,
        &content_digest,
        session,
    );
    let payload = serde_json::to_vec(&reviewed).map_err(|_| "Review encoding")?;
    let plan = Plan {
        exact_receipt: store
            .keys()
            .binding_for(b"mailroom/sending-test/v1", &payload),
        actions: vec![ExactAction::SmtpSend {
            account: account.id.as_str().into(),
            operation: format!(
                "Send one test message with the subject {:?}",
                mail.subject.as_str()
            ),
            target: mail.to.clone(),
            sending_identity: mail.from.clone(),
            content_digest,
        }],
    };
    Ok((mail, plan))
}

pub(in crate::server) async fn handle(
    State(state): State<Arc<AppState>>,
    body: Result<Json<Request>, JsonRejection>,
) -> Response {
    let request = match input(body) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let forbidden =
        |reason: &str| (StatusCode::FORBIDDEN, Json(json!({"error": reason}))).into_response();
    // Both rules hold before any repository, credential or network access.
    let write = match &request.command {
        Action::ConnectAliasProvider { .. }
        | Action::CheckAliasProvider
        | Action::PreviewTest { .. }
            if !can_set_up(&state) =>
        {
            return forbidden("Protected account installation is unavailable");
        }
        Action::SendTest { .. } if !made_up(&state) => match permit(&state) {
            Ok(permit) => Some(permit),
            Err(reason) => return forbidden(reason),
        },
        _ => None,
    };
    let result = tokio::task::spawn_blocking(move || {
        if let Action::SendTest { receipt, .. } = &request.command {
            state.accounts.ask_outside(receipt)?;
        }
        let _operation = state.accounts.operation.lock().expect("account operation");
        if state.accounts.job_running() {
            return Err(Refusal("job_running", "Wait for census completion".into()));
        }
        let repo = state.accounts.repository()?;
        let account = repo.load(&request.account)?;
        let store = repo.store(&account)?;
        if store.recovery_pending() {
            return Err(Refusal(
                "recovery_pending",
                "Run a fresh scan after recovery first".into(),
            ));
        }
        let mut saved = store.load_state()?;
        // A stopped connect or disconnect may leave a key that no state names.
        // What cannot be deleted now is tried again the next time.
        let used = saved.setup.alias_provider.as_ref().map(|c| c.key);
        let _ = repo.delete_alias_keys_except(&account, used);
        let now = repo.now() as i64;
        // The made-up mailbox sends nothing, so live writes do not matter there.
        let session = if made_up(&state) {
            None
        } else {
            state.accounts.armed_session()
        };
        let mut test = None;
        match request.command {
            Action::Open => {}
            Action::ConnectAliasProvider { key } => {
                let listing = listing(&state, &repo, &account, &saved, &key).map_err(refused)?;
                // The old key stays until the saved state names the new one.
                let slot = repo.save_alias_key(&account, used, &key)?;
                saved.setup.alias_provider = None;
                setup::record_forwarding(&mut saved, &listing, slot, now);
                let kept = store.save_state(&mut saved);
                if let Ok(on_disk) = store.load_state() {
                    let used = on_disk.setup.alias_provider.map(|c| c.key);
                    let _ = repo.delete_alias_keys_except(&account, used);
                }
                kept?;
            }
            Action::CheckAliasProvider => {
                let slot = used.ok_or("No alias provider is connected".to_owned())?;
                let key = repo.alias_key(&account, slot);
                let found = match &key {
                    Ok(key) => listing(&state, &repo, &account, &saved, key),
                    // A restored account has its connection but no key.
                    Err(AcquisitionError::CredentialMissing) => Err(ReadFailure::KeyRefused),
                    Err(error) => return Err((*error).into()),
                };
                match (found, &mut saved.setup.alias_provider) {
                    (Ok(listing), _) => {
                        setup::record_forwarding(&mut saved, &listing, slot, now);
                    }
                    (Err(reason), Some(connection)) => {
                        connection.failed = Some(FailedCheck { at: now, reason });
                    }
                    (Err(_), None) => unreachable!("connected above"),
                }
                store.save_state(&mut saved)?;
            }
            Action::DisconnectAliasProvider => {
                // Saved first, so the state never names a key that is gone.
                saved.setup.alias_provider = None;
                store.save_state(&mut saved)?;
                repo.delete_alias_keys_except(&account, None)?;
            }
            Action::PreviewTest { alias } => {
                let code = setup::test_code();
                let (mail, plan) =
                    test_plan(&account, &store, &saved, (&alias, &code), now, session)?;
                let summary = crate::unsubscribe::approval::test_summary(&mail);
                let (handle, request) = state.accounts.offer(plan, Some(summary))?;
                return Ok(json!({
                    "alias": mail.from,
                    "to": mail.to,
                    "subject": mail.subject.as_str(),
                    "body": mail.body.as_str(),
                    "code": code,
                    "at": now,
                    "receipt": handle,
                    "confirmation": request,
                }));
            }
            Action::SendTest {
                alias,
                code,
                at,
                receipt,
            } => {
                if !(0..=PREVIEW_SECONDS).contains(&(now - at)) {
                    return Err(outdated());
                }
                let test_plan = |saved: &AccountState| {
                    test_plan(&account, &store, saved, (&alias, &code), at, session)
                };
                let (mail, plan) = test_plan(&saved)?;
                state
                    .accounts
                    .confirmations_for(true)
                    .lock()
                    .expect("confirmations")
                    .confirm(&receipt, &plan, || {
                        let latest = store.load_state().map_err(|_| "Revalidate account state")?;
                        test_plan(&latest).map(|(_, plan)| plan)
                    })?;
                let message = mail.message(at).ok_or("Message framing".to_owned())?;
                // Resolved before anything is saved, so a missing server leaves no open test.
                let server = write
                    .as_ref()
                    .map(|permit| state.accounts.writes.smtp(permit, account.provider))
                    .transpose()?;
                // The confirmation and the server lookup took time, so permission is asked
                // for once more.
                let armed = || still_armed(&state, session);
                save_test(&store, &mut saved, (account.provider, &mail, at), armed)?;
                let outcome = match &server {
                    Some(server) => smtp::submit(
                        server,
                        &repo.smtp_login(&account),
                        &mail.from,
                        &mail.to,
                        &message,
                        state.accounts.writes.timeouts(),
                        &|| still_armed(&state, session).then_some(()).ok_or(()),
                    )
                    .unwrap_or(smtp::Outcome::NotSent {
                        stage: smtp::Stage::Data,
                        code: None,
                    }),
                    None => smtp::Outcome::Accepted {
                        code: 250,
                        enhanced: None,
                    },
                };
                setup::note_test_answer(&mut saved, &mail.from, &outcome, repo.now() as i64);
                store.save_state(&mut saved)?;
                test = Some(match &outcome {
                    o if setup::refuses_sender(o) => "sender_refused",
                    smtp::Outcome::Accepted { .. } => "sent",
                    smtp::Outcome::Uncertain { .. } => "no_reply",
                    _ => "not_sent",
                });
            }
        }
        Ok(view(&state, &repo, &store, &account, &saved, test))
    })
    .await;
    match result {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(Refusal(code, error))) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"code": code, "error": error})),
        )
            .into_response(),
        Err(_) => failure(AcquisitionError::Storage),
    }
}
/// Saves that the test message is about to be sent. Saving takes time too, so
/// `armed` is asked before and after it. An earlier test stays as it was when
/// permission is gone.
pub(super) fn save_test(
    store: &EncryptedStore,
    saved: &mut AccountState,
    (provider, mail, at): (Provider, &Mail, i64),
    mut armed: impl FnMut() -> bool,
) -> Result<(), Refusal> {
    if !armed() {
        return Err(outdated());
    }
    let earlier = saved.setup.sending.clone();
    setup::begin_test(saved, provider, mail, at);
    store.save_state(saved)?;
    if !armed() {
        saved.setup.sending = earlier;
        store.save_state(saved)?;
        return Err(outdated());
    }
    Ok(())
}
/// Live writes were switched or too much time passed since the preview.
fn outdated() -> Refusal {
    Refusal(
        "preview_outdated",
        "The preview is out of date. Nothing was sent. Open it again".into(),
    )
}
/// Why a new key was not kept.
fn refused(reason: ReadFailure) -> Refusal {
    match reason {
        ReadFailure::KeyRefused => Refusal(
            "alias_key_refused",
            "The alias provider refused this API key. Nothing was saved".into(),
        ),
        ReadFailure::Unreachable => Refusal(
            "alias_provider_unreachable",
            "The alias provider gave no usable answer. Nothing was saved".into(),
        ),
    }
}
