//! **Quiet the inbox**: rules that file one list's future mail and leave it unread.
//! This module holds what the user chose, what Mailroom last saw at the provider,
//! and the plan for each change. `subscription_rules` turns that into a status.
use super::{
    ActionPlan, Aggregate, Event, Method, Reason, Source, Status, Step, Target,
    candidates::{self, Candidate},
    digest, mute, subscription_rules,
};
use crate::{
    acquisition::{Provider, synthetic::trial},
    census::{AccountState, Direction, HeaderRecord, MessageRecord, folder_provisioning},
    rules::composition::{
        ForeignDest, Refusal,
        filing::{self as script, Change, Existing, ListRule},
        parse_foreign, strip,
    },
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The script that holds the user's own rules, and Mailroom's marked ones.
pub(crate) const SCRIPT: &str = "Open-Xchange";
const SUGGESTED: &str = "Newsletters";

/// Where the user wants the list's mail.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    /// The full folder path, or the Gmail label.
    pub destination: String,
    /// Whether Mailroom may create the folder.
    #[serde(default)]
    pub create: bool,
    /// Whether the rule may run before an existing one that sends the list elsewhere.
    #[serde(default)]
    pub exception: bool,
}

/// Who changes the rule at the provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Manager {
    Mailroom,
    /// The user does it in the provider's settings.
    User,
}

/// The filing of one list at one address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filing {
    pub subscription: String,
    pub sender: String,
    pub recipient: String,
    /// The `List-Id` header.
    pub list_id: String,
    pub manager: Manager,
    /// The rule the user wants. `None` means that they want it gone.
    pub wanted: Option<ListRule>,
    /// Mailroom's rule as it last was at the provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<Installed>,
    /// A change that started and has no answer. Only a check settles it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unanswered: Option<Unanswered>,
    /// Why the last change did not happen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<Failed>,
    /// What the user says they did in the provider's settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recorded: Option<Recorded>,
    /// Whether the rule takes the place of an older mute once it runs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub replaces_mute: bool,
    /// Digests of the user's own rules that name the same list and address, from when
    /// Mailroom's rule had its marks or was not there yet. Such a rule is not
    /// Mailroom's own without its marks.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub similar: BTreeSet<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Installed {
    pub rule: ListRule,
    pub since: i64,
    /// The last check that reached the provider.
    pub checked_at: i64,
    pub found: Found,
}
/// How the last check found an installed rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum Found {
    Unchanged,
    /// Someone changed it. `text` is empty when Mailroom cannot read the rule back.
    Edited {
        text: String,
    },
    Missing,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unanswered {
    pub at: i64,
    /// The approved action it belongs to.
    pub action: String,
    /// The rule afterwards. `None` means that it goes.
    pub rule: Option<ListRule>,
}
/// The rule that the user set up, or `None` once they removed it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recorded {
    pub at: i64,
    pub rule: Option<ListRule>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Failed {
    pub at: i64,
    pub(crate) reason: Reason,
}
/// What one approved action did to the filing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Only the choice is saved, on this Mac.
    Saved,
    /// The provider confirmed the active rule.
    Active,
    Stopped,
    NoAnswer,
}

/// What happened to a folder that Mailroom was to create for a rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderOutcome {
    Created,
    NotCreated,
    /// Mailroom asked for the folder, and nothing says whether it is there.
    NoAnswer,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FolderResult {
    pub at: i64,
    pub name: String,
    pub outcome: FolderOutcome,
}
/// The filing before an approved change to its choice, if there was one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Earlier {
    pub filing: Option<Box<Filing>>,
}

/// How rules get to an account's provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub(crate) enum Access {
    Mailroom {
        /// Whether Mailroom knows the rules at the provider as they are now.
        rules_current: bool,
        live_writes: bool,
    },
    /// The made-up mailbox. It has no other rules and contacts nothing.
    MadeUp,
    User,
}

/// Why a list cannot be filed as asked. Nothing changes then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub(crate) enum Obstacle {
    /// The mail names no single list.
    ListUnknown,
    /// The mail does not prove which address received it, or recent mail of the list
    /// names several.
    RecipientUnknown,
    /// An alias service delivers the mail to the login. Only its own headers name
    /// the alias and the list, and Mailroom writes no rule for those yet.
    Relayed,
    /// Saved messages of the list look like receipts.
    Receipts {
        count: usize,
    },
    DestinationInvalid,
    DestinationMissing,
    AlreadyActive,
    /// Mailroom has not read the provider's rules, or they changed since.
    RulesUnchecked,
    /// The provider runs no script that Mailroom can add a rule to.
    NoActiveRules,
    /// The provider's rules cannot count delivery records, which the rule needs.
    RulesUnsupported,
    /// An existing rule already does this.
    AlreadyFiled {
        rule: String,
    },
    /// An existing rule files the list's mail in `folder`, or keeps it in the inbox
    /// without one. An exception for this list changes no other mail.
    RuleElsewhere {
        rule: String,
        folder: Option<String>,
    },
    /// Mailroom cannot tell what an existing rule does with the list's mail.
    Unverifiable {
        rule: Option<String>,
    },
    /// The rule at the provider is not the one Mailroom wrote.
    Edited,
    /// One of the user's rules stands before Mailroom's exceptions at the provider, so
    /// an exception could come too late.
    ExceptionBlocked,
    /// These rules of the user stand after Mailroom's rules at the provider and could
    /// act on the list's mail. A new rule of Mailroom would take that mail away from them.
    RuleBehind {
        rules: Vec<String>,
    },
    OutcomeUnknown,
    NothingToStop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanStep {
    /// Mailroom writes the rule at the provider.
    Activate,
    /// Mailroom only saves the choice, because live writes are off.
    Save,
    /// The user follows the steps in the provider's settings.
    Guide,
    /// Mailroom takes its rule out at the provider.
    Remove,
    /// Nothing is at the provider, so only the saved choice goes.
    Discard,
}
/// Where the next message goes once the rule is gone, as far as Mailroom knows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "to", rename_all = "snake_case")]
pub enum NextMail {
    /// Unless one of the rules in `may_act` files the message first.
    Inbox {
        may_act: Vec<String>,
    },
    Folder {
        folder: String,
        rule: String,
    },
    Unknown,
}
/// What a filing action would do, as the review shows it.
#[derive(Clone, Debug, Serialize)]
pub struct FilingPlan {
    pub id: String,
    pub step: PlanStep,
    /// What the user asked for. `None` stops the filing.
    pub choice: Option<Choice>,
    /// The rule afterwards. `None` means that it goes.
    pub rule: Option<ListRule>,
    /// Mailroom's rule at the provider now.
    pub installed: Option<ListRule>,
    pub create_folder: bool,
    /// The user's own rules that may file some of the mail first.
    pub may_act_first: Vec<String>,
    pub replaces_mute: bool,
    pub next_mail: Option<NextMail>,
    pub guide: Option<Guide>,
    /// The digest of the user's own rules, as Mailroom checked them.
    pub existing: Option<String>,
}
impl FilingPlan {
    /// Whether it changes something at the provider.
    pub(crate) fn contacts_provider(&self) -> bool {
        matches!(self.step, PlanStep::Activate | PlanStep::Remove)
    }
    pub(crate) fn change(&self) -> Change {
        Change {
            id: self.id.clone(),
            from: self.installed.clone(),
            to: self.rule.clone(),
            existing: self.existing.clone(),
        }
    }
}
/// Exact steps in the provider's own settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Guide {
    pub provider: Provider,
    /// Text for the provider's own field for the match, when it has a single one.
    pub query: Option<String>,
    pub list_id: String,
    pub recipient: String,
    pub destination: String,
    /// Where the filter that the user set up files the mail now, when that changes.
    pub previous_destination: Option<String>,
    pub steps: Vec<GuideStep>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GuideStep {
    OpenFilterSettings,
    CreateDestination,
    CreateFilter,
    MatchList,
    MatchRecipient,
    FileInDestination,
    SkipInbox,
    LeaveUnread,
    SaveFilter,
    FindFilter,
    /// From `previous_destination` to `destination`, in the filter that exists.
    ChangeDestination,
    DeleteFilter,
}

