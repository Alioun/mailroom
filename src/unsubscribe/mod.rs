mod adapters;
mod authority;
pub(crate) mod batch;
mod candidates;
pub mod events;
mod mute;
pub(crate) mod one_click;
mod safety;
mod subscription_rules;
mod synthetic;
#[cfg(test)]
mod tests;
use crate::{
    acquisition::Provider,
    census::{AccountState, CensusKeys},
};
pub(crate) use adapters::{hand_off_mailto, post_one_click, submit_local_mail};
pub(crate) use candidates::{Adapters, Wired, report, source, uris};
pub(crate) use events::match_earlier_records;
use events::{Action, Event, Record, Source, Step, Target};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
pub(crate) use subscription_rules::outcome_unknown;
use subtle::ConstantTimeEq;
pub(crate) use synthetic::{InstalledSynthetic, boundary};
pub const SEMANTICS: &str = "exact-subscription-unsubscribe-v1";
pub(crate) fn digest(bytes: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(bytes))
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Aggregate {
    /// Earlier records, saved before Mailroom kept events. They never change.
    pub history: Vec<Entry>,
    /// What happened to an earlier record since, by its ID.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub later: BTreeMap<String, Vec<Event>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<Action>,
    pub mutes: BTreeMap<String, OwnedMute>,
    pub synthetic_acknowledgments: BTreeMap<String, Acknowledgment>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    OneClick,
    BrowserPreparation,
    MailAppPreparation,
    LocalMail,
    RetirementPreparation,
    Mute,
    Keep,
    RemoveMute,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Intent,
    Uncertain,
    HttpObserved,
    MailHandoff,
    Prepared,
    Kept,
    Muted,
    MuteRemoved,
    /// Certainly nothing was sent.
    NotSent,
    /// The SMTP server accepted the unsubscribe message.
    Submitted,
    /// Opened in the mail app; whether the person sent it is unknown.
    HandedOff,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub subscription: String,
    pub sender_key: String,
    pub method: Method,
    pub time: i64,
    pub status: Status,
    pub host: Option<String>,
    pub payload_digest: String,
    pub source_ids: Vec<String>,
    pub http_status: Option<u16>,
    pub success: String,
    /// The SMTP server's answer to a local unsubscribe message, reply codes only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smtp: Option<crate::send::smtp::Outcome>,
    /// What the owner recorded after an uncertain local unsubscribe message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved: Option<crate::send::Resolution>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Acknowledgment {
    pub payload_digest: String,
    pub host: Option<String>,
    pub http_status: Option<u16>,
    pub mail_handoff: bool,
    pub verb: String,
    pub form: Option<String>,
    pub headers: BTreeMap<String, String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnedMute {
    pub rule: crate::rules::config::Rule,
    pub subscription: String,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Folders {
    pub personal: String,
    pub business: String,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub subscription: String,
    pub method: Method,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewInput {
    pub as_of: i64,
    pub selections: Vec<Selection>,
    pub folders: Folders,
}
#[derive(Serialize)]
pub struct ActionPlan {
    pub subscription: String,
    pub account: String,
    pub sender: String,
    pub recipient: String,
    pub list_id: Option<String>,
    pub source: String,
    pub header_digest: String,
    pub method: Method,
    pub host: Option<String>,
    pub payload_digest: String,
    pub role: String,
    pub destination: Option<String>,
    pub effect: String,
    pub copy_card: Option<CopyCard>,
    pub mute_rule: Option<crate::rules::config::Rule>,
    pub source_ids: Vec<String>,
}
#[derive(Serialize)]
pub struct CopyCard {
    pub uri: Option<String>,
    pub to: Option<String>,
    pub from: Option<String>,
    pub subject: Option<String>,
    pub body: Option<String>,
}
#[derive(Serialize)]
pub struct Preview {
    pub account: String,
    pub state_revision: u64,
    pub workspace_revision: Option<u64>,
    pub semantics: &'static str,
    pub actions: Vec<ActionPlan>,
    pub receipt: String,
    pub confirmation_action: &'static str,
    pub local_mail_confirmation: Option<&'static str>,
    pub proof: Option<crate::rules::proof::Proof>,
    pub scope: &'static str,
    /// Effects go to the wired real adapters, not the synthetic fixture.
    pub wired: bool,
    pub(crate) confirmation: Option<crate::confirmation::Request>,
}
pub(crate) fn confirmation_plan(preview: &Preview) -> crate::confirmation::Plan {
    crate::confirmation::Plan {
        exact_receipt: preview.receipt.clone(),
        actions: preview
            .actions
            .iter()
            .map(|a| {
                if preview.wired {
                    if let Some(action) = wired_action(a) {
                        return action;
                    }
                }
                if a.method != Method::LocalMail {
                    return crate::confirmation::ExactAction::SubscriptionAction {
                        account: a.account.clone(),
                        revision: preview.state_revision,
                        workspace_revision: preview.workspace_revision,
                        subscription: a.subscription.clone(),
                        method: a.method.clone(),
                        receiving_identity: a.recipient.clone(),
                        host: a.host.clone(),
                        content_digest: a.payload_digest.clone(),
                        source_digest: a.header_digest.clone(),
                        effect: a.effect.clone(),
                        destination: a.destination.clone(),
                    };
                }
                let card = a.copy_card.as_ref().expect("Local mail copy card");
                crate::confirmation::ExactAction::UnsubscribeLocalMail {
                    account: a.account.clone(),
                    revision: preview.state_revision,
                    workspace_revision: preview.workspace_revision,
                    subscription: a.subscription.clone(),
                    target: card.to.clone().expect("Local mail target"),
                    sending_identity: card.from.clone().expect("Local mail sender"),
                    receiving_identity: a.recipient.clone(),
                    subject: card.subject.clone().expect("Local mail subject"),
                    content_digest: a.payload_digest.clone(),
                    source_digest: a.header_digest.clone(),
                }
            })
            .collect(),
    }
}
/// The exact action the wired adapters perform for `a`, or `None` for local-only actions.
fn wired_action(a: &ActionPlan) -> Option<crate::confirmation::ExactAction> {
    use crate::confirmation::ExactAction;
    let card = a.copy_card.as_ref();
    let mail = || Some((card?.to.clone()?, card?.from.clone()?));
    Some(match a.method {
        Method::OneClick => ExactAction::OneClickPost {
            account: a.account.clone(),
            operation: format!("Unsubscribe subscription {} with one click", a.subscription),
            target: a.host.clone()?,
            sending_identity: a.recipient.clone(),
            content_digest: a.payload_digest.clone(),
        },
        Method::LocalMail => {
            let (target, from) = mail()?;
            ExactAction::SmtpSend {
                account: a.account.clone(),
                operation: format!(
                    "Send the unsubscribe message for subscription {}",
                    a.subscription
                ),
                target,
                sending_identity: from,
                content_digest: a.payload_digest.clone(),
            }
        }
        Method::MailAppPreparation => {
            let (target, from) = mail()?;
            ExactAction::MailAppHandoff {
                account: a.account.clone(),
                operation: format!(
                    "Open the unsubscribe message for subscription {}",
                    a.subscription
                ),
                target,
                sending_identity: from,
                content_digest: a.payload_digest.clone(),
            }
        }
        _ => return None,
    })
}
const CONFIRM: &str = "Confirm exactly these subscription actions (synthetic only)";
const MAIL_CONFIRM: &str = "Send exactly these unsubscribe messages from the displayed receiving addresses (synthetic adapter, no OS dialog)";
const WIRED_CONFIRM: &str = "Confirm exactly these subscription actions";
const WIRED_MAIL_CONFIRM: &str =
    "Send exactly these unsubscribe messages by SMTP from the displayed receiving addresses";
const PURPOSE: &[u8] = b"mailroom/unsubscribe-exact-review/v1";

pub(crate) fn preview<A: Adapters + ?Sized>(
    state: &AccountState,
    provider: Provider,
    keys: &CensusKeys,
    input: &ReviewInput,
    installed: Option<&A>,
) -> Result<Preview, String> {
    let Some(adapters) = installed else {
        return Err("Production unsubscribe actions are denied".into());
    };
    let wired = adapters.wired();
    if input.selections.is_empty()
        || input.selections.len() > 64
        || state.unsubscribe.history.len()
            + state.unsubscribe.actions.len()
            + input.selections.len()
            > 256
    {
        return Err("Choose 1..64 exact subscriptions; history limit 256".into());
    }
    crate::rules::config::segment(&input.folders.personal)?;
    crate::rules::config::segment(&input.folders.business)?;
    let report = report(state, provider, keys, input.as_of, installed)?;
    if !report.complete {
        return Err("Complete the census before confirming actions".into());
    }
    let mut unique = std::collections::BTreeSet::new();
    let mut requested: Vec<subscription_rules::List<'_>> = Vec::new();
    let mut actions = Vec::new();
    let mut proposed = state.clone();
    for selection in &input.selections {
        if !unique.insert(&selection.subscription) {
            return Err("Duplicate subscription action".into());
        }
        if selection.method == Method::RemoveMute {
            actions.push(mute::remove_plan(&mut proposed, &selection.subscription)?);
            continue;
        }
        let row = report
            .rows
            .iter()
            .find(|r| r.id == selection.subscription)
            .ok_or("Unknown exact subscription")?;
        if !row.request_blocked_by.is_empty() && subscription_rules::is_request(&selection.method) {
            return Err(
                "An earlier request may already have reached this list. Settle it first".into(),
            );
        }
        if !row.methods.contains(&selection.method) {
            return Err("Selected method is unavailable".into());
        }
        if subscription_rules::is_request(&selection.method) {
            let list = row.list();
            if requested.iter().any(|r| r.overlaps(&list)) {
                return Err(
                    "Two selected requests could reach the same list. Choose one of them".into(),
                );
            }
            requested.push(list);
        }
        let source = candidates::source(state, &row.source).ok_or("Source changed")?;
        let uris = candidates::uris(&source.headers);
        let https = uris.iter().find(|s| s.starts_with("https://"));
        let mailto = uris.iter().find(|s| s.starts_with("mailto:"));
        let mut plan = ActionPlan {
            subscription: row.id.clone(),
            account: state.census.account.as_str().into(),
            sender: row.sender.clone(),
            recipient: row.recipient.clone(),
            list_id: row.list_id.clone(),
            source: row.source.clone(),
            header_digest: row.header_digest.clone(),
            method: selection.method.clone(),
            host: None,
            payload_digest: String::new(),
            role: row.role.clone(),
            destination: None,
            effect: String::new(),
            copy_card: None,
            mute_rule: None,
            source_ids: row.source_ids.clone(),
        };
        match selection.method {
            Method::OneClick => {
                let (host, digest) = adapters.bind_post(https.ok_or("HTTPS unavailable")?)?;
                plan.host = Some(host);
                plan.payload_digest = digest;
                plan.effect = if wired { "One native POST of List-Unsubscribe=One-Click, Content-Type application/x-www-form-urlencoded, no cookies/referrer or redirects, public addresses only; HTTP status is not unsubscribe success. No Undo." } else { "One synthetic POST of List-Unsubscribe=One-Click, Content-Type application/x-www-form-urlencoded, no cookies/referrer or redirects; HTTP status is not unsubscribe success. No Undo." }.into();
            }
            Method::LocalMail | Method::MailAppPreparation => {
                let mail =
                    safety::Mail::parse(mailto.ok_or("Mailto unavailable")?, &row.recipient)?;
                // The wired SMTP send names the exact bytes it submits; the others the fields.
                plan.payload_digest = if wired && selection.method == Method::LocalMail {
                    digest(&mail.message(input.as_of).ok_or("Message framing")?)
                } else {
                    mail.digest()
                };
                plan.host = mail.to.split_once('@').map(|(_, h)| h.into());
                plan.effect = match (selection.method == Method::LocalMail, wired) {
                    (true, true) => "One SMTP submission from the receiving address after additional action-naming confirmation. Unsubscribe success unknown. No Undo.",
                    (true, false) => "One synthetic mail handoff after additional action-naming confirmation. Unsubscribe success unknown. No Undo.",
                    (false, true) => "Opens a new message with these fields in Mail, from the receiving address, after confirmation. Mail refuses another sender. Nothing is sent unless the person sends it.",
                    (false, false) => "Preparation only. Nothing opens or sends.",
                }
                .into();
                plan.copy_card = Some(CopyCard {
                    uri: None,
                    to: Some(mail.to),
                    from: Some(mail.from),
                    subject: Some(mail.subject.to_string()),
                    body: Some(mail.body.to_string()),
                });
            }
            Method::BrowserPreparation => {
                let endpoint = safety::Endpoint::parse(https.ok_or("HTTPS unavailable")?)?;
                plan.host = Some(endpoint.host);
                plan.payload_digest = digest(https.unwrap().as_bytes());
                plan.effect = "Preparation only. Nothing opens or requests this URL.".into();
                plan.copy_card = Some(CopyCard {
                    uri: https.cloned(),
                    to: None,
                    from: None,
                    subject: None,
                    body: None,
                });
            }
            Method::RetirementPreparation => {
                plan.effect = "Preparation only. Address and alias retirement are unavailable; nothing is disabled.".into();
            }
            Method::Mute => {
                let (rule, destination) = mute::add(&mut proposed, row, &input.folders)?;
                plan.payload_digest =
                    digest(&serde_json::to_vec(&rule).map_err(|_| "Rule encoding")?);
                plan.destination = Some(destination);
                plan.mute_rule = Some(rule);
                plan.effect = "Save an exact local override for future messages, marked read. No deployment or retroactive mail changes. Invoice copies remain independent.".into();
            }
            Method::Keep => {
                plan.effect = "Keep this exact subscription. No external effect.".into();
            }
            Method::RemoveMute => unreachable!(),
        }
        actions.push(plan);
    }
    let changed = actions
        .iter()
        .any(|a| matches!(a.method, Method::Mute | Method::RemoveMute));
    let proof = if changed {
        Some(mute::proof(
            &proposed,
            provider,
            input.as_of,
            adapters.trusted_recipients(),
        )?)
    } else {
        None
    };
    let payload = zeroize::Zeroizing::new(
        serde_json::to_vec(&(SEMANTICS, state, provider, input, &actions, &proof, wired))
            .map_err(|_| "Review encoding")?,
    );
    let receipt = keys.binding_for(PURPOSE, &payload);
    let local_mail_confirmation = actions
        .iter()
        .any(|a| a.method == Method::LocalMail)
        .then_some(if wired {
            WIRED_MAIL_CONFIRM
        } else {
            MAIL_CONFIRM
        });
    Ok(Preview {
        account: state.census.account.as_str().into(),
        state_revision: state.revision,
        workspace_revision: state.workspace.as_ref().map(|w| w.revision),
        semantics: SEMANTICS,
        actions,
        receipt,
        confirmation_action: if wired { WIRED_CONFIRM } else { CONFIRM },
        local_mail_confirmation,
        proof,
        scope: "Subscriptions are approved separately for each account, receiving address and mailing list. Sender grouping grants no authority.",
        wired,
        confirmation: None,
    })
}

pub(crate) fn confirm(
    state: &mut AccountState,
    preview: &Preview,
    receipt: &str,
    action: &str,
    mail_action: Option<&str>,
    now: i64,
) -> Result<Vec<String>, String> {
    if preview.proof.as_ref().is_some_and(|p| p.gate == "blocked") {
        return Err("Mute proof conflicts with pinned expectations".into());
    }
    if receipt.len() != 64
        || preview
            .receipt
            .as_bytes()
            .ct_eq(receipt.as_bytes())
            .unwrap_u8()
            != 1
        || action != preview.confirmation_action
        || preview
            .local_mail_confirmation
            .is_some_and(|s| mail_action != Some(s))
    {
        return Err("Exact list or additional synthetic mail confirmation rejected".into());
    }
    let mut ids = Vec::new();
    for (i, a) in preview.actions.iter().enumerate() {
        let id = digest(format!("{receipt}/{i}").as_bytes());
        if state.unsubscribe.record(&id).is_some() {
            return Err("Replayed review".into());
        }
        let target = target(state, a)?;
        let event = |source, step| Event {
            at: now,
            source,
            step,
        };
        let mut events = vec![event(
            Source::User,
            Step::Approved {
                facts: receipt.into(),
            },
        )];
        match a.method {
            Method::Mute => {
                mute::install(state, a)?;
                events.push(event(Source::Mailroom, Step::RuleSaved));
            }
            Method::RemoveMute => {
                mute::remove(state, &a.subscription)?;
                events.push(event(Source::Mailroom, Step::RuleRemoved));
            }
            Method::Keep => events.push(event(Source::User, Step::Kept)),
            _ => {}
        }
        state.unsubscribe.actions.push(Action {
            id: id.clone(),
            subscription: a.subscription.clone(),
            sender: a.sender.clone(),
            recipient: a.recipient.clone(),
            list_id: a.list_id.clone(),
            method: a.method.clone(),
            host: a.host.clone(),
            target,
            payload_digest: a.payload_digest.clone(),
            source_ids: a.source_ids.clone(),
            events,
        });
        ids.push(id);
    }
    Ok(ids)
}
/// The link or the message fields the review showed for `a`.
fn target(state: &AccountState, a: &ActionPlan) -> Result<Option<Target>, String> {
    if let Some(card) = &a.copy_card {
        if let (Some(to), Some(from), Some(subject)) = (&card.to, &card.from, &card.subject) {
            return Ok(Some(Target::Mail {
                to: to.clone(),
                from: from.clone(),
                subject: subject.clone(),
            }));
        }
    }
    if !matches!(a.method, Method::OneClick | Method::BrowserPreparation) {
        return Ok(None);
    }
    let source = candidates::source(state, &a.source).ok_or("Source changed")?;
    let uri = candidates::uris(&source.headers)
        .into_iter()
        .find(|u| u.starts_with("https://"))
        .ok_or("HTTPS unavailable")?;
    Ok(Some(Target::Link { uri }))
}
pub(crate) fn observe(
    state: &mut AccountState,
    installed: &InstalledSynthetic,
    id: &str,
) -> Result<(), String> {
    let record = state
        .unsubscribe
        .record(id)
        .ok_or("Unknown unsubscribe intent")?;
    let entry = &record.entry;
    if !matches!(entry.method, Method::OneClick | Method::LocalMail) {
        return Err("No external intent".into());
    }
    if !outcome_unknown(entry) {
        return Ok(());
    }
    let reply = installed
        .received()
        .get(id)
        .filter(|ack| ack.payload_digest == entry.payload_digest && ack.host == entry.host);
    let event = match (&entry.method, reply) {
        (
            Method::OneClick,
            Some(Acknowledgment {
                http_status: Some(code),
                mail_handoff: false,
                verb,
                form: Some(form),
                ..
            }),
        ) if verb == "POST" && form == "List-Unsubscribe=One-Click" => {
            Event::now(Source::ListOperator, Step::Answered { code: *code })
        }
        (
            Method::LocalMail,
            Some(Acknowledgment {
                http_status: None,
                mail_handoff: true,
                verb,
                ..
            }),
        ) if verb == "MAIL" => Event::now(
            Source::Provider,
            Step::MailReply {
                outcome: crate::send::smtp::Outcome::Accepted {
                    code: 250,
                    enhanced: None,
                },
            },
        ),
        _ if matches!(record.events.last(), Some(e) if e.step == Step::NoReply) => return Ok(()),
        _ => Event::now(Source::Mailroom, Step::NoReply),
    };
    state.unsubscribe.append(id, event)
}

/// Records the owner's finding for an uncertain or interrupted unsubscribe action.
/// Nothing is sent again; an action recorded as not sent needs a fresh review.
pub(crate) fn resolve(
    state: &mut AccountState,
    id: &str,
    resolution: crate::send::Resolution,
) -> Result<(), String> {
    let record = state
        .unsubscribe
        .record(id)
        .ok_or("Unknown unsubscribe action")?;
    if !outcome_unknown(&record.entry)
        || !matches!(record.entry.method, Method::LocalMail | Method::OneClick)
    {
        return Err("Only an uncertain or interrupted unsubscribe action can be resolved".into());
    }
    let step = match resolution {
        crate::send::Resolution::Sent => Step::MarkedSent,
        crate::send::Resolution::NotSent => Step::MarkedNotSent,
    };
    state.unsubscribe.append(id, Event::now(Source::User, step))
}
