pub(crate) mod approval;
mod authority;
pub(crate) mod batch;
pub(crate) mod candidates;
mod delivery;
pub mod events;
mod mute;
pub(crate) mod one_click;
mod safety;
pub mod setup;
mod subscription_rules;
pub(crate) use subscription_rules::list_identifier;
#[cfg(test)]
mod tests;
use crate::{
    acquisition::Provider,
    census::{AccountState, CensusKeys},
};
pub(crate) use candidates::{Report, Trust, judge_follow_up, report, unsettled, uris};
pub(crate) use delivery::{Delivery, Live, Synthetic, carry_out, payload};
pub(crate) use events::Record;
pub(crate) use events::match_earlier_records;
use events::{Action, Event, Source, Step, Target};
pub(crate) use safety::Mail;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
pub(crate) use subscription_rules::{
    Choice, Claim, Reason, Unsettled, is_request, keep_in_force, kept, outcome_unknown, past_grace,
    requested, server_problem, turn,
};
use subtle::ConstantTimeEq;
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
    /// Replies an earlier version kept for the made-up mailbox. Nothing reads them.
    #[serde(default, skip_serializing)]
    pub synthetic_acknowledgments: BTreeMap<String, serde::de::IgnoredAny>,
    /// The approved requests that the batch journal proves never started. It is
    /// never saved here. Without it, each of them counts as an unknown outcome.
    #[serde(skip)]
    pub not_started: BTreeSet<String>,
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
    KeepCleared,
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
impl ActionPlan {
    fn list(&self) -> subscription_rules::List<'_> {
        subscription_rules::List {
            subscription: &self.subscription,
            sender: &self.sender,
            recipient: &self.recipient,
            list_id: self.list_id.as_deref(),
        }
    }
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
}
pub(crate) fn confirmation_plan(preview: &Preview) -> crate::confirmation::Plan {
    crate::confirmation::Plan {
        exact_receipt: preview.receipt.clone(),
        actions: preview
            .actions
            .iter()
            .map(|a| {
                request_action(a).unwrap_or_else(|| {
                    crate::confirmation::ExactAction::SubscriptionAction {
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
                    }
                })
            })
            .collect(),
    }
}
/// The exact request `a` makes, or `None` for a change on this Mac only.
fn request_action(a: &ActionPlan) -> Option<crate::confirmation::ExactAction> {
    use crate::confirmation::ExactAction;
    let card = a.copy_card.as_ref();
    // The sender chose the subject, so escape whatever could hide or reorder text.
    let mail = || {
        let subject = format!("with the subject {:?}", card?.subject.as_ref()?);
        Some((card?.to.clone()?, card?.from.clone()?, subject))
    };
    Some(match a.method {
        Method::OneClick => ExactAction::OneClickPost {
            account: a.account.clone(),
            operation: format!("Unsubscribe subscription {} with one click", a.subscription),
            target: a.host.clone()?,
            sending_identity: a.recipient.clone(),
            content_digest: a.payload_digest.clone(),
        },
        Method::LocalMail => {
            let (target, from, subject) = mail()?;
            ExactAction::SmtpSend {
                account: a.account.clone(),
                operation: format!(
                    "Send the unsubscribe message {subject} for subscription {}",
                    a.subscription
                ),
                target,
                sending_identity: from,
                content_digest: a.payload_digest.clone(),
            }
        }
        Method::MailAppPreparation => {
            let (target, from, subject) = mail()?;
            ExactAction::MailAppHandoff {
                account: a.account.clone(),
                operation: format!(
                    "Open the unsubscribe message {subject} for subscription {}",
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
const CONFIRM: &str = "Confirm exactly these subscription actions";
const MAIL_CONFIRM: &str =
    "Send exactly these unsubscribe messages by SMTP from the displayed receiving addresses";
const PURPOSE: &[u8] = b"mailroom/unsubscribe-exact-review/v1";

/// What the selections in one account would do, and which have to stay out.
pub(crate) struct Draft {
    pub actions: Vec<ActionPlan>,
    pub set_aside: Vec<(Selection, Reason)>,
    /// The account as it would be with the local choices in place.
    proposed: AccountState,
}

/// Plans each selection by itself, so one that cannot run leaves the others in.
/// `unsettled` holds every account's requests with an unknown outcome, because
/// each of them blocks a repeat here as well.
pub(crate) fn plan(
    state: &AccountState,
    provider: Provider,
    keys: &CensusKeys,
    input: &ReviewInput,
    trust: Trust<'_>,
    unsettled: &[Unsettled],
) -> Result<Draft, String> {
    crate::rules::config::segment(&input.folders.personal)?;
    crate::rules::config::segment(&input.folders.business)?;
    let mut report = report(state, provider, keys, input.as_of, trust)?;
    report.block(unsettled);
    let mut unique = BTreeSet::new();
    let mut draft = Draft {
        actions: Vec::new(),
        set_aside: Vec::new(),
        proposed: state.clone(),
    };
    for selection in &input.selections {
        if !unique.insert(&selection.subscription) {
            return Err("Duplicate subscription action".into());
        }
        match plan_one(state, &report, input, selection, &mut draft.proposed) {
            Ok(action) => draft.actions.push(action),
            Err(reason) => draft.set_aside.push((selection.clone(), reason)),
        }
    }
    Ok(draft)
}
fn plan_one(
    state: &AccountState,
    report: &candidates::Report,
    input: &ReviewInput,
    selection: &Selection,
    proposed: &mut AccountState,
) -> Result<ActionPlan, Reason> {
    if !report.complete {
        return Err(Reason::ScanIncomplete);
    }
    if selection.method == Method::RemoveMute {
        return mute::remove_plan(proposed, &selection.subscription)
            .map_err(|_| Reason::Unavailable);
    }
    let row = report
        .rows
        .iter()
        .find(|r| r.id == selection.subscription)
        .ok_or(Reason::Changed)?;
    if !row.request_blocked_by.is_empty() && is_request(&selection.method) {
        return Err(Reason::EarlierRequest);
    }
    if row.kept() && is_request(&selection.method) {
        return Err(Reason::Kept);
    }
    if !row.methods.contains(&selection.method) {
        if selection.method == Method::LocalMail && row.needs_sender_proof {
            return Err(Reason::SenderUnproven);
        }
        return Err(Reason::Unavailable);
    }
    describe(state, row, input, &selection.method, proposed).map_err(|_| Reason::Unavailable)
}
/// Exactly what `method` would do for `row`.
fn describe(
    state: &AccountState,
    row: &candidates::Candidate,
    input: &ReviewInput,
    method: &Method,
    proposed: &mut AccountState,
) -> Result<ActionPlan, String> {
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
        method: method.clone(),
        host: None,
        payload_digest: String::new(),
        role: row.role.clone(),
        destination: None,
        effect: String::new(),
        copy_card: None,
        mute_rule: None,
        source_ids: row.source_ids.clone(),
    };
    match *method {
        Method::OneClick => {
            let uri = https.ok_or("HTTPS unavailable")?;
            plan.host = Some(safety::Endpoint::parse(uri)?.host);
            plan.payload_digest = digest(uri.as_bytes());
            plan.effect = "One native POST of List-Unsubscribe=One-Click, Content-Type application/x-www-form-urlencoded, no cookies/referrer or redirects, public addresses only; HTTP status is not unsubscribe success. No Undo.".into();
        }
        Method::LocalMail | Method::MailAppPreparation => {
            let mail = safety::Mail::parse(mailto.ok_or("Mailto unavailable")?, &row.recipient)?;
            // An SMTP send names the exact bytes it submits, a draft its fields.
            plan.payload_digest = if *method == Method::LocalMail {
                digest(&mail.message(input.as_of).ok_or("Message framing")?)
            } else {
                mail.digest()
            };
            plan.host = mail.to.split_once('@').map(|(_, h)| h.into());
            plan.effect = if *method == Method::LocalMail {
                    "One SMTP submission from the receiving address after additional action-naming confirmation. Unsubscribe success unknown. No Undo."
                } else {
                    "Opens a new message with these fields in Mail, from the receiving address, after confirmation. Mail refuses another sender. Nothing is sent unless the person sends it."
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
            let (rule, destination) = mute::add(proposed, row, &input.folders)?;
            plan.payload_digest = digest(&serde_json::to_vec(&rule).map_err(|_| "Rule encoding")?);
            plan.destination = Some(destination);
            plan.mute_rule = Some(rule);
            plan.effect = "Save an exact local override for future messages, marked read. No deployment or retroactive mail changes. Invoice copies remain independent.".into();
        }
        Method::Keep => {
            plan.effect = "Keep this exact subscription. No external effect.".into();
        }
        Method::RemoveMute => unreachable!(),
    }
    Ok(plan)
}

/// Reviews `input` for one account and refuses it when anything has to stay out.
pub(crate) fn preview(
    state: &AccountState,
    provider: Provider,
    keys: &CensusKeys,
    input: &ReviewInput,
    trust: Trust<'_>,
    unsettled: &[Unsettled],
) -> Result<Preview, String> {
    let draft = plan(state, provider, keys, input, trust, unsettled)?;
    if !draft.set_aside.is_empty() {
        return Err("A selected action is unavailable".into());
    }
    seal(state, provider, keys, input, trust, draft)
}

/// Binds the planned actions to the exact state they came from. `input` holds
/// only the selections that stayed in.
pub(crate) fn seal(
    state: &AccountState,
    provider: Provider,
    keys: &CensusKeys,
    input: &ReviewInput,
    trust: Trust<'_>,
    draft: Draft,
) -> Result<Preview, String> {
    let Draft {
        actions, proposed, ..
    } = draft;
    if actions.is_empty()
        || actions.len() > 64
        || state.unsubscribe.history.len() + state.unsubscribe.actions.len() + actions.len() > 256
    {
        return Err("Choose 1..64 exact subscriptions; history limit 256".into());
    }
    let changed = actions
        .iter()
        .any(|a| matches!(a.method, Method::Mute | Method::RemoveMute));
    let proof = if changed {
        Some(mute::proof(
            &proposed,
            provider,
            input.as_of,
            trust.recipients,
        )?)
    } else {
        None
    };
    let payload = zeroize::Zeroizing::new(
        serde_json::to_vec(&(SEMANTICS, state, provider, input, &actions, &proof))
            .map_err(|_| "Review encoding")?,
    );
    let receipt = keys.binding_for(PURPOSE, &payload);
    let local_mail_confirmation = actions
        .iter()
        .any(|a| a.method == Method::LocalMail)
        .then_some(MAIL_CONFIRM);
    Ok(Preview {
        account: state.census.account.as_str().into(),
        state_revision: state.revision,
        workspace_revision: state.workspace.as_ref().map(|w| w.revision),
        semantics: SEMANTICS,
        actions,
        receipt,
        confirmation_action: CONFIRM,
        local_mail_confirmation,
        proof,
        scope: "Subscriptions are approved separately for each account, receiving address and mailing list. Sender grouping grants no authority.",
    })
}

/// The requests, by position, that go against another one of `actions`. A list
/// that the user keeps gets no request, and of two requests that could reach one
/// list, the earlier one stays.
pub(crate) fn conflicts(actions: &[&ActionPlan]) -> BTreeMap<usize, Reason> {
    let kept: Vec<_> = actions
        .iter()
        .filter(|a| a.method == Method::Keep)
        .map(|a| a.list())
        .collect();
    let mut lists: Vec<subscription_rules::List<'_>> = Vec::new();
    let mut conflicts = BTreeMap::new();
    for (i, action) in actions.iter().enumerate() {
        if !is_request(&action.method) {
            continue;
        }
        let list = action.list();
        if kept.iter().any(|l| l.overlaps(&list)) {
            conflicts.insert(i, Reason::Kept);
        } else if lists.iter().any(|l| l.overlaps(&list)) {
            conflicts.insert(i, Reason::SameList);
        } else {
            lists.push(list);
        }
    }
    conflicts
}
/// Whether `action` is a request to a list that one of `choices` is about.
pub(crate) fn meets(action: &ActionPlan, choices: &[Choice]) -> bool {
    is_request(&action.method) && choices.iter().any(|c| c.covers(&action.list()))
}
/// The facts the review shows about `action`. A new message on the list leaves
/// them as they are, unless it brings another link.
pub(crate) fn shown_facts(action: &ActionPlan) -> Result<String, String> {
    serde_json::to_vec(&(
        (&action.method, &action.sender, &action.recipient),
        (&action.list_id, &action.host, &action.payload_digest),
        (&action.role, &action.destination, &action.effect),
        &action.mute_rule,
    ))
    .map(|bytes| digest(&bytes))
    .map_err(|_| "Review encoding".into())
}
/// Whether `plan` still asks for exactly what the user approved as `id`.
pub(crate) fn matches_approval(state: &AccountState, id: &str, plan: &ActionPlan) -> bool {
    state
        .unsubscribe
        .actions
        .iter()
        .find(|a| a.id == id && a.method == plan.method)
        .is_some_and(|a| {
            a.subscription == plan.subscription
                && a.sender == plan.sender
                && a.recipient == plan.recipient
                && a.list_id == plan.list_id
                && a.host == plan.host
                && a.payload_digest == plan.payload_digest
                && target(state, plan).is_ok_and(|t| t == a.target)
        })
}
/// Records that the approved action `id` never ran.
pub(crate) fn record_not_sent(
    state: &mut AccountState,
    id: &str,
    reason: Reason,
    now: i64,
) -> Result<(), String> {
    let source = match reason {
        Reason::Cancelled => Source::User,
        _ => Source::Mailroom,
    };
    let event = Event {
        at: now,
        source,
        step: Step::NotSent,
    };
    state.unsubscribe.append(id, event)
}
/// Whether the account holds an approved request that nothing followed and that
/// no journal explains.
pub(crate) fn has_unproven_request(state: &AccountState) -> bool {
    state.unsubscribe.actions.iter().any(|a| {
        matches!(a.method, Method::OneClick | Method::LocalMail)
            && a.untouched()
            && !state.unsubscribe.not_started.contains(&a.id)
    })
}
/// Whether the local choice `id` is in place and can be taken back.
pub(crate) fn local_change(state: &AccountState, id: &str) -> bool {
    let records = state.unsubscribe.records();
    let Some(record) = records.iter().find(|r| r.entry.id == id) else {
        return false;
    };
    match (&record.entry.method, &record.entry.status) {
        (Method::Keep, Status::Kept) => true,
        // The user may have removed this mute since, and created another one.
        (Method::Mute, Status::Muted) => records
            .iter()
            .rfind(|r| {
                r.entry.subscription == record.entry.subscription
                    && matches!(r.entry.method, Method::Mute | Method::RemoveMute)
            })
            .is_some_and(|last| last.entry.id == id),
        _ => false,
    }
}
/// Takes back a local choice of a batch that never started, together with its
/// record, as the failed rollback should have done.
pub(crate) fn take_back(state: &mut AccountState, id: &str) -> Result<(), String> {
    let record = state
        .unsubscribe
        .record(id)
        .filter(|_| local_change(state, id))
        .ok_or("Unknown local choice")?;
    if record.entry.method == Method::Mute {
        mute::remove(state, &record.entry.subscription)?;
    }
    state.unsubscribe.actions.retain(|a| a.id != id);
    Ok(())
}

/// Saves the approvals of `preview` in `state` and returns their IDs. The ID of
/// the `batch` is part of each one, so a second attempt never shares a record
/// with a failed first one.
pub(crate) fn confirm(
    state: &mut AccountState,
    batch: &str,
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
        return Err("Exact list or additional mail confirmation rejected".into());
    }
    let approved = Step::Approved {
        facts: receipt.into(),
    };
    let mut events = state.unsubscribe.actions.iter().flat_map(|a| &a.events);
    if events.any(|e| e.step == approved) {
        return Err("Replayed review".into());
    }
    let mut ids = Vec::new();
    for (i, a) in preview.actions.iter().enumerate() {
        let id = digest(format!("{batch}/{receipt}/{i}").as_bytes());
        let target = target(state, a)?;
        let event = |source, step| Event {
            at: now,
            source,
            step,
        };
        let mut events = vec![event(Source::User, approved.clone())];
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
/// Clears the **Keep** `id` and every other one for the same list, and notes
/// which of the list's messages Mailroom already knew.
pub(crate) fn clear_keep(
    state: &mut AccountState,
    provider: Provider,
    keys: &CensusKeys,
    id: &str,
    as_of: i64,
    trust: Trust<'_>,
) -> Result<(), String> {
    let kept = state
        .unsubscribe
        .record(id)
        .filter(keep_in_force)
        .ok_or("Only a saved Keep can be cleared")?;
    let seen: Vec<String> = report(state, provider, keys, as_of, trust)?
        .rows
        .into_iter()
        .filter(|row| subscription_rules::names(&kept, &row.list()))
        .flat_map(|row| row.source_ids)
        .collect();
    for id in subscription_rules::keeps_like(&state.unsubscribe.records(), &kept) {
        let step = Step::KeepCleared { seen: seen.clone() };
        state
            .unsubscribe
            .append(&id, Event::now(Source::User, step))?;
    }
    Ok(())
}
/// Records that the user has seen the problem with `id`, or leaves a request that
/// they stopped. An unknown outcome is settled with `resolve` instead. Dismissing
/// again changes nothing, because one dismissal can settle several requests.
pub(crate) fn dismiss(state: &mut AccountState, id: &str) -> Result<(), String> {
    let record = state
        .unsubscribe
        .record(id)
        .filter(|r| r.claim != Claim::OutcomeUnknown)
        .ok_or("Only an action that needs attention can be dismissed")?;
    if matches!(record.events.last(), Some(e) if e.step == Step::Dismissed) {
        return Ok(());
    }
    if !record.needs_attention && !record.stopped() {
        return Err("Only an action that needs attention can be dismissed".into());
    }
    state
        .unsubscribe
        .append(id, Event::now(Source::User, Step::Dismissed))
}