/// Which list at which address, from a row or from a filing whose mail is gone.
struct List<'a> {
    subscription: &'a str,
    sender: &'a str,
    recipient: &'a str,
    list_id: &'a str,
}
/// One rule per list and address, whatever name the list gives itself.
fn rule_id(list_id: &str, recipient: &str) -> String {
    let list = subscription_rules::list_identifier(list_id).unwrap_or(list_id);
    let key = digest(format!("{}\0{recipient}", list.to_ascii_lowercase()).as_bytes());
    format!("user.file.{}", &key[..16])
}
fn list_rule(list: &List<'_>, folder: &str, exception: bool) -> Result<ListRule, Obstacle> {
    Ok(ListRule {
        id: rule_id(list.list_id, list.recipient),
        list_id: matchable(list.list_id).ok_or(Obstacle::ListUnknown)?,
        recipient: list.recipient.into(),
        folder: folder.into(),
        exception,
    })
}
/// The part of a `List-Id` header that a rule can match: the identifier in brackets at
/// its end, or the whole header when it has no brackets.
fn matchable(header: &str) -> Option<String> {
    let identifier = subscription_rules::list_identifier(header).filter(|id| script::plain(id))?;
    let bracketed = format!("<{identifier}>");
    if header.trim_end().ends_with(&bracketed) {
        return Some(bracketed);
    }
    (header.trim() == identifier).then(|| identifier.into())
}
fn received(state: &AccountState) -> impl Iterator<Item = (&String, &MessageRecord)> {
    state.census.folders.iter().flat_map(|(name, folder)| {
        let messages = folder.messages.values();
        messages
            .filter(|m| m.headers.direction == Direction::Received)
            .map(move |m| (name, m))
    })
}
/// The folders Mailroom knows to exist, without the inbox.
pub(crate) fn folders(state: &AccountState, provider: Provider) -> BTreeSet<String> {
    let mut folders: BTreeSet<String> = if provider == Provider::Gmail {
        received(state)
            .flat_map(|(_, m)| &m.gmail_labels)
            .filter(|l| !l.starts_with('\\') && !l.eq_ignore_ascii_case("INBOX"))
            .cloned()
            .collect()
    } else {
        let created = state.folder_provisioning.history.iter();
        let created = created
            .filter(|op| op.status == folder_provisioning::Status::Complete)
            .filter(|op| !scanned_after(state, provider, op.finished_at))
            .flat_map(|op| &op.plan.logical_leaves);
        (state.census.folders.keys().chain(created))
            .filter(|f| {
                !f.eq_ignore_ascii_case("INBOX")
                    && *f != crate::acquisition::takeout::TAKEOUT_FOLDER
            })
            .cloned()
            .collect()
    };
    let filings = state.unsubscribe.filings.values();
    let installed = filings
        .filter_map(|f| f.installed.as_ref())
        .filter(|i| !scanned_after(state, provider, Some(i.since)));
    folders.extend(installed.map(|i| i.rule.folder.clone()));
    folders
}
/// Whether a complete scan ended after `at`, so its folder list is the newer one. A
/// later scan that did not finish takes no folder away.
fn scanned_after(state: &AccountState, provider: Provider, at: Option<i64>) -> bool {
    provider == Provider::MailboxOrg
        && (state.census.last_completed_at).is_some_and(|scan| at.is_none_or(|at| at < scan))
}
/// The provider's script as Mailroom last read it, while it runs.
fn saved_script(state: &AccountState) -> Option<&[u8]> {
    let baseline = state.sieve.last_successful.as_ref()?;
    let active = baseline.names.iter().any(|n| n.active && n.name == SCRIPT);
    let body = baseline.bodies.iter().find(|b| b.name == SCRIPT)?;
    active.then_some(body.bytes.as_slice())
}
/// The script with the user's own rules, which the made-up mailbox has too.
fn host(state: &AccountState, access: Access) -> Option<&[u8]> {
    match access {
        Access::MadeUp => Some(trial::RULES.as_bytes()),
        _ => saved_script(state),
    }
}
/// How `rule` changes at the provider.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Move {
    /// It comes to a place where it did not stand before.
    Added,
    /// It stays where it is and gets another folder.
    Kept,
    Gone,
}
/// What the user's own rules do with mail that `rule` matches, judged at the place where
/// the rule stands after `change`, and the digest of both.
fn existing(
    state: &AccountState,
    access: Access,
    rule: &ListRule,
    change: Move,
) -> Result<(Existing, String), Obstacle> {
    let host = host(state, access).ok_or(Obstacle::NoActiveRules)?;
    let unclear = |_| Obstacle::Unverifiable { rule: None };
    let segment = (change != Move::Gone).then_some(rule.exception);
    let place = script::place(host, SCRIPT, segment).map_err(unclear)?;
    let samples: Vec<&HeaderRecord> = received(state)
        .map(|(_, m)| &m.headers)
        .filter(|h| rule.matches(h))
        .collect();
    let rules = || parse_foreign(&place.own, SCRIPT).map_err(unclear);
    let existing = match place.before {
        // The rules behind it never saw this mail.
        Some(before) if change == Move::Kept => rules()?.first(before).existing(&samples),
        Some(before) if rule.exception && before > 0 => return Err(Obstacle::ExceptionBlocked),
        None => rules()?.existing(&samples),
        Some(before) => {
            let all = rules()?.existing(&samples);
            // One rule files all of this mail, and only an exception to it can help. The
            // rules in front decide for themselves too.
            let front = rules()?.first(before).existing(&samples);
            if matches!(all, Existing::Files { .. }) || !matches!(front, Existing::Passes { .. }) {
                return Ok((all, place.digest()));
            }
            let behind = rules()?.acting(before, rule);
            if !behind.is_empty() {
                return Err(Obstacle::RuleBehind { rules: behind });
            }
            all
        }
    };
    Ok((existing, place.digest()))
}
/// The user's own rules in `host` that name the list and address of `rule`.
fn similar(host: &[u8], rule: &ListRule) -> BTreeSet<String> {
    let texts = script::unmarked(host, SCRIPT, rule).unwrap_or_default();
    texts.iter().map(|text| script::digest(text)).collect()
}
/// Mailroom's rule `id` in the script it last read.
fn own_rule(state: &AccountState, id: &str) -> Result<Option<script::FoundRule>, Refusal> {
    saved_script(state).map_or(Ok(None), |host| script::find(host, SCRIPT, id))
}
fn receipts(state: &AccountState, rule: &ListRule) -> usize {
    let evidenced = state.invoices.evidenced();
    received(state)
        .map(|(_, m)| &m.headers)
        .filter(|h| rule.matches(h))
        .filter(|h| {
            crate::invoice::receipt_subject(&h.subject)
                || (h.message_id_hash.as_ref()).is_some_and(|id| evidenced.contains(id.as_str()))
        })
        .count()
}

