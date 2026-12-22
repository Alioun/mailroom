//! The real adapters' side of unsubscribe: the native one-click POST, SMTP
//! submission of local unsubscribe mail and the mail-app `mailto:` handoff.
//! The route reaches them only with a `policy::WritePermit`, which
//! `policy::authorize` still denies.
use super::{safety::Mail, *};

fn approved(state: &AccountState, id: &str, method: Method) -> Result<Action, String> {
    state
        .unsubscribe
        .untouched(id, method)
        .cloned()
        .ok_or_else(|| "No recorded intent for this action".into())
}

/// Posts a confirmed one-click intent once to `raw`, which must be the exact
/// previewed URI. Records the status and host only. The caller saved the
/// intent before and saves the result after.
pub(crate) fn post_one_click(
    state: &mut AccountState,
    id: &str,
    raw: &str,
    network: &dyn one_click::Network,
    tls: &native_tls::TlsConnector,
    timeout: std::time::Duration,
) -> Result<(), String> {
    let action = approved(state, id, Method::OneClick)?;
    if digest(raw.as_bytes()) != action.payload_digest {
        return Err("Exact payload changed".into());
    }
    let (host, outcome) = one_click::post(raw, network, tls, timeout);
    if host != action.host {
        return Err("Exact payload changed".into());
    }
    let (source, step) = match outcome {
        one_click::Outcome::Status { code } => (Source::ListOperator, Step::Answered { code }),
        one_click::Outcome::NotSent { .. } => (Source::Mailroom, Step::NotSent),
        one_click::Outcome::Uncertain { .. } => (Source::Mailroom, Step::NoReply),
    };
    state.unsubscribe.append(id, Event::now(source, step))
}

/// Submits a confirmed local unsubscribe message once from the receiving
/// address: exactly the bytes the preview built from the `mailto:` link at the
/// review time `as_of`, whose SHA-256 the confirmation named.
#[allow(clippy::too_many_arguments)]
pub(crate) fn submit_local_mail(
    state: &mut AccountState,
    id: &str,
    raw_mailto: &str,
    recipient: &str,
    as_of: i64,
    server: &crate::send::smtp::Server,
    login: &crate::send::smtp::Login<'_>,
    timeouts: crate::send::smtp::Timeouts,
) -> Result<(), String> {
    use crate::send::smtp::{Outcome, submit};
    let action = approved(state, id, Method::LocalMail)?;
    let mail = Mail::parse(raw_mailto, recipient)?;
    let message = mail.message(as_of).ok_or("Message framing")?;
    if digest(&message) != action.payload_digest {
        return Err("Exact payload changed".into());
    }
    let outcome = submit(server, login, &mail.from, &mail.to, &message, timeouts);
    let source = match outcome {
        Outcome::Accepted { .. }
        | Outcome::Rejected { .. }
        | Outcome::NotSent { code: Some(_), .. } => Source::Provider,
        Outcome::NotSent { code: None, .. } | Outcome::Uncertain { .. } => Source::Mailroom,
    };
    state
        .unsubscribe
        .append(id, Event::now(source, Step::MailReply { outcome }))
}

/// Opens a new message in Mail with the confirmed fields of the exact `mailto:`
/// link, from the receiving address. The action records the handoff only;
/// whether the person sent it stays unknown.
pub(crate) fn hand_off_mailto(
    state: &mut AccountState,
    id: &str,
    raw_mailto: &str,
    recipient: &str,
    launcher: &dyn crate::send::handoff::Launcher,
) -> Result<(), String> {
    let action = approved(state, id, Method::MailAppPreparation)?;
    let mail = Mail::parse(raw_mailto, recipient)?;
    let host = mail.to.rsplit_once('@').map(|(_, h)| h.to_owned());
    if mail.digest() != action.payload_digest || host != action.host {
        return Err("Exact payload changed".into());
    }
    let request = crate::send::handoff::Request::ComposeInMail {
        to: mail.to,
        from: mail.from,
        subject: mail.subject,
        body: mail.body,
    };
    if launcher.launch(&request).is_ok() {
        let opened = Event::now(Source::Mailroom, Step::DraftOpened);
        state.unsubscribe.append(id, opened)?;
    }
    Ok(())
}
