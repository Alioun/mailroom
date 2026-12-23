pub(crate) mod approval;
mod authority;
pub(crate) mod batch;
pub(crate) mod candidates;
mod delivery;
pub mod events;
pub(crate) mod filing;
mod mute;
pub(crate) mod one_click;
mod safety;
pub mod setup;
pub(crate) mod shared;
mod subscription_rules;
pub(crate) use subscription_rules::list_identifier;
#[cfg(test)]
mod tests;
use crate::{
    acquisition::Provider,
    census::{AccountState, CensusKeys},
};
pub(crate) use candidates::{Report, Trust, judge_follow_up, report, unsettled, uris};
pub(crate) use delivery::{Delivery, Live, Payload, Synthetic, carry_out, payload};
pub(crate) use events::Record;
pub(crate) use events::match_earlier_records;
pub(crate) use events::{AccountName, Event};
use events::{Action, Origin, Reach, Source, Step, Target, Version};
pub(crate) use safety::Mail;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
pub(crate) use subscription_rules::{
    Choice, Claim, Reason, Unsettled, is_request, keep_in_force, kept, outcome_unknown, past_grace,
    requested, server_problem, stops, turn,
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
    /// The filing rules the user asked for, by rule ID.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub filings: BTreeMap<String, filing::Filing>,
    /// Replies an earlier version kept for the made-up mailbox. Nothing reads them.
    #[serde(default, skip_serializing)]
    pub synthetic_acknowledgments: BTreeMap<String, serde::de::IgnoredAny>,
    /// The approved requests that the batch journal proves never started. It is
    /// never saved here. Without it, each of them counts as an unknown outcome.
    #[serde(skip)]
    pub not_started: BTreeSet<String>,
    /// The shared requests whose copies disagree across accounts, with what each
    /// copy says. Only a look at every account can tell, so it is never saved.
    #[serde(skip)]
    pub disputed: BTreeMap<String, Vec<Version>>,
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
    /// File the list's future mail and leave it unread.
    File,
    StopFiling,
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
    /// Where `Method::File` puts the mail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filing: Option<filing::Choice>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewInput {
    pub as_of: i64,
    pub selections: Vec<Selection>,
    pub folders: Folders,
}
#[derive(Clone, Serialize)]
pub struct ActionPlan {
    pub subscription: String,
    pub account: String,
    pub sender: String,
    pub recipient: String,
    pub list_id: Option<String>,
    /// Set when a relay delivered this mail to the account's login.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relayed: Option<Origin>,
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
    /// The link or the message fields that the review shows.
    #[serde(skip)]
    target: Option<Target>,
    /// Set when several accounts share this request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared: Option<shared::Part>,
    /// The accounts with a **Keep** that no longer applies here, because the
    /// alias stopped forwarding to them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lifted_keeps: Vec<AccountName>,
    /// Everyone that unsubscribing ends the list for. `None` means that no current
    /// check proves where the address forwards.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reaches: Option<Reach>,
    /// When the check of the forwarding, which the request relies on, gets too old.
    #[serde(skip)]
    pub(crate) proven_until: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filing: Option<filing::FilingPlan>,
}
impl ActionPlan {
    /// Whether the batch has to do anything for it once the approval is saved. This
    /// is also what reaches outside this Mac: a request, or a change to a rule or a
    /// folder at the provider. The dialog and the live-write session depend on it.
    pub(crate) fn runs(&self) -> bool {
        is_request(&self.method) || self.filing.as_ref().is_some_and(|f| f.contacts_provider())
    }
    /// Whether this is a copy of a request that another account sends.
    pub(crate) fn is_copy(&self) -> bool {
        (self.shared.as_ref()).is_some_and(|s| s.request.sent_by.account != self.account)
    }
    /// The address that the sender uses for the list.
    pub(crate) fn address(&self) -> &str {
        self.list().sent_to().0
    }
    /// Whether both could be about one list.
    pub(crate) fn overlaps(&self, other: &ActionPlan) -> bool {
        self.list().overlaps(&other.list())
    }
    /// Names an account whose **Keep** no longer applies, while a check up to
    /// `until` proves that.
    pub(crate) fn lift_keep(&mut self, account: &AccountName, until: i64) {
        if !self.lifted_keeps.contains(account) {
            self.lifted_keeps.push(account.clone());
            self.lifted_keeps.sort();
        }
        self.rely_until(until);
    }
    /// Names everyone behind the address, while the check that proves it counts.
    pub(crate) fn reach(&mut self, proven: shared::Proven) {
        self.reaches = Some(proven.reach);
        self.rely_until(proven.until);
    }
    fn rely_until(&mut self, until: i64) {
        self.proven_until = Some(self.proven_until.map_or(until, |own| own.min(until)));
    }
    fn list(&self) -> subscription_rules::List<'_> {
        subscription_rules::List {
            subscription: &self.subscription,
            sender: &self.sender,
            recipient: &self.recipient,
            list_id: self.list_id.as_deref(),
            relayed: self.relayed.as_ref(),
            former: None,
        }
    }
}
#[derive(Clone, Serialize)]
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
            .filter(|a| !a.is_copy())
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
                        effect: match &a.reaches {
                            Some(reach) if reach.nobody() => {
                                let address = a.address();
                                format!("{} {address} currently forwards to nobody.", a.effect)
                            }
                            Some(reach) if reach.beyond(&a.account) => {
                                let everyone = shared::everyone(reach);
                                format!("{} It counts for {everyone}.", a.effect)
                            }
                            _ => a.effect.clone(),
                        },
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
    let mut subscription = match &a.shared {
        Some(shared) => shared::wording(&shared.request),
        None => format!("subscription {}", a.subscription),
    };
    let mut although = Vec::new();
    match &a.reaches {
        Some(reach) if reach.nobody() => {
            although.push(format!("{} currently forwards to nobody", a.address()));
        }
        Some(reach) if reach.beyond(&a.account) => {
            subscription += &format!(" for {}", shared::everyone(reach));
        }
        _ => {}
    }
    if !a.lifted_keeps.is_empty() {
        let logins = shared::logins(&a.lifted_keeps);
        although.push(format!("{logins} set it to Keep before the alias changed"));
    }
    if !although.is_empty() {
        subscription += &format!(", although {},", although.join(" and "));
    }
    Some(match a.method {
        Method::OneClick => ExactAction::OneClickPost {
            account: a.account.clone(),
            operation: format!("Unsubscribe {subscription} with one click"),
            target: a.host.clone()?,
            sending_identity: a.recipient.clone(),
            content_digest: a.payload_digest.clone(),
        },
        Method::LocalMail => {
            let (target, from, subject) = mail()?;
            ExactAction::SmtpSend {
                account: a.account.clone(),
                operation: format!("Send the unsubscribe message {subject} for {subscription}"),
                target,
                sending_identity: from,
                content_digest: a.payload_digest.clone(),
            }
        }
        Method::MailAppPreparation => {
            let (target, from, subject) = mail()?;
            ExactAction::MailAppHandoff {
                account: a.account.clone(),
                operation: format!("Open the unsubscribe message {subject} for {subscription}"),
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
    /// Why a list cannot be filed as asked, by subscription.
    pub obstacles: BTreeMap<String, filing::Obstacle>,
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
        obstacles: BTreeMap::new(),
        proposed: state.clone(),
    };
    for selection in &input.selections {
        if !unique.insert(&selection.subscription) {
            return Err("Duplicate subscription action".into());
        }
        let planned = if matches!(selection.method, Method::File | Method::StopFiling) {
            plan_filing(state, provider, trust.filing, &report, selection).map_err(|obstacle| {
                let Some(obstacle) = obstacle else {
                    return Reason::ScanIncomplete;
                };
                (draft.obstacles).insert(selection.subscription.clone(), obstacle);
                Reason::Unavailable
            })
        } else {
            plan_one(state, &report, input, selection, &mut draft.proposed)
        };
        match planned {
            Ok(action) => draft.actions.push(action),
            Err(reason) => draft.set_aside.push((selection.clone(), reason)),
        }
    }
    Ok(draft)
}
/// Plans a filing change. An error without an obstacle means that the scan is
/// incomplete, so receipts among the list's mail could be missing from it.
fn plan_filing(
    state: &AccountState,
    provider: Provider,
    access: filing::Access,
    report: &candidates::Report,
    selection: &Selection,
) -> Result<ActionPlan, Option<filing::Obstacle>> {
    let row = (report.rows.iter()).find(|r| r.id == selection.subscription);
    let choice = match selection.method {
        Method::StopFiling => None,
        _ if !report.complete => return Err(None),
        _ => Some((selection.filing.as_ref()).ok_or(filing::Obstacle::DestinationInvalid)?),
    };
    filing::plan(
        state,
        provider,
        access,
        &selection.subscription,
        row,
        choice,
    )
    .map_err(Some)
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
    let local = Some((proposed, &input.folders));
    describe(state, row, input.as_of, &selection.method, local).map_err(|_| Reason::Unavailable)
}
/// Exactly what `method` would do for `row`. A filing rule goes into the account
/// and the folders of `local`.
fn describe(
    state: &AccountState,
    row: &candidates::Candidate,
    as_of: i64,
    method: &Method,
    local: Option<(&mut AccountState, &Folders)>,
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
        relayed: row.relayed.clone(),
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
        target: None,
        shared: None,
        lifted_keeps: Vec::new(),
        reaches: None,
        proven_until: None,
        filing: None,
    };
    match *method {
        Method::OneClick => {
            let uri = https.ok_or("HTTPS unavailable")?;
            plan.host = Some(safety::Endpoint::parse(uri)?.host);
            plan.target = Some(Target::Link { uri: uri.clone() });
            plan.payload_digest = digest(uri.as_bytes());
            plan.effect = "One native POST of List-Unsubscribe=One-Click, Content-Type application/x-www-form-urlencoded, no cookies/referrer or redirects, public addresses only; HTTP status is not unsubscribe success. No Undo.".into();
        }
        Method::LocalMail | Method::MailAppPreparation => {
            let mail = safety::Mail::parse(mailto.ok_or("Mailto unavailable")?, &row.recipient)?;
            // An SMTP send names the exact bytes it submits, a draft its fields.
            plan.payload_digest = if *method == Method::LocalMail {
                digest(&mail.message(as_of).ok_or("Message framing")?)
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
            plan.target = Some(Target::Mail {
                to: mail.to.clone(),
                from: mail.from.clone(),
                subject: mail.subject.to_string(),
            });
            plan.copy_card = Some(CopyCard {
                uri: None,
                to: Some(mail.to),
                from: Some(mail.from),
                subject: Some(mail.subject.to_string()),
                body: Some(mail.body.to_string()),
            });
        }
        Method::BrowserPreparation => {
            let uri = https.ok_or("HTTPS unavailable")?;
            plan.host = Some(safety::Endpoint::parse(uri)?.host);
            plan.payload_digest = digest(uri.as_bytes());
            plan.target = Some(Target::Link { uri: uri.clone() });
            plan.effect = "Preparation only. Nothing opens or requests this URL.".into();
            plan.copy_card = Some(CopyCard {
                uri: Some(uri.clone()),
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
            let (proposed, folders) = local.ok_or("No account for the filing rule")?;
            let (rule, destination) = mute::add(proposed, row, folders)?;
            plan.payload_digest = digest(&serde_json::to_vec(&rule).map_err(|_| "Rule encoding")?);
            plan.destination = Some(destination);
            plan.mute_rule = Some(rule);
            plan.effect = "Save an exact local override for future messages, marked read. No deployment or retroactive mail changes. Invoice copies remain independent.".into();
        }
        Method::Keep => {
            plan.effect = "Keep this exact subscription. No external effect.".into();
        }
        Method::RemoveMute | Method::File | Method::StopFiling => unreachable!(),
    }
    Ok(plan)
}

/// Reviews `input` for one account and refuses it when anything has to stay out.
#[cfg(test)]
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

/// The actions, by position, that go against another one of `actions`. A list
/// that the user keeps gets no request. Of two requests that could reach one
/// list, or two changes to one filing rule, the earlier one stays. Each position
/// holds the copies of one request, or one account's own action.
/// `lifted` tells which **Keep** no longer applies to other accounts.
pub(crate) fn conflicts(
    actions: &[Vec<&ActionPlan>],
    lifted: impl Fn(&ActionPlan) -> bool,
) -> BTreeMap<usize, Reason> {
    let kept: Vec<_> = actions
        .iter()
        .flatten()
        .filter(|a| a.method == Method::Keep)
        .map(|a| (*a, lifted(a)))
        .collect();
    let mut lists: Vec<subscription_rules::List<'_>> = Vec::new();
    let mut conflicts = BTreeMap::new();
    let mut rules = BTreeSet::new();
    for (i, copies) in actions.iter().enumerate() {
        for action in copies {
            if let Some(filing) = &action.filing
                && !rules.insert((&action.account, &filing.id))
            {
                conflicts.insert(i, Reason::SameList);
            }
        }
        let requests = copies.iter().filter(|a| is_request(&a.method));
        let own: Vec<_> = requests.map(|a| (a.account.as_str(), a.list())).collect();
        let kept = own.iter().any(|(account, list)| {
            kept.iter().any(|(keep, lifted)| {
                (!lifted || keep.account == *account) && keep.list().overlaps(list)
            })
        });
        if kept {
            conflicts.insert(i, Reason::Kept);
        } else if (own.iter()).any(|(_, list)| lists.iter().any(|l| l.overlaps(list))) {
            conflicts.insert(i, Reason::SameList);
        } else {
            lists.extend(own.into_iter().map(|(_, list)| list));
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
        (&action.relayed, &action.shared, &action.lifted_keeps),
        &action.reaches,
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
                && a.relayed == plan.relayed
                && a.host == plan.host
                && (plan.filing.as_ref()).map_or(a.payload_digest == plan.payload_digest, |f| {
                    filing::approved(f, &a.payload_digest) && filing::waiting(state, id, f)
                })
                && a.target == plan.target
                && a.shared.as_ref() == plan.shared.as_ref().map(|s| &s.request)
                && a.lifted_keeps == plan.lifted_keeps
                && a.reaches == plan.reaches
        })
}
/// Records that the approved action `id` never ran.
pub(crate) fn record_not_sent(
    state: &mut AccountState,
    id: &str,
    reason: Reason,
    now: i64,
) -> Result<(), String> {
    state.unsubscribe.append(id, not_sent(reason, now))?;
    note_failure(state, id, reason, now);
    Ok(())
}
/// What an action says that Mailroom set aside for `reason`.
pub(crate) fn not_sent(reason: Reason, now: i64) -> Event {
    let source = match reason {
        Reason::Cancelled => Source::User,
        _ => Source::Mailroom,
    };
    Event {
        at: now,
        source,
        step: Step::NotSent,
    }
}
/// Notes on the filing rule of the action `id`, if it has one, why its change did
/// not happen. The user knows it when they stopped the change.
pub(crate) fn note_failure(state: &mut AccountState, id: &str, reason: Reason, now: i64) {
    let action = state.unsubscribe.actions.iter().find(|a| a.id == id);
    let rule = action.and_then(|a| Some(a.filing()?.0.to_owned()));
    if let Some(rule) = rule.filter(|_| reason != Reason::Cancelled) {
        filing::fail(state, &rule, reason, now);
    }
}
/// Adds `event` to the record `id`, whichever account's copy it was made for.
pub(crate) fn record_event(state: &mut AccountState, id: &str, event: Event) -> Result<(), String> {
    state.unsubscribe.append(id, event)
}
/// Adds `event` to a copy that may have got it since. Returns whether it was missing.
pub(crate) fn record_missing(state: &mut AccountState, id: &str, event: &Event) -> bool {
    let mut actions = state.unsubscribe.actions.iter_mut();
    let Some(action) = actions.find(|a| a.id == id && !a.events.contains(event)) else {
        return false;
    };
    action.events.push(event.clone());
    true
}
/// Whether the account holds a copy of a request that several accounts share.
pub(crate) fn holds_shared(state: &AccountState) -> bool {
    (state.unsubscribe.actions.iter()).any(|a| a.shared.is_some())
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
    if filing::replaceable(state, id).is_some() {
        return true;
    }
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
    if filing::take_back(state, id) {
        state.unsubscribe.actions.retain(|a| a.id != id);
        return Ok(());
    }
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
/// with a failed first one. The copies of a shared request get their ID and
/// their facts from `whole`, the receipt for all accounts together, so every
/// account records the same approval.
pub(crate) fn confirm(
    state: &mut AccountState,
    batch: &str,
    whole: &str,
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
    let approved = |facts: &str| Step::Approved {
        facts: facts.into(),
    };
    let known = [approved(receipt), approved(whole)];
    let mut events = state.unsubscribe.actions.iter().flat_map(|a| &a.events);
    if events.any(|e| known.contains(&e.step)) {
        return Err("Replayed review".into());
    }
    let mut ids = Vec::new();
    for (i, a) in preview.actions.iter().enumerate() {
        let (facts, id) = match &a.shared {
            Some(shared) => (whole, format!("{batch}/{whole}/shared/{}", shared.id)),
            None => (receipt, format!("{batch}/{receipt}/{i}")),
        };
        let id = digest(id.as_bytes());
        let event = |source, step| Event {
            at: now,
            source,
            step,
        };
        let mut events = vec![event(Source::User, approved(facts))];
        let mut earlier = None;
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
            Method::File | Method::StopFiling => {
                earlier = filing::replaced(state, a);
                if let Some(outcome) = filing::save(state, a) {
                    events.push(event(Source::Mailroom, Step::Filing { outcome }));
                }
            }
            _ => {}
        }
        state.unsubscribe.actions.push(Action {
            id: id.clone(),
            subscription: a.subscription.clone(),
            sender: a.sender.clone(),
            recipient: a.recipient.clone(),
            list_id: a.list_id.clone(),
            relayed: a.relayed.clone(),
            method: a.method.clone(),
            host: a.host.clone(),
            target: a.target.clone(),
            payload_digest: a.payload_digest.clone(),
            source_ids: a.source_ids.clone(),
            events,
            folder: None,
            earlier,
            shared: a.shared.as_ref().map(|s| s.request.clone()),
            lifted_keeps: a.lifted_keeps.clone(),
            reaches: a.reaches.clone(),
        });
        ids.push(id);
    }
    Ok(ids)
}
/// The owner's finding for an uncertain or interrupted unsubscribe action.
/// Nothing is sent again; an action recorded as not sent needs a fresh review.
pub(crate) fn resolve(
    state: &AccountState,
    id: &str,
    resolution: crate::send::Resolution,
) -> Result<Event, String> {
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
    Ok(Event::now(Source::User, step))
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
/// The note that the user has seen the problem with `id`, or leaves a request that
/// they stopped. An unknown outcome is settled with `resolve` instead. Dismissing
/// again adds nothing, because one dismissal can settle several requests.
pub(crate) fn dismiss(state: &AccountState, id: &str) -> Result<Option<Event>, String> {
    let mut actions = state.unsubscribe.actions.iter();
    if actions.any(|a| a.id == id && a.filing().is_some()) {
        // The filing rule itself shows what is left to do.
        return Ok(None);
    }
    let record = state
        .unsubscribe
        .record(id)
        .filter(|r| r.claim != Claim::OutcomeUnknown)
        .ok_or("Only an action that needs attention can be dismissed")?;
    if matches!(record.events.last(), Some(e) if e.step == Step::Dismissed) {
        return Ok(None);
    }
    if !record.needs_attention && !record.stopped() {
        return Err("Only an action that needs attention can be dismissed".into());
    }
    Ok(Some(Event::now(Source::User, Step::Dismissed)))
}