/// Whether Mailroom can file this row's mail, given the right rules at the provider.
pub(super) fn can_file(row: &Candidate) -> Result<(), Obstacle> {
    if row.relayed.is_some() {
        return Err(Obstacle::Relayed);
    }
    if row.recipient_evidence != candidates::PROVEN_RECIPIENT
        || !row.single_delivery
        || !script::plain(&row.recipient)
    {
        return Err(Obstacle::RecipientUnknown);
    }
    (row.list_id.as_deref())
        .and_then(matchable)
        .map(|_| ())
        .ok_or(Obstacle::ListUnknown)
}

/// Exactly what `method` would do. `row` is missing when the list's mail is gone.
pub(super) fn plan(
    state: &AccountState,
    provider: Provider,
    access: Access,
    subscription: &str,
    row: Option<&Candidate>,
    choice: Option<&Choice>,
) -> Result<ActionPlan, Obstacle> {
    let filings = &state.unsubscribe.filings;
    let saved = filings.values().find(|f| f.subscription == subscription);
    let list = match (row, saved) {
        (Some(row), _) if choice.is_some() => {
            can_file(row)?;
            List {
                subscription: &row.id,
                sender: &row.sender,
                recipient: &row.recipient,
                list_id: row.list_id.as_deref().ok_or(Obstacle::ListUnknown)?,
            }
        }
        (_, Some(filing)) => List {
            subscription: &filing.subscription,
            sender: &filing.sender,
            recipient: &filing.recipient,
            list_id: &filing.list_id,
        },
        (_, None) => return Err(Obstacle::NothingToStop),
    };
    let id = rule_id(list.list_id, list.recipient);
    let filing = filings.get(&id);
    let step = match choice {
        Some(choice) => file(state, provider, access, &list, filing, choice)?,
        None => stop(
            state,
            provider,
            access,
            filing.ok_or(Obstacle::NothingToStop)?,
        )?,
    };
    let folder = |rule: &Option<ListRule>| rule.as_ref().map(|r| r.folder.clone());
    Ok(ActionPlan {
        subscription: list.subscription.into(),
        account: state.census.account.as_str().into(),
        sender: list.sender.into(),
        recipient: list.recipient.into(),
        list_id: Some(list.list_id.into()),
        relayed: None,
        source: row.map(|r| r.source.clone()).unwrap_or_default(),
        header_digest: row.map(|r| r.header_digest.clone()).unwrap_or_default(),
        method: if choice.is_some() {
            Method::File
        } else {
            Method::StopFiling
        },
        host: None,
        payload_digest: approved_digest(&step),
        role: row.map(|r| r.role.clone()).unwrap_or_default(),
        destination: folder(&step.rule),
        effect: effect(&step, &list),
        copy_card: None,
        mute_rule: None,
        source_ids: row.map(|r| r.source_ids.clone()).unwrap_or_default(),
        target: Some(Target::Filing {
            rule: step.id.clone(),
            choice: step.choice.clone(),
        }),
        // A rule runs in one mailbox. The other accounts of an alias keep their mail.
        shared: None,
        lifted_keeps: Vec::new(),
        reaches: None,
        proven_until: None,
        filing: Some(step),
    })
}
pub(super) fn approved_digest(plan: &FilingPlan) -> String {
    digest(&serde_json::to_vec(plan).unwrap_or_default())
}
/// Whether the user approved `plan` under `digest`. A folder that they let Mailroom
/// create may exist by now, because another rule of the batch needed it too. A folder
/// that is gone since the review was never approved.
pub(super) fn approved(plan: &FilingPlan, digest: &str) -> bool {
    let reviewed = FilingPlan {
        create_folder: true,
        ..plan.clone()
    };
    approved_digest(plan) == digest || approved_digest(&reviewed) == digest
}
/// Whether the filing still waits for the approved action `id`. The user can forget
/// the choice or make a newer one while an interrupted batch waits.
pub(super) fn waiting(state: &AccountState, id: &str, plan: &FilingPlan) -> bool {
    let mut actions = state.unsubscribe.actions.iter();
    let latest = actions.rfind(|a| a.filing().is_some_and(|(rule, _)| rule == plan.id));
    latest.is_some_and(|a| a.id == id)
        && (state.unsubscribe.filings.get(&plan.id)).is_some_and(|f| f.wanted == plan.rule)
}
fn file(
    state: &AccountState,
    provider: Provider,
    access: Access,
    list: &List<'_>,
    filing: Option<&Filing>,
    choice: &Choice,
) -> Result<FilingPlan, Obstacle> {
    let folder = choice.destination.as_str();
    if folder != folder.trim()
        || !script::plain(folder)
        || folder.eq_ignore_ascii_case("INBOX")
        || folder_provisioning::ExactName::new(folder).is_err()
    {
        return Err(Obstacle::DestinationInvalid);
    }
    let mut rule = list_rule(list, folder, false)?;
    let count = receipts(state, &rule);
    if count > 0 {
        return Err(Obstacle::Receipts { count });
    }
    let installed = settled(filing)?.cloned();
    let known = folders(state, provider).contains(folder);
    if !known && !choice.create && access != Access::User {
        return Err(Obstacle::DestinationMissing);
    }
    let mut plan = FilingPlan {
        id: rule.id.clone(),
        step: PlanStep::Activate,
        choice: Some(choice.clone()),
        rule: None,
        installed: installed.clone(),
        create_folder: !known,
        may_act_first: vec![],
        replaces_mute: state.unsubscribe.mutes.contains_key(list.subscription),
        next_mail: None,
        guide: None,
        existing: None,
    };
    match access {
        // Mailroom's own rule would run beside the user's.
        Access::User if installed.is_some() => return Err(Obstacle::RulesUnchecked),
        Access::User => {
            plan.step = PlanStep::Guide;
            let there = filing.and_then(Filing::set_up);
            plan.guide = Some(guide(provider, there, Some(&rule), !known));
        }
        Access::Mailroom {
            live_writes: false, ..
        } => {
            // The rules decide about an exception once Mailroom can activate this one.
            plan.step = PlanStep::Save;
            plan.create_folder = false;
        }
        Access::Mailroom {
            rules_current: false,
            ..
        } => return Err(Obstacle::RulesUnchecked),
        Access::MadeUp | Access::Mailroom { .. } => {
            let change = match &installed {
                Some(installed) if !installed.exception => Move::Kept,
                _ => Move::Added,
            };
            let (existing, own) = existing(state, access, &rule, change)?;
            let announced = (state.sieve.last_successful.as_ref())
                .and_then(|baseline| baseline.capabilities.get("SIEVE"));
            let supported = announced.is_some_and(|extensions| script::supported(extensions));
            if !supported && access != Access::MadeUp {
                return Err(Obstacle::RulesUnsupported);
            }
            plan.existing = Some(own);
            if installed.is_none() && !matches!(own_rule(state, &rule.id), Ok(None)) {
                return Err(Obstacle::Edited);
            }
            match existing {
                Existing::Passes { may_act } => plan.may_act_first = may_act,
                Existing::Unclear { rule } => {
                    return Err(Obstacle::Unverifiable { rule: Some(rule) });
                }
                Existing::Files { rule: other, to } => {
                    let there = match to {
                        ForeignDest::Folder { name } => Some(name),
                        _ => None,
                    };
                    if there.as_deref() == Some(folder) {
                        return Err(Obstacle::AlreadyFiled { rule: other });
                    }
                    if !choice.exception {
                        return Err(Obstacle::RuleElsewhere {
                            rule: other,
                            folder: there,
                        });
                    }
                    rule.exception = true;
                    plan.existing = Some(self::existing(state, access, &rule, Move::Added)?.1);
                }
            }
        }
    }
    let there = match filing {
        Some(f) if access == Access::User => f.set_up(),
        _ => installed.as_ref(),
    };
    // The rule files into a folder that is gone, so the folder is created again.
    if there == Some(&rule) && (known || access == Access::User) {
        if filing.is_some_and(|f| f.wanted.as_ref() == Some(&rule)) {
            return Err(Obstacle::AlreadyActive);
        }
        // The user takes back a stop or another destination before it happened.
        if access != Access::User {
            plan.step = PlanStep::Save;
        }
    }
    plan.rule = Some(rule);
    Ok(plan)
}
fn stop(
    state: &AccountState,
    provider: Provider,
    access: Access,
    filing: &Filing,
) -> Result<FilingPlan, Obstacle> {
    let installed = settled(Some(filing))?;
    let there = installed.or(filing.set_up());
    let rule = there.or(filing.wanted.as_ref());
    let rule = rule.ok_or(Obstacle::NothingToStop)?;
    let muted = state.unsubscribe.mutes.contains_key(&filing.subscription);
    // The user's own rules decide where the mail goes next, so the stop runs only
    // while they are the ones in the review.
    let (others, own) = match access {
        Access::MadeUp
        | Access::Mailroom {
            rules_current: true,
            ..
        } => existing(state, access, rule, Move::Gone).ok(),
        _ => None,
    }
    .unzip();
    let step = match (filing.manager, access) {
        _ if there.is_none() => PlanStep::Discard,
        (Manager::User, _) => PlanStep::Guide,
        (_, Access::User) => PlanStep::Guide,
        // Without a current check, nothing says what the user's own rules are.
        (_, Access::Mailroom { live_writes, .. }) if !live_writes || own.is_none() => {
            PlanStep::Save
        }
        _ => PlanStep::Remove,
    };
    let next_mail = match others {
        _ if muted || workspace_rules(host(state, access)) => NextMail::Unknown,
        Some(Existing::Passes { may_act }) => NextMail::Inbox { may_act },
        Some(Existing::Files { rule, to }) => match to {
            ForeignDest::Folder { name } => NextMail::Folder { folder: name, rule },
            _ => NextMail::Inbox { may_act: vec![] },
        },
        _ => NextMail::Unknown,
    };
    Ok(FilingPlan {
        id: rule.id.clone(),
        step,
        choice: None,
        rule: None,
        installed: installed.cloned(),
        create_folder: false,
        may_act_first: vec![],
        replaces_mute: false,
        next_mail: Some(next_mail),
        guide: (step == PlanStep::Guide).then(|| guide(provider, Some(rule), None, false)),
        existing: own,
    })
}
/// Whether the script also holds rules from Mailroom's rule workspace.
fn workspace_rules(host: Option<&[u8]>) -> bool {
    host.and_then(|host| strip(host, SCRIPT).ok())
        .is_none_or(|(_, found)| found.block || found.include.is_some())
}
impl Filing {
    /// Names the list the way `Candidate::list_key` does.
    pub(crate) fn list_key(&self) -> String {
        subscription_rules::List {
            subscription: &self.subscription,
            sender: &self.sender,
            recipient: &self.recipient,
            list_id: Some(&self.list_id),
            relayed: None,
            former: None,
        }
        .key()
    }
    /// The rule that the user says they set up in the provider's settings.
    fn set_up(&self) -> Option<&ListRule> {
        self.recorded.as_ref()?.rule.as_ref()
    }
    /// Whether the user says they removed the rule in the provider's settings.
    fn taken_out(&self) -> bool {
        let recorded = self.recorded.as_ref().is_some_and(|r| r.rule.is_none());
        self.manager == Manager::User && self.wanted.is_none() && recorded
    }
    /// Whether the list is filed or should be.
    fn in_force(&self) -> bool {
        let runs = (self.installed.as_ref()).is_some_and(|i| i.found != Found::Missing);
        // A stop that did not happen yet leaves the rule in place.
        let there = self.unanswered.is_some() || self.set_up().is_some() || runs;
        self.wanted.is_some() || there && !self.taken_out()
    }
    /// Mailroom's rule and its start, when the last check found it running and
    /// unchanged.
    pub(crate) fn runs(&self) -> Option<(&ListRule, i64)> {
        let installed = self.installed.as_ref()?;
        (installed.found == Found::Unchanged).then_some((&installed.rule, installed.since))
    }
}
/// Mailroom's rule at the provider, unless its state there is open.
fn settled(filing: Option<&Filing>) -> Result<Option<&ListRule>, Obstacle> {
    let Some(filing) = filing else {
        return Ok(None);
    };
    if filing.unanswered.is_some() {
        return Err(Obstacle::OutcomeUnknown);
    }
    match &filing.installed {
        Some(Installed {
            found: Found::Edited { .. },
            ..
        }) => Err(Obstacle::Edited),
        Some(Installed {
            found: Found::Unchanged,
            rule,
            ..
        }) => Ok(Some(rule)),
        _ => Ok(None),
    }
}
/// The steps from the filter that the user set up, `there`, to `wanted`. One of them
/// has to be given. A second filter would leave the first one filing.
fn guide(
    provider: Provider,
    there: Option<&ListRule>,
    wanted: Option<&ListRule>,
    create: bool,
) -> Guide {
    use GuideStep::*;
    let rule = wanted.or(there).expect("a rule to guide to");
    let steps = if wanted.is_some() {
        let first = [OpenFilterSettings]
            .into_iter()
            .chain(create.then_some(CreateDestination));
        let rest: &[GuideStep] = match provider {
            _ if there.is_some() => &[FindFilter, ChangeDestination, SaveFilter],
            Provider::Gmail => &[
                CreateFilter,
                MatchList,
                FileInDestination,
                SkipInbox,
                LeaveUnread,
                SaveFilter,
            ],
            Provider::MailboxOrg => &[
                CreateFilter,
                MatchList,
                MatchRecipient,
                FileInDestination,
                LeaveUnread,
                SaveFilter,
            ],
        };
        first.chain(rest.iter().copied()).collect()
    } else {
        vec![OpenFilterSettings, FindFilter, DeleteFilter]
    };
    let list = rule.list_id.trim_matches(['<', '>']);
    let exact = searchable(list) && searchable(&rule.recipient);
    Guide {
        provider,
        query: (provider == Provider::Gmail && exact)
            .then(|| format!("list:({list}) deliveredto:({})", rule.recipient)),
        list_id: list.into(),
        recipient: rule.recipient.clone(),
        destination: rule.folder.clone(),
        previous_destination: (there.filter(|t| t.folder != rule.folder)).map(|t| t.folder.clone()),
        steps,
    }
}
/// Whether Gmail's search takes `value` as one name. It has operators, but no way to
/// escape them, and it does not say how it splits any other text.
fn searchable(value: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "._-+@".contains(c);
    value.contains('.')
        && value.chars().all(plain)
        && value.starts_with(|c: char| c.is_ascii_alphanumeric())
        && value.ends_with(|c: char| c.is_ascii_alphanumeric())
}
fn effect(plan: &FilingPlan, list: &List<'_>) -> String {
    let mail = format!(
        "future mail of {} to {}",
        subscription_rules::list_identifier(list.list_id).unwrap_or(list.list_id),
        list.recipient
    );
    let Some(rule) = &plan.rule else {
        return match plan.step {
            PlanStep::Remove => format!(
                "Remove Mailroom's rule that files {mail} at the provider. Mail that was already filed stays where it is."
            ),
            PlanStep::Guide => format!(
                "Nothing changes at the provider until the person removes the rule for {mail} in its settings."
            ),
            PlanStep::Save => format!(
                "Save the wish to stop filing {mail}. The rule keeps running until Mailroom can remove it and the person approves that."
            ),
            _ => {
                format!("Forget the saved choice to file {mail}. Nothing changes at the provider.")
            }
        };
    };
    let folder = &rule.folder;
    match plan.step {
        PlanStep::Activate => {
            let create = if plan.create_folder {
                format!("Create the folder {folder:?}. ")
            } else {
                String::new()
            };
            let order = if rule.exception {
                " The rule runs before the existing ones, as an exception for this list only."
            } else {
                ""
            };
            format!(
                "{create}Activate a rule at the provider that files {mail} in {folder:?} and leaves it unread.{order}"
            )
        }
        PlanStep::Guide => {
            let previous = (plan.guide.as_ref()).and_then(|g| g.previous_destination.as_ref());
            match previous {
                Some(previous) => format!(
                    "Nothing changes at the provider until the person changes the rule for {mail} in its settings from {previous:?} to {folder:?}."
                ),
                None => format!(
                    "Nothing changes at the provider until the person sets up a rule in its settings that files {mail} in {folder:?}."
                ),
            }
        }
        _ => format!(
            "Save the choice to file {mail} in {folder:?}. Nothing changes at the provider."
        ),
    }
}

