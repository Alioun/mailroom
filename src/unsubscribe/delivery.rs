//! Carries out an approved request: the one-click POST, the unsubscribe
//! message or the draft in Mail. A delivery reports what came back, and
//! `carry_out` saves it as an event. Neither ever repeats a request.
use super::{safety::Mail, *};
use crate::{
    acquisition::synthetic::trial,
    policy::WritePermit,
    send::{handoff, smtp, wiring::Endpoints},
};

/// Where approved requests go.
pub(crate) trait Delivery {
    /// Posts the one-click form to `uri` once.
    fn post(&self, uri: &str) -> Result<one_click::Outcome, String>;
    /// Submits exactly `message` once, from `mail.from` to `mail.to`.
    fn submit(&self, mail: &Mail, message: &[u8]) -> Result<smtp::Outcome, String>;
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
    fn post(&self, uri: &str) -> Result<one_click::Outcome, String> {
        let (network, tls, timeout) = self.one_click.as_ref().ok_or("One-click network")?;
        Ok(one_click::post(uri, *network, tls, *timeout))
    }
    fn submit(&self, mail: &Mail, message: &[u8]) -> Result<smtp::Outcome, String> {
        let server = self.server.as_ref().ok_or("Submission server")?;
        Ok(smtp::submit(
            server,
            &self.login,
            &mail.from,
            &mail.to,
            message,
            self.timeouts,
        ))
    }
    fn open_draft(&self, draft: &handoff::Request) -> Result<(), String> {
        self.launcher.launch(draft)
    }
}

/// Answers for the made-up mailbox. It contacts nothing and opens nothing.
pub(crate) struct Synthetic;
impl Delivery for Synthetic {
    fn post(&self, uri: &str) -> Result<one_click::Outcome, String> {
        Ok(trial::answer(uri))
    }
    fn submit(&self, mail: &Mail, _: &[u8]) -> Result<smtp::Outcome, String> {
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

/// Carries out the approved request `id` once, if `plan` is one, and records and
/// returns what came back, if anything did. The caller saved the approval before and saves the result after.
pub(crate) fn carry_out(
    state: &mut AccountState,
    id: &str,
    plan: &ActionPlan,
    as_of: i64,
    delivery: &dyn Delivery,
) -> Result<Option<Event>, String> {
    if !is_request(&plan.method) {
        return Ok(None);
    }
    let (source, step) = match payload(state, id, plan, as_of)? {
        Payload::Link(uri) => match delivery.post(&uri)? {
            one_click::Outcome::Status { code } => (Source::ListOperator, Step::Answered { code }),
            one_click::Outcome::NotSent { .. } => (Source::Mailroom, Step::NotSent),
            one_click::Outcome::Uncertain { .. } => (Source::Mailroom, Step::NoReply),
        },
        Payload::Message(mail, message) => {
            let outcome = delivery.submit(&mail, &message)?;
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
            if delivery.open_draft(&draft).is_err() {
                return Ok(None);
            }
            (Source::Mailroom, Step::DraftOpened)
        }
    };
    let event = Event::now(source, step);
    state.unsubscribe.append(id, event.clone())?;
    Ok(Some(event))
}
