//! Carries out an approved request: the one-click POST, the unsubscribe
//! message or the draft in Mail. A delivery reports what came back, and
//! `carry_out` adds it as an event. Neither ever repeats a request.
use super::{safety::Mail, *};
use crate::{
    acquisition::synthetic::trial,
    policy::WritePermit,
    send::{handoff, smtp, wiring::Endpoints},
};

/// Whether a request may still go out. The place that sends asks this last, when the
/// connection stands and nothing of the request is written.
pub(crate) type Go<'a> = &'a dyn Fn() -> Result<(), Reason>;

/// Where approved requests go. An error means that certainly nothing went out.
pub(crate) trait Delivery {
    /// Posts the one-click form to `uri` once.
    fn post(&self, uri: &str, go: Go<'_>) -> Result<one_click::Outcome, Reason>;
    /// Submits exactly `message` once, from `mail.from` to `mail.to`.
    fn submit(&self, mail: &Mail, message: &[u8], go: Go<'_>) -> Result<smtp::Outcome, Reason>;
    /// Opens a draft in Mail and sends nothing.
    fn open_draft(&self, draft: &handoff::Request) -> Result<(), String>;
}

/// The sender's server, the user's mail provider and Mail on this Mac.
pub(crate) struct Live<'a> {
    pub(super) one_click: Option<(
        &'a dyn one_click::Network,
        native_tls::TlsConnector,
        std::time::Duration,
    )>,
    pub(super) server: Option<smtp::Server>,
    pub(super) login: smtp::Login<'a>,
    pub(super) timeouts: smtp::Timeouts,
    pub(super) launcher: &'a dyn handoff::Launcher,
}
impl<'a> Live<'a> {
    /// Prepares the endpoint that `method` needs, before anything is sent.
    pub(crate) fn new(
        writes: &'a Endpoints,
        permit: &WritePermit,
        provider: Provider,
        login: smtp::Login<'a>,
        method: &Method,
    ) -> Result<Self, String> {
        Ok(Self {
            one_click: (*method == Method::OneClick)
                .then(|| writes.one_click(permit))
                .transpose()?,
            server: (*method == Method::LocalMail)
                .then(|| writes.smtp(permit, provider))
                .transpose()?,
            login,
            timeouts: writes.timeouts(),
            launcher: writes.launcher(permit)?,
        })
    }
}
impl Delivery for Live<'_> {
    fn post(&self, uri: &str, go: Go<'_>) -> Result<one_click::Outcome, Reason> {
        let (network, tls, timeout) = self.one_click.as_ref().ok_or(Reason::Unavailable)?;
        one_click::post(uri, *network, tls, *timeout, go)
    }
    fn submit(&self, mail: &Mail, message: &[u8], go: Go<'_>) -> Result<smtp::Outcome, Reason> {
        let server = self.server.as_ref().ok_or(Reason::Unavailable)?;
        smtp::submit(
            server,
            &self.login,
            &mail.from,
            &mail.to,
            message,
            self.timeouts,
            go,
        )
    }
    fn open_draft(&self, draft: &handoff::Request) -> Result<(), String> {
        self.launcher.launch(draft)
    }
}

/// Answers for the made-up mailbox. It contacts nothing and opens nothing.
pub(crate) struct Synthetic;
impl Delivery for Synthetic {
    fn post(&self, uri: &str, _: Go<'_>) -> Result<one_click::Outcome, Reason> {
        Ok(trial::answer(uri))
    }
    fn submit(&self, mail: &Mail, _: &[u8], _: Go<'_>) -> Result<smtp::Outcome, Reason> {
        Ok(trial::mail_answer(&mail.to))
    }
    fn open_draft(&self, _: &handoff::Request) -> Result<(), String> {
        Ok(())
    }
}

/// What an approved request sends.
pub(crate) enum Payload {
    Link(String),
    Message(Mail, zeroize::Zeroizing<Vec<u8>>),
    Draft(handoff::Request),
}

/// What the approved request `id` sends now. The link or message must still
/// match the approved digest, and nothing may have happened to the request yet.
pub(crate) fn payload(
    state: &AccountState,
    id: &str,
    plan: &ActionPlan,
    as_of: i64,
) -> Result<Payload, String> {
    const CHANGED: &str = "Exact payload changed";
    let approved = state
        .unsubscribe
        .untouched(id, plan.method.clone())
        .ok_or("No recorded intent for this action")?;
    let source = candidates::source(state, &plan.source).ok_or("Source changed")?;
    let uris = uris(&source.headers);
    let uri = |scheme: &str| uris.iter().find(|u| u.starts_with(scheme)).ok_or(CHANGED);
    if plan.method == Method::OneClick {
        let uri = uri("https://")?;
        if digest(uri.as_bytes()) != approved.payload_digest {
            return Err(CHANGED.into());
        }
        return Ok(Payload::Link(uri.clone()));
    }
    let mail = Mail::parse(uri("mailto:")?, &approved.recipient)?;
    if plan.method == Method::LocalMail {
        let message = mail.message(as_of).ok_or("Message framing")?;
        if digest(&message) != approved.payload_digest {
            return Err(CHANGED.into());
        }
        return Ok(Payload::Message(mail, message));
    }
    if mail.digest() != approved.payload_digest {
        return Err(CHANGED.into());
    }
    Ok(Payload::Draft(handoff::Request::ComposeInMail {
        to: mail.to,
        from: mail.from,
        subject: mail.subject,
        body: mail.body,
    }))
}

/// Sends `payload`, which the caller just got for the approved request `id`, once. It
/// records and returns what came back, if anything did. The caller saved the approval
/// before and saves the result after. The outer error means that certainly nothing went
/// out, and the inner one that the answer has no place in the account.
pub(crate) fn carry_out(
    state: &mut AccountState,
    id: &str,
    payload: Payload,
    delivery: &dyn Delivery,
    go: Go<'_>,
) -> Result<Result<Option<Event>, String>, Reason> {
    let (source, step) = match payload {
        Payload::Link(uri) => match delivery.post(&uri, go)? {
            one_click::Outcome::Status { code } => (Source::ListOperator, Step::Answered { code }),
            one_click::Outcome::NotSent { .. } => (Source::Mailroom, Step::NotSent),
            one_click::Outcome::Uncertain { .. } => (Source::Mailroom, Step::NoReply),
        },
        Payload::Message(mail, message) => {
            let outcome = delivery.submit(&mail, &message, go)?;
            // A refused sender must not send the next message.
            let answered_at = crate::census::acquisition::now();
            setup::note_answer(state, &mail.from, &outcome, answered_at);
            let source = match outcome {
                smtp::Outcome::Accepted { .. }
                | smtp::Outcome::Rejected { .. }
                | smtp::Outcome::NotSent { code: Some(_), .. } => Source::Provider,
                smtp::Outcome::NotSent { code: None, .. } | smtp::Outcome::Uncertain { .. } => {
                    Source::Mailroom
                }
            };
            (source, Step::MailReply { outcome })
        }
        Payload::Draft(draft) => {
            go()?;
            if delivery.open_draft(&draft).is_err() {
                return Ok(Ok(None));
            }
            (Source::Mailroom, Step::DraftOpened)
        }
    };
    let event = Event::now(source, step);
    let kept = state.unsubscribe.append(id, event.clone());
    Ok(kept.map(|_| Some(event)))
}