/// The filing that `action` is about to replace. Only the latest action for a rule
/// can be taken back, so the older ones let go of theirs.
pub(super) fn replaced(state: &mut AccountState, action: &ActionPlan) -> Option<Earlier> {
    let id = &action.filing.as_ref()?.id;
    for older in &mut state.unsubscribe.actions {
        if older.filing().is_some_and(|(rule, _)| rule == id) {
            older.earlier = None;
        }
    }
    let filing = state.unsubscribe.filings.get(id).cloned();
    Some(Earlier {
        filing: filing.map(Box::new),
    })
}
/// The rule of the choice `id` and what it replaced, while nothing followed it.
pub(super) fn replaceable<'a>(state: &'a AccountState, id: &str) -> Option<(&'a str, &'a Earlier)> {
    let action = state.unsubscribe.actions.iter().find(|a| a.id == id)?;
    let (rule, choice) = action.filing()?;
    let earlier = action.earlier.as_ref()?;
    let same = match (state.unsubscribe.filings.get(rule), &earlier.filing) {
        (Some(now), before) => {
            let recorded = before.as_ref().and_then(|f| f.recorded.as_ref());
            now.unanswered.is_none()
                && now.recorded.as_ref() == recorded
                && now.wanted.as_ref().map(|r| &r.folder) == choice.map(|c| &c.destination)
        }
        // The choice went with this action, and not because the user forgot it later.
        (None, Some(_)) => action.events.iter().any(|e| {
            e.source == Source::Mailroom
                && e.step
                    == Step::Filing {
                        outcome: Outcome::Stopped,
                    }
        }),
        (None, None) => false,
    };
    same.then_some((rule, earlier))
}
/// Puts back what the choice `id` replaced. What the last check found stays.
pub(super) fn take_back(state: &mut AccountState, id: &str) -> bool {
    let Some((rule, earlier)) = replaceable(state, id) else {
        return false;
    };
    let (rule, earlier) = (rule.to_owned(), earlier.filing.clone());
    let filings = &mut state.unsubscribe.filings;
    let now = filings.remove(&rule);
    if let Some(mut filing) = earlier {
        if let Some(now) = now {
            filing.installed = now.installed;
            filing.unanswered = None;
        }
        filings.insert(rule, *filing);
    }
    true
}
/// Saves the approved choice. Returns what is final without the provider.
pub(super) fn save(state: &mut AccountState, action: &ActionPlan) -> Option<Outcome> {
    let plan = action.filing.as_ref()?;
    let filings = &mut state.unsubscribe.filings;
    if plan.step == PlanStep::Discard {
        filings.remove(&plan.id);
        return Some(Outcome::Stopped);
    }
    let filing = filings.entry(plan.id.clone()).or_insert_with(|| Filing {
        subscription: action.subscription.clone(),
        sender: action.sender.clone(),
        recipient: action.recipient.clone(),
        list_id: action.list_id.clone().unwrap_or_default(),
        manager: Manager::Mailroom,
        wanted: None,
        installed: None,
        unanswered: None,
        failed: None,
        recorded: None,
        replaces_mute: false,
        similar: BTreeSet::new(),
    });
    filing.wanted.clone_from(&plan.rule);
    filing.failed = None;
    filing.replaces_mute = plan.replaces_mute;
    filing.manager = match plan.step {
        PlanStep::Guide => Manager::User,
        _ => Manager::Mailroom,
    };
    (!plan.contacts_provider()).then_some(Outcome::Saved)
}
/// Notes, before Mailroom contacts the provider, that a change is on its way.
pub(crate) fn begin(state: &mut AccountState, action: &str, plan: &FilingPlan, now: i64) {
    let rule = plan.installed.as_ref().or(plan.rule.as_ref());
    let own = (saved_script(state).zip(rule)).map(|(host, rule)| similar(host, rule));
    if let Some(filing) = state.unsubscribe.filings.get_mut(&plan.id) {
        filing.unanswered = Some(Unanswered {
            at: now,
            action: action.into(),
            rule: plan.rule.clone(),
        });
        filing.similar = own.unwrap_or_default();
    }
}
/// Notes that the change certainly did not reach the provider.
pub(crate) fn not_begun(state: &mut AccountState, id: &str) {
    if let Some(filing) = state.unsubscribe.filings.get_mut(id) {
        filing.unanswered = None;
    }
}
pub(super) fn fail(state: &mut AccountState, id: &str, reason: Reason, now: i64) {
    if let Some(filing) = state.unsubscribe.filings.get_mut(id) {
        filing.failed = Some(Failed { at: now, reason });
    }
}
/// Notes what happened to the folder `name` that the approved action `entry` needs.
pub(crate) fn note_folder(
    state: &mut AccountState,
    entry: &str,
    result: Option<(&str, FolderOutcome)>,
    now: i64,
) {
    let mut actions = state.unsubscribe.actions.iter_mut();
    if let Some(action) = actions.find(|a| a.id == entry) {
        action.folder = result.map(|(name, outcome)| FolderResult {
            at: now,
            name: name.into(),
            outcome,
        });
    }
}
/// The folders that Mailroom asked for without learning whether they are there.
pub(crate) fn unclear_folders(state: &AccountState) -> BTreeSet<String> {
    let folders = state
        .unsubscribe
        .actions
        .iter()
        .filter_map(|a| a.folder.as_ref());
    let unclear = folders.filter(|f| f.outcome == FolderOutcome::NoAnswer);
    unclear.map(|f| f.name.clone()).collect()
}
/// Settles every unclear result for the folder `name` with the provider's folder list.
pub(crate) fn settle_folder(state: &mut AccountState, name: &str, there: bool, now: i64) {
    let folders = state
        .unsubscribe
        .actions
        .iter_mut()
        .filter_map(|a| a.folder.as_mut());
    for folder in folders.filter(|f| f.name == name && f.outcome == FolderOutcome::NoAnswer) {
        folder.at = now;
        folder.outcome = if there {
            FolderOutcome::Created
        } else {
            FolderOutcome::NotCreated
        };
    }
}
/// What the approved action `entry` did, when no check of the provider says it.
pub(crate) fn finish(
    state: &mut AccountState,
    entry: &str,
    outcome: Outcome,
    now: i64,
) -> Result<(), String> {
    let event = Event {
        at: now,
        source: match outcome {
            Outcome::Active | Outcome::Stopped => Source::Provider,
            _ => Source::Mailroom,
        },
        step: Step::Filing { outcome },
    };
    state.unsubscribe.append(entry, event)
}

/// Compares every filing with the provider's active script. `host` is `None` when
/// the script with the user's rules is missing or does not run. A rule is Mailroom's
/// own only when Mailroom put it there or tried to. The choice alone proves nothing.
pub(crate) fn observe(state: &mut AccountState, at: i64, host: Option<&[u8]>) {
    let mut filings = std::mem::take(&mut state.unsubscribe.filings);
    let mut closed = Vec::new();
    filings.retain(|id, filing| {
        if filing.manager == Manager::User && filing.installed.is_none() {
            return true;
        }
        let attempted = filing.unanswered.take();
        let was_there = filing.installed.is_some();
        let mut there = host.map_or(Ok(None), |host| script::find(host, SCRIPT, id));
        // Both name the same list and address.
        let ours = (filing.installed.as_ref().map(|i| &i.rule))
            .or(attempted.as_ref().and_then(|a| a.rule.as_ref()));
        if let (Some(rule), Some(host)) = (ours, host) {
            match &there {
                Ok(Some(_)) => filing.similar = similar(host, rule),
                // Without its marks the rule can still run, so only the user can end it.
                Ok(None) => {
                    let exception = rule.exception;
                    there = script::unmarked(host, SCRIPT, rule).map(|texts| {
                        let mut texts = texts.into_iter();
                        texts
                            .find(|text| !filing.similar.contains(&script::digest(text)))
                            .map(|text| script::FoundRule { text, exception })
                    });
                }
                Err(_) => {}
            }
        }
        let gone = there == Ok(None);
        let Filing {
            installed, wanted, ..
        } = &*filing;
        let own = match &there {
            Ok(Some(there)) => [
                installed.as_ref().map(|i| &i.rule),
                attempted.as_ref().and_then(|a| a.rule.as_ref()),
            ]
            .into_iter()
            .flatten()
            .find(|rule| there.is(rule))
            .cloned(),
            _ => None,
        };
        let since = match installed {
            Some(i) if own.as_ref() == Some(&i.rule) && i.found == Found::Unchanged => i.since,
            _ => attempted.as_ref().map_or(at, |a| a.at),
        };
        let expected = (installed.as_ref().map(|i| i.rule.clone()))
            .or_else(|| attempted.as_ref().and_then(|a| a.rule.clone()));
        filing.installed = match (own, there) {
            (Some(rule), _) => Some((rule, Found::Unchanged)),
            (None, Ok(None)) if wanted.is_none() || installed.is_none() => None,
            (None, Ok(None)) => expected.map(|rule| (rule, Found::Missing)),
            (None, Ok(Some(there))) => {
                expected.map(|rule| (rule, Found::Edited { text: there.text }))
            }
            (None, Err(_)) => expected.map(|rule| {
                let text = String::new();
                (rule, Found::Edited { text })
            }),
        }
        .map(|(rule, found)| Installed {
            rule,
            since,
            checked_at: at,
            found,
        });
        // Mailroom's rule no longer runs either once somebody edited it, so only its
        // absence settles a stop.
        let is = |rule: &Option<ListRule>| match rule {
            Some(rule) => filing.runs().is_some_and(|(there, _)| there == rule),
            None => gone,
        };
        let done = is(&filing.wanted);
        if let Some(attempted) = attempted {
            let step = match (is(&attempted.rule), &attempted.rule) {
                (true, Some(_)) => Step::Filing {
                    outcome: Outcome::Active,
                },
                (true, None) => Step::Filing {
                    outcome: Outcome::Stopped,
                },
                (false, _) => Step::NotSent,
            };
            if step == Step::NotSent {
                let edited = (filing.installed.as_ref())
                    .is_some_and(|i| matches!(i.found, Found::Edited { .. }));
                filing.failed = Some(Failed {
                    at,
                    reason: if edited {
                        Reason::Changed
                    } else {
                        Reason::ServerUnreachable
                    },
                });
            }
            closed.push((attempted.action, step));
        } else if was_there && gone && filing.wanted.is_none() {
            // The user took the rule out at the provider while the stop was waiting.
            let stopped = Step::Filing {
                outcome: Outcome::Stopped,
            };
            closed.extend(latest_action(&state.unsubscribe, id).map(|stop| (stop, stopped)));
        }
        if done {
            filing.failed = None;
        }
        filing.wanted.is_some() || filing.installed.is_some()
    });
    state.unsubscribe.filings = filings;
    for (action, step) in closed {
        let event = Event {
            at,
            source: Source::Provider,
            step,
        };
        let _ = state.unsubscribe.append(&action, event);
    }
    replace_mutes(state, at, |f| f.runs().is_some());
}
/// `observe` for the script that Mailroom last read.
pub(crate) fn observe_saved(state: &mut AccountState, at: i64) {
    let host = saved_script(state).map(<[u8]>::to_vec);
    observe(state, at, host.as_deref());
}
/// Takes out each older mute whose list a running rule files now.
fn replace_mutes(state: &mut AccountState, at: i64, runs: impl Fn(&Filing) -> bool) {
    let filings = state.unsubscribe.filings.values_mut();
    let replaced: Vec<_> = filings
        .filter(|f| f.replaces_mute && runs(f))
        .map(|f| {
            f.replaces_mute = false;
            f.subscription.clone()
        })
        .collect();
    for subscription in replaced {
        // An edited mute stays, and the user still sees it.
        if mute::remove(state, &subscription).is_err() {
            continue;
        }
        let records = state.unsubscribe.records().into_iter();
        let muted = records
            .rev()
            .find(|r| r.entry.subscription == subscription && r.entry.status == Status::Muted);
        if let Some(muted) = muted {
            let event = Event {
                at,
                source: Source::Mailroom,
                step: Step::RuleRemoved,
            };
            let _ = state.unsubscribe.append(&muted.entry.id, event);
        }
    }
}
/// Checks the rules of the made-up mailbox. A change without an answer did happen.
pub(crate) fn check_made_up(state: &mut AccountState, at: i64) -> Result<(), Refusal> {
    let mut host = trial::RULES.to_owned();
    for (id, filing) in &state.unsubscribe.filings {
        let there = match &filing.unanswered {
            Some(attempted) => attempted.rule.as_ref(),
            None => filing.installed.as_ref().map(|i| &i.rule),
        };
        let change = Change {
            id: id.clone(),
            from: None,
            to: there.map(trial::at_provider),
            existing: None,
        };
        host = script::apply(host.as_bytes(), SCRIPT, &change)?;
    }
    observe(state, at, Some(host.as_bytes()));
    Ok(())
}
/// Applies `plan` in the made-up mailbox, which has no provider.
pub(crate) fn make_up(state: &mut AccountState, plan: &FilingPlan, now: i64) {
    let filings = &mut state.unsubscribe.filings;
    match (&plan.rule, filings.get_mut(&plan.id)) {
        (Some(rule), Some(filing)) => {
            filing.installed = Some(Installed {
                rule: rule.clone(),
                since: now,
                checked_at: now,
                found: Found::Unchanged,
            });
            replace_mutes(state, now, |f| f.installed.is_some());
        }
        (None, _) => {
            filings.remove(&plan.id);
        }
        _ => {}
    }
}
/// The latest action for the rule `id`.
fn latest_action(aggregate: &Aggregate, id: &str) -> Option<String> {
    let mut actions = aggregate.actions.iter();
    let latest = actions.rfind(|a| a.filing().is_some_and(|(rule, _)| rule == id));
    latest.map(|a| a.id.clone())
}
/// Saves that the user set up the rule in the provider's settings, or removed it.
pub(crate) fn record(state: &mut AccountState, id: &str, now: i64) -> Result<(), String> {
    let filing = (state.unsubscribe.filings.get_mut(id))
        .filter(|f| f.manager == Manager::User)
        .ok_or("Only a rule in the provider's own settings can be recorded")?;
    let removed = filing.wanted.is_none() && !filing.taken_out();
    filing.recorded = Some(Recorded {
        at: now,
        rule: filing.wanted.clone(),
    });
    if filing.wanted.is_some() {
        replace_mutes(state, now, |f| {
            f.manager == Manager::User && f.recorded.as_ref().is_some_and(|r| r.rule == f.wanted)
        });
    }
    if removed {
        // The time has to outlast the filing, which the user can forget.
        if let Some(stop) = latest_action(&state.unsubscribe, id) {
            let event = Event {
                at: now,
                source: Source::User,
                step: Step::Filing {
                    outcome: Outcome::Stopped,
                },
            };
            state.unsubscribe.append(&stop, event)?;
        }
    }
    Ok(())
}
/// Stops tracking a rule that Mailroom cannot change. It stays at the provider.
pub(crate) fn forget(state: &mut AccountState, id: &str) -> Result<(), String> {
    let filings = &mut state.unsubscribe.filings;
    let open = filings.get(id).is_some_and(|f| {
        f.unanswered.is_none()
            && (f.manager == Manager::User
                || (f.installed.as_ref()).is_some_and(|i| i.found != Found::Unchanged))
    });
    if !open {
        return Err("Only a rule that Mailroom does not control can be forgotten".into());
    }
    filings.remove(id);
    Ok(())
}
/// Whether `list` is filed or should be, and when a rule for it last stopped.
pub(super) fn standing(
    aggregate: &Aggregate,
    list: &subscription_rules::List<'_>,
) -> (bool, Option<i64>) {
    let Some(id) = (list.list_id).map(|list_id| rule_id(list_id, list.recipient)) else {
        return (false, None);
    };
    let filed = (aggregate.filings.get(&id)).is_some_and(Filing::in_force);
    let stopped = Step::Filing {
        outcome: Outcome::Stopped,
    };
    let own = (aggregate.actions.iter()).filter(|a| a.filing().is_some_and(|(rule, _)| rule == id));
    let stops = own.flat_map(|a| &a.events).filter(|e| e.step == stopped);
    (filed, stops.map(|e| e.at).max())
}
/// When the user last chose where `list` goes, while it is filed or should be.
pub(super) fn filed_since(
    aggregate: &Aggregate,
    list: &subscription_rules::List<'_>,
) -> Option<i64> {
    let id = rule_id(list.list_id?, list.recipient);
    aggregate.filings.get(&id).filter(|f| f.in_force())?;
    let mut actions = aggregate.actions.iter().rev();
    let chosen = actions
        .find(|a| a.method == Method::File && a.filing().is_some_and(|(rule, _)| rule == id))?;
    Some(chosen.events.first()?.at)
}

/// The user's own rules that can act on this mail before the installed `rule` does, or
/// nothing when Mailroom cannot tell.
fn may_act_first(state: &AccountState, access: Access, rule: &ListRule) -> Option<Vec<String>> {
    match existing(state, access, rule, Move::Kept).ok()?.0 {
        Existing::Passes { may_act } => Some(may_act),
        Existing::Files { rule, .. } | Existing::Unclear { rule } => Some(vec![rule]),
    }
}
/// Everything the screens show about filing in one account.
pub(crate) fn view(
    state: &AccountState,
    provider: Provider,
    access: Access,
    access_ended: bool,
    rows: &[Candidate],
) -> serde_json::Value {
    let failed_check = (state.sieve.latest.as_ref())
        .filter(|a| a.failure.is_some())
        .and_then(|a| i64::try_from(a.finished_at?).ok());
    let rules: Vec<_> = state.unsubscribe.filings.iter().map(|(id, filing)| {
        let check_failed_at = (filing.installed.as_ref())
            .and_then(|i| failed_check.filter(|at| *at >= i.checked_at));
        let unseen = check_failed_at.is_some() || access_ended && filing.installed.is_some();
        let missing = access != Access::MadeUp && destination_missing(state, provider, filing);
        let status = subscription_rules::filing_status(filing, missing);
        let covered: Vec<_> = rows
            .iter()
            .filter(|r| (r.list_id.as_deref()).is_some_and(|l| rule_id(l, &r.recipient) == *id))
            .map(|r| &r.id)
            .collect();
        let there = filing.installed.as_ref().map(|i| &i.rule).or(filing.set_up());
        let shown = filing.wanted.as_ref().or(there);
        serde_json::json!({
            "id": id,
            "subscription": filing.subscription,
            "subscriptions": covered,
            "sender": filing.sender,
            "recipient": filing.recipient,
            "list_id": filing.list_id,
            "list_key": filing.list_key(),
            "manager": filing.manager,
            "status": status,
            "needs_attention": subscription_rules::filing_needs_attention(filing, status, unseen),
            "destination": filing.wanted.as_ref().map(|r| &r.folder),
            "installed": filing.installed.as_ref().map(|i| serde_json::json!({
                "destination": i.rule.folder,
                "exception": i.rule.exception,
                "since": i.since,
                "checked_at": i.checked_at,
                "check_failed_at": check_failed_at,
                "found": i.found,
                "expected": i.rule.text(),
                "may_act_first": may_act_first(state, access, &i.rule),
            })),
            "unanswered_since": filing.unanswered.as_ref().map(|a| a.at),
            "failed": filing.failed,
            "recorded": filing.recorded.as_ref().map(|r| serde_json::json!({
                "at": r.at,
                "destination": r.rule.as_ref().map(|r| &r.folder),
            })),
            "guide": shown
                .filter(|_| filing.manager == Manager::User)
                .map(|rule| {
                    let known = folders(state, provider).contains(&rule.folder);
                    guide(provider, there, filing.wanted.as_ref(), !known)
                }),
            "arrivals": filing.installed.as_ref().map(|i| arrivals(state, provider, i)),
            "activity": activity(state, id),
        })
    }).collect();
    serde_json::json!({
        "access": access,
        "access_ended": access_ended,
        "last_checked_at": state.sieve.last_successful.as_ref().map(|b| b.observed_at),
        "last_check_failed": state.sieve.latest.as_ref().is_some_and(|a| a.failure.is_some()),
        "folders": folders(state, provider),
        "suggested": SUGGESTED,
        "rules": rules,
    })
}
/// Whether a newer complete scan no longer finds the folder that the rule files into.
fn destination_missing(state: &AccountState, provider: Provider, filing: &Filing) -> bool {
    provider == Provider::MailboxOrg
        && (filing.runs()).is_some_and(|(rule, _)| !folders(state, provider).contains(&rule.folder))
}
/// Where the list's mail since the activation is now. This does not prove that the
/// rule put it there.
fn arrivals(state: &AccountState, provider: Provider, installed: &Installed) -> serde_json::Value {
    let later: Vec<_> = received(state)
        .filter(|(_, m)| installed.rule.matches(&m.headers))
        .filter(|(_, m)| candidates::arrival(m).is_some_and(|at| at >= installed.since))
        .collect();
    let filed: Vec<_> = (later.iter())
        .filter(|(folder, _)| **folder == installed.rule.folder)
        .collect();
    serde_json::json!({
        "in_destination": filed.len(),
        "unread_in_destination": filed.iter().filter(|(_, m)| m.flags_observed && !candidates::seen(m)).count(),
        "in_inbox": later.iter().filter(|(f, m)| candidates::in_inbox(provider, f, m)).count(),
        "newest": filed.iter().filter_map(|(_, m)| candidates::arrival(m)).max(),
    })
}
fn activity(state: &AccountState, id: &str) -> Vec<serde_json::Value> {
    let actions = state.unsubscribe.actions.iter().rev();
    actions
        .filter(|a| a.filing().is_some_and(|(rule, _)| rule == id))
        .filter_map(|a| report(state, a))
        .collect()
}
/// What one approved change to a filing rule asked for and did.
pub(crate) fn report(
    state: &AccountState,
    action: &super::events::Action,
) -> Option<serde_json::Value> {
    let (id, choice) = action.filing()?;
    let last = action.events.last()?;
    let filing = state.unsubscribe.filings.get(id);
    let unanswered = filing.and_then(|f| Some(f.unanswered.as_ref()?.action.as_str()));
    Some(serde_json::json!({
        "id": action.id,
        "method": action.method,
        "destination": choice.map(|c| &c.destination),
        "approved_at": action.events[0].at,
        "at": last.at,
        "folder": action.folder,
        "outcome": match &last.step {
            // The user says so. No check proved it.
            Step::Filing { outcome: Outcome::Stopped } if last.source == Source::User => "recorded".into(),
            Step::Filing { outcome } => serde_json::json!(outcome),
            Step::NotSent => "not_run".into(),
            _ if state.unsubscribe.not_started.contains(&action.id) => "waiting".into(),
            _ if unanswered == Some(action.id.as_str()) => "no_answer".into(),
            // Mailroom closed before it contacted the provider.
            _ => "not_run".into(),
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gmail_search_is_offered_only_when_it_finds_exactly_this_list() {
        let query = |list_id: &str, recipient: &str| {
            let rule = ListRule {
                id: "user.file.offers".into(),
                list_id: list_id.into(),
                recipient: recipient.into(),
                folder: "Newsletters".into(),
                exception: false,
            };
            let guide = guide(Provider::Gmail, None, Some(&rule), true);
            assert_eq!(guide.recipient, recipient, "the values stay visible");
            guide.query
        };
        assert_eq!(
            query("<offers.shop.example>", "me+shop@gmail.example").unwrap(),
            "list:(offers.shop.example) deliveredto:(me+shop@gmail.example)"
        );
        for list in [
            "<offers.shop.example) OR in:(anywhere>",
            "<offers shop.example>",
            "<-offers.shop.example>",
            "<offers.shop.example*>",
            "<offers>",
        ] {
            assert_eq!(query(list, "me@gmail.example"), None, "{list}");
        }
        let odd = query("<offers.shop.example>", "\"me} OR {x\"@gmail.example");
        assert_eq!(odd, None);
    }
}
