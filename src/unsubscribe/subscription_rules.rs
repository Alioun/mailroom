//! The subscription rules: what a record proves about its action, which lists an
//! unsettled request blocks, what mail that arrives after a request means, and
//! which lists are worth suggesting for review.
//! They work from saved facts and the time they are given, and contact no one.
use super::filing::{Filing, Found, Manager};
use super::{
    Entry, Event, Method, Record, Status, Step,
    events::{Origin, SavedList},
};
use crate::send::{Resolution, smtp};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const DAY_SECONDS: i64 = 86400;
/// How long a sender may take to process an accepted request.
const GRACE_SECONDS: i64 = 14 * DAY_SECONDS;
/// A suggestion looks at the inbox mail of this period.
pub(super) const WINDOW_SECONDS: i64 = 90 * DAY_SECONDS;
/// At least one of those messages must have arrived this recently.
const RECENT_SECONDS: i64 = 30 * DAY_SECONDS;
const MIN_MESSAGES: usize = 5;
const MIN_DATES: usize = 3;
/// How long before the page loads the lists the last complete scan may have
/// ended. A scan is the check for changes that a review needs.
const SCAN_SECONDS: i64 = 15 * 60;

/// The list a report row stands for.
#[derive(Clone, Copy)]
pub(super) struct List<'a> {
    pub subscription: &'a str,
    pub sender: &'a str,
    pub recipient: &'a str,
    /// The `List-Id` header, when the messages carry exactly one.
    pub list_id: Option<&'a str>,
    /// Where the mail came from, when a relay delivered it.
    pub relayed: Option<&'a Origin>,
    /// The subscription that earlier records name for this relayed mail.
    pub former: Option<&'a str>,
}
impl<'a> List<'a> {
    /// The address and the `List-Id` header that the sender uses. The headers of
    /// relayed mail name the account's login instead, and any list or none.
    pub(super) fn sent_to(&self) -> (&'a str, Option<&'a str>) {
        match self.relayed {
            Some(origin) => (&origin.alias, origin.list_id.as_deref()),
            None => (self.recipient, self.list_id),
        }
    }
    fn identifiers(&self) -> Vec<&'a str> {
        self.sent_to().1.map_or(vec![], list_identifiers)
    }
    pub(super) fn identifier(&self) -> Option<&'a str> {
        self.sent_to().1.and_then(list_identifier)
    }
    /// Whether both rows prove that they stand for one list.
    fn same_as(&self, other: &List<'_>) -> bool {
        self.identifier().is_some()
            && self.identifier() == other.identifier()
            && self.sent_to().0 == other.sent_to().0
    }
    /// Whether what the user decided for `self` also holds for `other`. A row
    /// without an identifier matches only itself.
    pub(super) fn covers(&self, other: &List<'_>) -> bool {
        self.subscription == other.subscription
            || self.former == Some(other.subscription)
            || other.former == Some(self.subscription)
            || self.same_as(other)
    }
    /// Whether `earlier` may be a record of this relayed mail from before Mailroom
    /// saved where such mail came from.
    fn may_continue(&self, earlier: &List<'_>) -> bool {
        self.relayed.is_some()
            && earlier.relayed.is_none()
            && self.sender == earlier.sender
            && (self.recipient, self.list_id) == (earlier.recipient, earlier.list_id)
    }
    /// Names the list at its address the same way in every account. Two rows share
    /// a key exactly when one covers the other.
    pub(super) fn key(&self) -> String {
        match self.identifier() {
            Some(identifier) => super::digest(
                &serde_json::to_vec(&(identifier, self.sent_to().0)).expect("List key encoding"),
            ),
            None => self.subscription.to_owned(),
        }
    }
    /// Whether requests to both rows could ask one list twice. A row that names
    /// several lists could stand for each of them. Without exactly one, it could
    /// also stand for any list from its sender to its address.
    pub(super) fn overlaps(&self, other: &List<'_>) -> bool {
        let theirs = other.identifiers();
        let shared = (self.identifiers().iter()).any(|id| !id.is_empty() && theirs.contains(id));
        let unproven = self.identifier().is_none() || other.identifier().is_none();
        self.sent_to().0 == other.sent_to().0 && (shared || unproven && self.sender == other.sender)
            || self.may_continue(other)
            || other.may_continue(self)
    }
}

/// The identifier in a `List-Id` header without the name shown before it, which
/// senders change freely. A header that names several lists has none.
pub(crate) fn list_identifier(header: &str) -> Option<&str> {
    match list_identifiers(header)[..] {
        [identifier] if !identifier.is_empty() => Some(identifier),
        _ => None,
    }
}

/// Every identifier in a `List-Id` header. The name before one may hold commas
/// and angle brackets in quotes. Text after an identifier can name another list,
/// and so can text before a comma that no name follows or that looks like an
/// identifier itself. An unclosed quote could hide an identifier, so such a
/// header has none.
pub(super) fn list_identifiers(header: &str) -> Vec<&str> {
    if !header.contains(['<', '>']) {
        return header.split(',').map(str::trim).collect();
    }
    // `parts` holds the text before each comma since the last identifier.
    let (mut found, mut parts, mut from) = (vec![], Vec::<&str>::new(), 0);
    let (mut start, mut quoted, mut escaped) = (None, false, false);
    for (at, c) in header.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '<' if !quoted => start = Some(at + 1),
            '>' if !quoted => {
                let Some(open) = start.take() else { continue };
                let unnamed = header[from..open - 1].trim().is_empty();
                found.extend(parts.drain(..).filter(|p| unnamed || is_bare(p)));
                found.push(header[open..at].trim());
                from = at + 1;
            }
            ',' if !quoted && start.is_none() => {
                parts.push(header[from..at].trim());
                from = at + 1;
            }
            _ => {}
        }
    }
    parts.push(header[from..].trim());
    found.extend(parts.into_iter().filter(|p| !p.is_empty()));
    if quoted { vec![] } else { found }
}
/// Whether `text` could be an identifier that lacks its angle brackets.
fn is_bare(text: &str) -> bool {
    text.contains('.') && !text.contains(|c: char| c.is_whitespace() || c == '"')
}

/// The list a record stands for: the one it names, or else the row whose
/// messages still reproduce the saved subscription.
fn own_list<'l>(record: &'l Record, lists: &'l [List<'_>]) -> Option<List<'l>> {
    match &record.list {
        Some(list) => Some(list.list(&record.entry.subscription, &record.entry.sender_key)),
        None => {
            let named = record.entry.subscription.as_str();
            let own = lists.iter().find(|l| l.subscription == named).copied();
            // The record can be about any of the relayed lists it stood for.
            own.or_else(|| {
                let one = lists.iter().find(|l| l.former == Some(named))?;
                Some(List {
                    subscription: named,
                    relayed: None,
                    former: None,
                    ..*one
                })
            })
        }
    }
}

/// Whether `method` asks the sender to stop, now or once the user sends the draft.
pub(crate) fn is_request(method: &Method) -> bool {
    matches!(
        method,
        Method::OneClick | Method::LocalMail | Method::MailAppPreparation
    )
}

/// Whether an action ends a list at the sender, by a request or by the user's own hand.
pub(crate) fn stops(method: &Method) -> bool {
    is_request(method) || *method == Method::BrowserPreparation
}

/// What Mailroom knows about a filing rule. A saved rule, an active one and a
/// message that arrived in the folder stay three different claims, so `Active`
/// says nothing about where any message went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FilingStatus {
    /// Only in Mailroom. No rule runs at the provider.
    Saved,
    /// The last check found Mailroom's rule in the script that the provider runs.
    Active,
    /// An older version of the rule runs, and the user wants another one.
    ChangePending,
    /// The rule runs, and the user wants it gone. Mailroom never sends this later.
    StopPending,
    /// A change got no answer. Only a check of the provider settles it.
    OutcomeUnknown,
    /// The rule at the provider is not the one Mailroom wrote.
    Edited,
    Missing,
    /// The rule runs, but its folder is gone.
    DestinationMissing,
    /// The user has yet to set up the rule in the provider's settings.
    NeedsSetup,
    /// The user says that they set it up. Nothing proves it.
    SetUpUnverified,
    NeedsRemoval,
    RemovedUnverified,
}
pub(super) fn filing_status(filing: &Filing, destination_missing: bool) -> FilingStatus {
    use FilingStatus::*;
    let wanted = filing.wanted.as_ref();
    if filing.unanswered.is_some() {
        return OutcomeUnknown;
    }
    if filing.manager == Manager::User {
        let recorded = filing.recorded.as_ref().map(|r| r.rule.as_ref());
        return match (wanted, recorded == Some(wanted)) {
            (Some(_), true) => SetUpUnverified,
            (Some(_), false) => NeedsSetup,
            (None, true) => RemovedUnverified,
            (None, false) => NeedsRemoval,
        };
    }
    let Some(installed) = &filing.installed else {
        return Saved;
    };
    match installed.found {
        Found::Edited { .. } => Edited,
        Found::Missing => Missing,
        Found::Unchanged if wanted.is_none() => StopPending,
        Found::Unchanged if wanted != Some(&installed.rule) => ChangePending,
        Found::Unchanged if destination_missing => DestinationMissing,
        Found::Unchanged => Active,
    }
}
/// Whether a problem or a step is left for the user. `unseen` says that Mailroom
/// activated a rule and could not see it since: the last check failed, or the
/// provider ended the access. The status stays what the last successful check found.
pub(super) fn filing_needs_attention(filing: &Filing, status: FilingStatus, unseen: bool) -> bool {
    use FilingStatus::*;
    let settled = matches!(status, Saved | Active | SetUpUnverified | RemovedUnverified);
    !settled || filing.failed.is_some() || unseen
}

/// When an approved action runs, lowest first, across all accounts. What the
/// user can undo comes before requests, which nobody can recall. Local choices
/// take effect with the saved approval, so nothing waits for them.
pub(crate) fn turn(method: &Method) -> u8 {
    if is_request(method) { 1 } else { 0 }
}

/// Why Mailroom set an action aside. The batch journal and the screens carry the
/// code, and `subscription-wording.ts` words each one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Reason {
    /// The list, its link or its message differs from what the user reviewed.
    Changed,
    /// The list does not offer this action.
    Unavailable,
    /// The user set the list to **Keep**, in the meantime or in the same batch.
    Kept,
    /// A request with an unknown outcome may already have reached the list.
    EarlierRequest,
    /// Another action already asks this list to stop.
    SameList,
    /// An account in recovery may hold an earlier request, or is the one acted on.
    AccountRecovering,
    ScanIncomplete,
    LiveWritesOff,
    /// Mailroom sends no real request until the user has tried these screens.
    TrialPending,
    /// The user's mail server did not accept the sign-in.
    SignInFailed,
    /// The user's mail server could not be reached.
    ServerUnreachable,
    /// No sending test proves that the user's mail server accepts the receiving
    /// address as sender, or the server has refused it since.
    SenderUnproven,
    /// The user stopped the batch.
    Cancelled,
    ApprovalExpired,
    /// Mailroom could not save every approval, so the batch never started.
    NotSaved,
}

/// What a failed message says about every other message through the same server.
pub(crate) fn server_problem(outcome: &smtp::Outcome) -> Option<Reason> {
    use smtp::Stage::*;
    match outcome {
        smtp::Outcome::NotSent { stage: Auth, .. } => Some(Reason::SignInFailed),
        smtp::Outcome::NotSent {
            stage: Connect | Tls | Greeting | Ehlo | StartTls,
            ..
        } => Some(Reason::ServerUnreachable),
        _ => None,
    }
}

/// Whether Mailroom started a request and cannot tell how it ended.
pub(crate) fn outcome_unknown(entry: &Entry) -> bool {
    matches!(entry.status, Status::Intent | Status::Uncertain)
}

/// What is known about the list a record stands for.
#[derive(Clone, Debug)]
struct Covered {
    sender: String,
    list: Option<SavedList>,
}
impl Covered {
    fn of(record: &Record, lists: &[List<'_>]) -> Self {
        Self {
            sender: record.entry.sender_key.clone(),
            list: own_list(record, lists).map(|own| SavedList {
                recipient: own.recipient.into(),
                list_id: own.list_id.map(Into::into),
                relayed: own.relayed.cloned(),
            }),
        }
    }
    fn overlaps(&self, list: &List<'_>) -> bool {
        match &self.list {
            Some(own) => own.list("", &self.sender).overlaps(list),
            // Only the sender is known, so any of its lists could be meant.
            None => self.sender == list.sender,
        }
    }
}

/// A request with an unknown outcome.
#[derive(Clone, Debug)]
pub(crate) struct Unsettled {
    pub id: String,
    covered: Covered,
}
impl Unsettled {
    /// Whether another request to `list`, in any account, could repeat this one.
    pub(super) fn blocks(&self, list: &List<'_>) -> bool {
        self.covered.overlaps(list)
    }
}

/// An earlier choice about a list: **Keep**, or a request.
#[derive(Clone, Debug)]
pub(crate) struct Choice {
    pub id: String,
    covered: Covered,
}
impl Choice {
    /// Whether a request to `list`, in any account, would meet this choice.
    pub(super) fn covers(&self, list: &List<'_>) -> bool {
        self.covered.overlaps(list)
    }
    /// The address that the sender uses for the list, when it is known.
    pub(crate) fn address(&self) -> Option<&str> {
        (self.covered.list.as_ref()).map(|own| own.list("", &self.covered.sender).sent_to().0)
    }
}

/// The lists in `history` that the user keeps.
pub(crate) fn kept(history: &[Record]) -> Vec<Choice> {
    choices(history, keep_in_force)
}
/// The requests in `history` that may have reached their list.
pub(crate) fn requested(history: &[Record]) -> Vec<Choice> {
    choices(history, |r| {
        is_request(&r.entry.method)
            && r.entry.status != Status::NotSent
            && r.claim != Claim::NotStarted
    })
}
fn choices(history: &[Record], which: impl Fn(&Record) -> bool) -> Vec<Choice> {
    history
        .iter()
        .filter(|r| which(r))
        .map(|r| Choice {
            id: r.entry.id.clone(),
            covered: Covered::of(r, &[]),
        })
        .collect()
}

/// The requests in `history` with an unknown outcome.
pub(super) fn unsettled(history: &[Record], lists: &[List<'_>]) -> Vec<Unsettled> {
    history
        .iter()
        .filter(|r| outcome_unknown(&r.entry))
        .map(|r| Unsettled {
            id: r.entry.id.clone(),
            covered: Covered::of(r, lists),
        })
        .collect()
}

/// What a record proves about its action, and no more. The workbench words each
/// one in `subscription-wording.ts`. None of them proves removal from a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[serde(rename_all = "snake_case")]
pub enum Claim {
    /// The list operator's server answered with success.
    Acknowledged,
    /// It answered 202: it took the request and has yet to process it.
    AcceptedForProcessing,
    /// It pointed to another address, which Mailroom never follows.
    Redirected,
    Refused,
    ServerError,
    /// The user's mail server took responsibility for the request by email.
    MailAccepted,
    /// The user's mail server refused the message, so it was not submitted.
    MailRejected,
    /// The user's mail server refused the login before it saw the message.
    SignInFailed,
    /// An older version only pretended to send the request.
    Simulated,
    NotSent,
    /// The batch journal proves that the approved request never started.
    NotStarted,
    OutcomeUnknown,
    MarkedSent,
    MarkedNotSent,
    LinkPrepared,
    /// Nothing confirms that the mail app opened the draft.
    DraftPrepared,
    /// Any other choice that was prepared and changed nothing.
    Prepared,
    DraftOpened,
    Kept,
    KeepCleared,
    /// Saved in Mailroom. Nothing proves that the provider runs the rule.
    RuleSaved,
    RuleRemoved,
}
impl Claim {
    pub(super) fn of(entry: &Entry) -> Self {
        match entry.resolved {
            Some(Resolution::Sent) => return Self::MarkedSent,
            Some(Resolution::NotSent) => return Self::MarkedNotSent,
            None => {}
        }
        match entry.status {
            Status::Intent | Status::Uncertain => Self::OutcomeUnknown,
            Status::HttpObserved => match entry.http_status {
                None | Some(..200) => Self::OutcomeUnknown,
                Some(202) => Self::AcceptedForProcessing,
                Some(200..300) => Self::Acknowledged,
                Some(300..400) => Self::Redirected,
                Some(400..500) => Self::Refused,
                Some(500..) => Self::ServerError,
            },
            Status::Submitted => match entry.smtp {
                Some(smtp::Outcome::Accepted { .. }) => Self::MailAccepted,
                _ => Self::OutcomeUnknown,
            },
            Status::MailHandoff => Self::Simulated,
            Status::NotSent => match entry.smtp {
                Some(smtp::Outcome::NotSent {
                    stage: smtp::Stage::Auth,
                    code: Some(_),
                }) => Self::SignInFailed,
                Some(
                    smtp::Outcome::Rejected { .. }
                    | smtp::Outcome::NotSent {
                        stage: smtp::Stage::Mail | smtp::Stage::Rcpt | smtp::Stage::Data,
                        code: Some(_),
                    },
                ) => Self::MailRejected,
                _ => Self::NotSent,
            },
            Status::Prepared => match entry.method {
                Method::BrowserPreparation => Self::LinkPrepared,
                Method::MailAppPreparation => Self::DraftPrepared,
                _ => Self::Prepared,
            },
            Status::HandedOff => Self::DraftOpened,
            Status::Kept => Self::Kept,
            Status::KeepCleared => Self::KeepCleared,
            Status::Muted => Self::RuleSaved,
            Status::MuteRemoved => Self::RuleRemoved,
        }
    }
    /// Whether a problem or a step is left for the user. A redirect counts,
    /// because the server never confirmed the request. So do a link and a draft,
    /// because the user finishes them. What the user recorded does not.
    pub(super) fn needs_attention(self) -> bool {
        matches!(
            self,
            Self::Redirected
                | Self::Refused
                | Self::ServerError
                | Self::MailRejected
                | Self::SignInFailed
                | Self::NotSent
                | Self::LinkPrepared
                | Self::DraftPrepared
                | Self::DraftOpened
                | Self::OutcomeUnknown
        )
    }
    /// Whether an answer turned the request down. That keeps the list out of
    /// suggestions until the user dismisses it. A request that never went out
    /// does not.
    pub(super) fn is_rejection(self) -> bool {
        matches!(
            self,
            Self::Redirected | Self::Refused | Self::ServerError | Self::MailRejected
        )
    }
}

/// Whether the record is a **Keep** that still holds. One saved before Mailroom
/// kept events appears in the history and has no effect.
pub(crate) fn keep_in_force(record: &Record) -> bool {
    record.claim == Claim::Kept && !record.earlier
}

/// Every **Keep** in force for the list that `kept` names.
pub(super) fn keeps_like(history: &[Record], kept: &Record) -> Vec<String> {
    history
        .iter()
        .filter(|r| keep_in_force(r) && shares_list(r, kept))
        .map(|r| r.entry.id.clone())
        .collect()
}
fn shares_list(record: &Record, other: &Record) -> bool {
    own_list(record, &[])
        .zip(own_list(other, &[]))
        .is_some_and(|(a, b)| a.covers(&b))
}
/// Whether the list that `record` names is `list`.
pub(super) fn names(record: &Record, list: &List<'_>) -> bool {
    own_list(record, &[]).is_some_and(|own| own.covers(list))
}

/// Whether the record proves that the sender or the user's mail server
/// accepted the request. The user's own report is no proof.
fn accepted(claim: Claim) -> bool {
    matches!(
        claim,
        Claim::Acknowledged | Claim::AcceptedForProcessing | Claim::MailAccepted
    )
}

/// A message of the list, as follow-up sees it.
#[derive(Clone, Copy)]
pub(super) struct Arrival<'a> {
    pub identity: &'a str,
    /// When the provider received it, if that is known.
    pub at: Option<i64>,
    /// Whether it is in the inbox now.
    pub inbox: bool,
    /// When the user saved the filing rule in force for the list in the account
    /// that holds the message.
    pub filed_since: Option<i64>,
}

/// When the user saved the filing rule in force for `list`, given the records of
/// one account.
pub(super) fn filed_since(history: &[Record], lists: &[List<'_>], list: &List<'_>) -> Option<i64> {
    let mut rules =
        (history.iter().rev()).filter(|r| matches!(r.claim, Claim::RuleSaved | Claim::RuleRemoved));
    rules
        .find(|r| own_list(r, lists).is_some_and(|own| own.covers(list)))
        .filter(|r| r.claim == Claim::RuleSaved)
        .map(|r| r.entry.time)
}

/// What the mail since a request means for the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[serde(rename_all = "snake_case")]
pub enum FollowUp {
    NoRequest,
    /// The user keeps this list, which ends follow-up.
    Kept,
    /// Mailroom cannot tell how the request ended.
    OutcomeUnknown,
    /// Nothing proves that the request was accepted.
    AcceptanceUnproven,
    /// Mail arrived after the grace period, and no filing rule covers it.
    NeedsAttention,
    /// Such mail arrived after the user saved a filing rule for the list, and it
    /// is in the inbox.
    ReachedInbox,
    /// The user decided with a filing rule where such mail goes.
    Filed,
    /// Mail arrived while the sender may still be processing the request.
    ExpectedArrival,
    /// A message Mailroom had not seen has no reliable arrival date.
    UnknownArrival,
    NoNewArrival,
}
impl FollowUp {
    pub(crate) fn needs_attention(self) -> bool {
        matches!(self, Self::NeedsAttention | Self::ReachedInbox)
    }
}

/// The request that follow-up judges. Only one that names exactly this list
/// counts. A later request that was never sent or was refused leaves an accepted
/// one standing.
fn followed<'r>(history: &'r [Record], lists: &[List<'_>], list: &List<'_>) -> Option<&'r Entry> {
    let requests = || {
        history
            .iter()
            .rev()
            .filter(|r| {
                matches!(r.entry.method, Method::OneClick | Method::LocalMail)
                    && own_list(r, lists).is_some_and(|own| own.same_as(list))
            })
            .map(|r| &r.entry)
    };
    requests()
        .find(|e| outcome_unknown(e) || accepted(Claim::of(e)))
        .or_else(|| requests().next())
}
/// The accepted request that follow-up judges, and the last moment at which mail
/// from the list is still expected.
pub(super) fn grace(
    history: &[Record],
    lists: &[List<'_>],
    list: &List<'_>,
) -> Option<(String, i64)> {
    followed(history, lists, list)
        .filter(|e| accepted(Claim::of(e)))
        .map(|e| (e.id.clone(), e.time + GRACE_SECONDS))
}
/// Whether the time in which mail from the list is expected is over for the
/// request of `record`.
pub(crate) fn past_grace(record: &Record, now: i64) -> bool {
    accepted(record.claim) && now > record.entry.time + GRACE_SECONDS
}

/// Judges each message by its own arrival date, whenever the user looks.
pub(super) fn follow_up<'a>(
    history: &[Record],
    lists: &[List<'_>],
    list: &List<'_>,
    arrivals: impl Iterator<Item = Arrival<'a>>,
    now: i64,
) -> FollowUp {
    if history.iter().any(|r| keep_in_force(r) && names(r, list)) {
        return FollowUp::Kept;
    }
    let Some(request) = followed(history, lists, list) else {
        return FollowUp::NoRequest;
    };
    if outcome_unknown(request) {
        return FollowUp::OutcomeUnknown;
    }
    if !accepted(Claim::of(request)) {
        return FollowUp::AcceptanceUnproven;
    }
    let (mut expected, mut unknown, mut filed, mut reached) = (false, false, false, false);
    for arrival in arrivals {
        if request.source_ids.iter().any(|id| id == arrival.identity) {
            continue;
        }
        match arrival.at.filter(|at| *at <= now) {
            None => unknown = true,
            Some(at) if at > request.time + GRACE_SECONDS => match arrival.filed_since {
                None => return FollowUp::NeedsAttention,
                Some(rule) if arrival.inbox && at > rule => reached = true,
                Some(_) => filed = true,
            },
            Some(at) if at > request.time => expected = true,
            Some(_) => {}
        }
    }
    if reached {
        FollowUp::ReachedInbox
    } else if filed {
        FollowUp::Filed
    } else if expected {
        FollowUp::ExpectedArrival
    } else if unknown {
        FollowUp::UnknownArrival
    } else {
        FollowUp::NoNewArrival
    }
}

/// A message of the list, as the last scan found it.
pub(super) struct Delivery<'a> {
    pub identity: &'a str,
    /// When the provider received it, if that is known.
    pub at: Option<i64>,
    /// Whether it is in the inbox now. No scan records where it was before.
    pub inbox: bool,
    /// Whether it is marked read, if the scan saw its flags.
    pub read: Option<bool>,
    /// Whether its own headers prove the list and the receiving address.
    pub proven: bool,
}

/// What the last scan knows about one list at one address, whichever sender
/// name the messages carry.
pub(super) struct Evidence<'a> {
    /// When the last scan ended, if it was complete.
    pub scanned_at: Option<i64>,
    /// Whether the list is sent in bulk and no person writes to it.
    pub bulk: bool,
    /// Whether the user wants the list filed.
    pub filed: bool,
    /// When a rule that filed the list last stopped.
    pub filing_stopped_at: Option<i64>,
    pub deliveries: Vec<Delivery<'a>>,
}

/// Whether a list is worth suggesting for review, and the inbox mail behind it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    #[serde(flatten)]
    pub verdict: Verdict,
    /// The inbox messages that prove their list and address, and the UTC dates
    /// they arrived on.
    pub count: usize,
    pub dates: BTreeSet<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", content = "reason", rename_all = "snake_case")]
pub enum Verdict {
    Suggested,
    NotSuggested,
    /// Mailroom cannot tell whether the list qualifies.
    EvidenceMissing(Gap),
    /// What the user did earlier keeps the list out of ordinary suggestions.
    LeftOut(Cause),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[serde(rename_all = "snake_case")]
pub enum Gap {
    ScanIncomplete,
    ScanTooOld,
    ListUnproven,
    DeliveryDateUnknown,
    ReadStateUnknown,
    /// Read mail outside the inbox may have been read in the inbox first.
    ReadElsewhere,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    Request,
    Rule,
    Keep,
    Rejection,
}

/// Applies the 90-day rule to one list at one address in one account. A message
/// that does not prove both never counts toward a suggestion. It can still
/// prevent one, because it may belong to the list.
pub(super) fn suggestion(
    history: &[Record],
    lists: &[List<'_>],
    list: &List<'_>,
    evidence: &Evidence<'_>,
    now: i64,
) -> Suggestion {
    let own: Vec<_> = history
        .iter()
        .filter(|r| own_list(r, lists).is_some_and(|own| own.covers(list)))
        .collect();
    // After the user removes a rule, only later deliveries count.
    let removed = own
        .iter()
        .filter(|r| r.claim == Claim::RuleRemoved)
        .map(|r| {
            let removal = r.events.iter().rev().find(|e| e.step == Step::RuleRemoved);
            removal.map_or(r.entry.time, |e| e.at)
        })
        .chain(evidence.filing_stopped_at)
        .max();
    let counts = |at: i64| at >= now - WINDOW_SECONDS && removed.is_none_or(|then| at > then);
    let arrived = |d: &Delivery<'_>| d.at.filter(|at| *at <= now);
    // A message without a reliable date may belong to the period.
    let (inbox, elsewhere): (Vec<_>, Vec<_>) = evidence
        .deliveries
        .iter()
        .filter(|d| arrived(d).is_none_or(counts))
        .partition(|d| d.inbox);
    let distinct = |messages: &[&Delivery<'_>]| {
        let identities: BTreeSet<_> = messages.iter().map(|d| d.identity).collect();
        identities.len()
    };
    let dates = |messages: &[&Delivery<'_>]| -> BTreeSet<String> {
        messages
            .iter()
            .filter_map(|d| chrono::DateTime::from_timestamp(arrived(d)?, 0))
            .map(|at| at.date_naive().to_string())
            .collect()
    };
    let read_at = |dated: bool| {
        move |d: &&Delivery<'_>| arrived(d).is_some() == dated && d.read == Some(true)
    };
    let cleared = last_cleared_keep(&own);
    let enough = |messages: &[&Delivery<'_>]| {
        let any_after = |then: i64, seen: &[String]| {
            messages.iter().any(|d| {
                arrived(d).is_some_and(|at| at > then) && !seen.iter().any(|id| id == d.identity)
            })
        };
        distinct(messages) >= MIN_MESSAGES
            && dates(messages).len() >= MIN_DATES
            && any_after(now - RECENT_SECONDS - 1, &[])
            && cleared.is_none_or(|(then, seen)| any_after(then, seen))
    };
    let proven: Vec<_> = inbox
        .iter()
        .copied()
        .filter(|d| d.proven && arrived(d).is_some())
        .collect();
    let verdict = if let Some(cause) = left_out(&own, evidence.filed) {
        Verdict::LeftOut(cause)
    } else if evidence.scanned_at.is_none() {
        Verdict::EvidenceMissing(Gap::ScanIncomplete)
    } else if evidence.scanned_at < Some(now - SCAN_SECONDS) {
        Verdict::EvidenceMissing(Gap::ScanTooOld)
    } else if !evidence.bulk || distinct(&inbox) < MIN_MESSAGES || inbox.iter().any(read_at(true)) {
        Verdict::NotSuggested
    } else if inbox.iter().any(|d| arrived(d).is_none()) {
        Verdict::EvidenceMissing(Gap::DeliveryDateUnknown)
    } else if inbox.iter().any(|d| d.read.is_none()) {
        Verdict::EvidenceMissing(Gap::ReadStateUnknown)
    } else if !enough(&inbox) {
        Verdict::NotSuggested
    } else if !enough(&proven) {
        Verdict::EvidenceMissing(Gap::ListUnproven)
    } else if elsewhere.iter().any(read_at(true)) {
        Verdict::EvidenceMissing(Gap::ReadElsewhere)
    } else if elsewhere.iter().any(read_at(false)) {
        Verdict::EvidenceMissing(Gap::DeliveryDateUnknown)
    } else {
        Verdict::Suggested
    };
    Suggestion {
        verdict,
        count: distinct(&proven),
        dates: dates(&proven),
    }
}

/// Why the records of one list keep it out of ordinary suggestions. **Keep**
/// comes first, because it also blocks requests.
fn left_out(own: &[&Record], filed: bool) -> Option<Cause> {
    let requested =
        |c: Claim| accepted(c) || matches!(c, Claim::OutcomeUnknown | Claim::MarkedSent);
    let rule = own
        .iter()
        .rev()
        .find(|r| matches!(r.claim, Claim::RuleSaved | Claim::RuleRemoved));
    if own.iter().any(|r| keep_in_force(r)) {
        Some(Cause::Keep)
    } else if own.iter().any(|r| requested(r.claim)) {
        Some(Cause::Request)
    } else if filed || rule.is_some_and(|r| r.claim == Claim::RuleSaved) {
        Some(Cause::Rule)
    } else if own
        .iter()
        .any(|r| r.claim.is_rejection() && r.needs_attention)
    {
        Some(Cause::Rejection)
    } else {
        None
    }
}

/// When the user last cleared **Keep**, and the messages known by then.
fn last_cleared_keep<'r>(own: &[&'r Record]) -> Option<(i64, &'r [String])> {
    own.iter()
        .flat_map(|r| &r.events)
        .filter_map(|event| match event {
            Event {
                at,
                step: Step::KeepCleared { seen },
                ..
            } => Some((*at, seen.as_slice())),
            _ => None,
        })
        .max_by_key(|(at, _)| *at)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONDAY: i64 = 1_792_972_800;
    const DAY: i64 = 86400;
    const OFFERS: List<'static> = list("offers", Some("offers.shop.example"), "alias@me.example");
    const DIGEST: List<'static> = list("digest", Some("digest.shop.example"), "alias@me.example");
    const UNNAMED: List<'static> = list("unnamed", None, "alias@me.example");
    const OTHER_ADDRESS: List<'static> =
        list("other", Some("offers.shop.example"), "team@me.example");

    const fn list(
        subscription: &'static str,
        list_id: Option<&'static str>,
        recipient: &'static str,
    ) -> List<'static> {
        List {
            subscription,
            sender: "news@shop.example",
            recipient,
            list_id,
            relayed: None,
            former: None,
        }
    }
    fn request(subscription: &str, status: Status, http_status: Option<u16>) -> Entry {
        Entry {
            id: format!("{subscription}-request"),
            subscription: subscription.into(),
            sender_key: "news@shop.example".into(),
            method: Method::OneClick,
            time: MONDAY,
            status,
            host: None,
            payload_digest: String::new(),
            source_ids: vec!["seen".into()],
            http_status,
            success: "unknown".into(),
            smtp: None,
            resolved: None,
        }
    }
    fn earlier(entries: &[Entry]) -> Vec<Record> {
        entries
            .iter()
            .map(|entry| Record {
                entry: entry.clone(),
                list: None,
                earlier: true,
                events: vec![],
                claim: Claim::of(entry),
                needs_attention: Claim::of(entry).needs_attention(),
                shared: None,
                reaches: None,
                versions: vec![],
            })
            .collect()
    }
    fn blocked(entry: Entry, lists: &[List<'_>]) -> Vec<String> {
        let requests = unsettled(&earlier(&[entry]), lists);
        lists
            .iter()
            .filter(|l| requests.iter().any(|r| r.blocks(l)))
            .map(|l| l.subscription.to_owned())
            .collect()
    }
    /// A message in the inbox of an account without a filing rule.
    fn arrival(identity: &str, at: Option<i64>) -> Arrival<'_> {
        Arrival {
            identity,
            at,
            inbox: true,
            filed_since: None,
        }
    }
    fn after(history: &[Entry], days: &[i64], looked: i64) -> FollowUp {
        follow_up(
            &earlier(history),
            &[OFFERS],
            &OFFERS,
            days.iter().map(|d| arrival("new", Some(MONDAY + d * DAY))),
            MONDAY + looked * DAY,
        )
    }

    /// Unread inbox messages that arrived this many days before `MONDAY`.
    fn inbox(days_ago: &[i64]) -> Vec<Delivery<'static>> {
        const NAMES: [&str; 8] = ["a", "b", "c", "d", "e", "f", "g", "h"];
        days_ago
            .iter()
            .zip(NAMES)
            .map(|(days, identity)| Delivery {
                identity,
                at: Some(MONDAY - days * DAY),
                inbox: true,
                read: Some(false),
                proven: true,
            })
            .collect()
    }
    fn evidence(deliveries: Vec<Delivery<'_>>) -> Evidence<'_> {
        Evidence {
            scanned_at: Some(MONDAY),
            bulk: true,
            filed: false,
            filing_stopped_at: None,
            deliveries,
        }
    }
    fn judge(history: &[Record], evidence: &Evidence<'_>) -> Verdict {
        suggestion(history, &[OFFERS, DIGEST], &OFFERS, evidence, MONDAY).verdict
    }
    /// A record of the offers list with one event at `at`.
    fn choice(status: Status, step: Step, at: i64) -> Record {
        let mut record = earlier(&[request("offers", status, None)]).remove(0);
        record.earlier = false;
        record.list = Some(super::super::events::SavedList {
            recipient: OFFERS.recipient.into(),
            list_id: OFFERS.list_id.map(Into::into),
            relayed: None,
        });
        record.events = vec![Event {
            at,
            source: super::super::Source::User,
            step,
        }];
        record
    }
    /// Five unread messages on four dates, the newest a day old.
    const ENOUGH: [i64; 5] = [1, 1, 20, 40, 90];

    #[test]
    fn a_list_is_suggested_only_under_the_90_day_rule() {
        let found = suggestion(
            &[],
            &[OFFERS],
            &OFFERS,
            &evidence(inbox(&[1, 1, 20, 40, 90, 91])),
            MONDAY,
        );
        assert_eq!((found.verdict, found.count), (Verdict::Suggested, 5));
        assert_eq!(found.dates.len(), 4);
        assert!(found.dates.contains("2026-10-25"), "{:?}", found.dates);
        for (days_ago, why) in [
            (&[1, 2, 3, 4][..], "four messages"),
            (&[1, 2, 3, 4, 91], "the fifth message is older than 90 days"),
            (&[1, 1, 1, 2, 2], "two dates"),
            (&[31, 32, 33, 34, 35], "nothing in the past 30 days"),
        ] {
            let judged = judge(&[], &evidence(inbox(days_ago)));
            assert_eq!(judged, Verdict::NotSuggested, "{why}");
        }
        let mut read = evidence(inbox(&ENOUGH));
        read.deliveries[2].read = Some(true);
        assert_eq!(judge(&[], &read), Verdict::NotSuggested, "one was read");
        let mut moved = evidence(inbox(&ENOUGH));
        moved.deliveries[2].inbox = false;
        assert_eq!(
            judge(&[], &moved),
            Verdict::NotSuggested,
            "four in the inbox"
        );
    }

    #[test]
    fn missing_evidence_suggests_nothing_and_names_the_gap() {
        type Change = fn(&mut Evidence<'_>);
        let cases: [(Gap, Change); 7] = [
            (Gap::ScanIncomplete, |e| e.scanned_at = None),
            (Gap::ScanTooOld, |e| {
                e.scanned_at = Some(MONDAY - 20 * 60);
            }),
            (Gap::ListUnproven, |e| e.deliveries[0].proven = false),
            (Gap::DeliveryDateUnknown, |e| e.deliveries[0].at = None),
            (Gap::ReadStateUnknown, |e| e.deliveries[0].read = None),
            (Gap::DeliveryDateUnknown, |e| {
                e.deliveries.push(Delivery {
                    identity: "moved",
                    at: None,
                    inbox: false,
                    read: Some(true),
                    proven: true,
                });
            }),
            (Gap::ReadElsewhere, |e| {
                e.deliveries.push(Delivery {
                    identity: "moved",
                    at: Some(MONDAY - DAY),
                    inbox: false,
                    read: Some(true),
                    proven: true,
                });
            }),
        ];
        for (gap, change) in cases {
            let mut evidence = evidence(inbox(&ENOUGH));
            change(&mut evidence);
            assert_eq!(judge(&[], &evidence), Verdict::EvidenceMissing(gap));
        }
    }

    #[test]
    fn what_the_user_did_leaves_the_list_out_until_it_is_undone() {
        let mail = evidence(inbox(&ENOUGH));
        let asked = |status, code| earlier(&[request("offers", status, code)]);
        for (history, cause) in [
            (asked(Status::HttpObserved, Some(202)), Cause::Request),
            (asked(Status::Uncertain, None), Cause::Request),
            (asked(Status::HttpObserved, Some(404)), Cause::Rejection),
            (
                vec![choice(Status::Muted, Step::RuleSaved, MONDAY - 100 * DAY)],
                Cause::Rule,
            ),
            (
                vec![choice(Status::Kept, Step::Kept, MONDAY - 100 * DAY)],
                Cause::Keep,
            ),
        ] {
            assert_eq!(judge(&history, &mail), Verdict::LeftOut(cause));
        }
        let mut dismissed = asked(Status::HttpObserved, Some(404));
        dismissed[0].needs_attention = false;
        assert_eq!(judge(&dismissed, &mail), Verdict::Suggested);
        assert_eq!(
            judge(&asked(Status::NotSent, None), &mail),
            Verdict::Suggested
        );
        let other = earlier(&[request("digest", Status::HttpObserved, Some(202))]);
        assert_eq!(judge(&other, &mail), Verdict::Suggested);
    }

    #[test]
    fn after_a_removed_rule_only_later_deliveries_count() {
        let removed = |days_ago| {
            let at = MONDAY - days_ago * DAY;
            let mut removal = choice(Status::MuteRemoved, Step::RuleRemoved, at);
            // Proving the list later does not move the removal.
            removal.events.push(Event {
                at: MONDAY,
                source: super::super::Source::Mailroom,
                step: Step::ListMatched {
                    list_id: "offers.shop.example".into(),
                    recipient: OFFERS.recipient.into(),
                },
            });
            [
                choice(Status::Muted, Step::RuleSaved, MONDAY - 100 * DAY),
                removal,
            ]
        };
        let mail = evidence(inbox(&ENOUGH));
        assert_eq!(judge(&removed(95), &mail), Verdict::Suggested);
        assert_eq!(judge(&removed(60), &mail), Verdict::NotSuggested);
    }

    #[test]
    fn a_cleared_keep_waits_for_a_new_delivery() {
        let cleared = |seen: &[&str]| {
            let seen = seen.iter().map(|id| (*id).to_owned()).collect();
            [choice(
                Status::KeepCleared,
                Step::KeepCleared { seen },
                MONDAY - 10 * DAY,
            )]
        };
        let mail = evidence(inbox(&ENOUGH));
        assert_eq!(judge(&cleared(&["c", "d", "e"]), &mail), Verdict::Suggested);
        assert_eq!(
            judge(&cleared(&["a", "b", "c", "d", "e"]), &mail),
            Verdict::NotSuggested,
            "Mailroom already knew these messages"
        );
        let older = evidence(inbox(&[11, 12, 13, 14, 15]));
        assert_eq!(judge(&cleared(&[]), &older), Verdict::NotSuggested);
    }

    #[test]
    fn keep_ends_follow_up_for_its_list_and_address() {
        let mut history = earlier(&[request("offers", Status::HttpObserved, Some(202))]);
        let look = |history: &[Record]| {
            let new = arrival("new", Some(MONDAY + 15 * DAY));
            let now = MONDAY + 20 * DAY;
            follow_up(history, &[OFFERS], &OFFERS, [new].into_iter(), now)
        };
        assert_eq!(look(&history), FollowUp::NeedsAttention);
        history.push(choice(Status::Kept, Step::Kept, MONDAY + DAY));
        assert_eq!(look(&history), FollowUp::Kept);
    }

    #[test]
    fn an_unknown_outcome_blocks_only_the_same_list_at_the_same_address() {
        let lists = [OFFERS, DIGEST, UNNAMED, OTHER_ADDRESS];
        for status in [Status::Intent, Status::Uncertain] {
            assert_eq!(
                blocked(request("offers", status, None), &lists),
                ["offers", "unnamed"],
                "The unnamed messages could belong to the same list"
            );
        }
        assert!(blocked(request("offers", Status::NotSent, None), &lists).is_empty());
        assert!(blocked(request("offers", Status::HttpObserved, Some(202)), &lists).is_empty());
    }

    #[test]
    fn a_request_that_may_cover_several_lists_blocks_each_of_them_until_settled() {
        let lists = [OFFERS, DIGEST, UNNAMED, OTHER_ADDRESS];
        assert_eq!(
            blocked(request("unnamed", Status::Uncertain, None), &lists),
            ["offers", "digest", "unnamed"]
        );
        assert_eq!(
            blocked(request("deleted-mail", Status::Uncertain, None), &lists),
            ["offers", "digest", "unnamed", "other"]
        );
        let mut elsewhere = request("deleted-mail", Status::Uncertain, None);
        elsewhere.sender_key = "news@other.example".into();
        assert!(blocked(elsewhere, &lists).is_empty());
        assert!(blocked(request("unnamed", Status::NotSent, None), &lists).is_empty());
    }

    #[test]
    fn a_record_that_names_its_list_needs_no_messages() {
        let mut named = earlier(&[request("deleted-mail", Status::Uncertain, None)]);
        named[0].list = Some(super::super::events::SavedList {
            recipient: OFFERS.recipient.into(),
            list_id: Some("Offers <offers.shop.example>".into()),
            relayed: None,
        });
        let lists = [OFFERS, DIGEST, OTHER_ADDRESS];
        let requests = unsettled(&named, &lists);
        let blocked: Vec<_> = lists
            .iter()
            .filter(|l| requests.iter().any(|r| r.blocks(l)))
            .map(|l| l.subscription)
            .collect();
        assert_eq!(blocked, ["offers"]);
    }

    #[test]
    fn a_changed_sender_address_does_not_lift_the_block_on_the_same_list() {
        let mut renamed = OFFERS;
        renamed.subscription = "offers-new-sender";
        renamed.sender = "hello@shop.example";
        assert_eq!(
            blocked(
                request("offers", Status::Uncertain, None),
                &[OFFERS, renamed]
            ),
            ["offers", "offers-new-sender"]
        );
    }

    #[test]
    fn a_list_keeps_its_identifier_when_the_name_before_it_changes() {
        for header in [
            "offers <offers.shop.example>",
            "daily offers <offers.shop.example>",
            "<offers.shop.example>",
            "offers.shop.example",
        ] {
            assert_eq!(list_identifier(header), Some("offers.shop.example"));
        }
        for header in [
            "\"Offers, news <weekly>\" <offers.shop.example>",
            "Offers, news and more <offers.shop.example>",
            "\"The \\\"best\\\" <3 offers\" <offers.shop.example>",
            "We <3 offers <offers.shop.example>",
        ] {
            assert_eq!(list_identifier(header), Some("offers.shop.example"));
        }
        for header in [
            "",
            "offers <>",
            "<>",
            "<digest.shop.example>, <offers.shop.example>",
            "Digest <digest.shop.example> Offers <offers.shop.example>",
            "digest.shop.example, offers.shop.example",
            "<offers.shop.example>, digest.shop.example",
            "digest.shop.example, <offers.shop.example>",
            "digest.shop.example, \"Offers\" <offers.shop.example>",
            "digest.shop.example, Offers <offers.shop.example>",
            "\"Offers <offers.shop.example>",
        ] {
            assert_eq!(list_identifier(header), None, "{header}");
        }
    }

    #[test]
    fn two_requests_overlap_when_they_could_reach_one_list() {
        let mut renamed = OFFERS;
        renamed.sender = "hello@shop.example";
        assert!(OFFERS.overlaps(&renamed));
        assert!(OFFERS.overlaps(&UNNAMED) && UNNAMED.overlaps(&OFFERS));
        assert!(!OFFERS.overlaps(&DIGEST));
        assert!(!OFFERS.overlaps(&OTHER_ADDRESS));
        let mut both = list(
            "both",
            Some("digest.shop.example, <offers.shop.example>"),
            "alias@me.example",
        );
        both.sender = "hello@shop.example";
        assert!(both.overlaps(&OFFERS) && DIGEST.overlaps(&both));
        assert!(!both.overlaps(&UNNAMED) && !both.overlaps(&OTHER_ADDRESS));
    }

    #[test]
    fn follow_up_joins_a_new_sender_only_through_a_proven_list() {
        let mut renamed = OFFERS;
        renamed.subscription = "offers-new-sender";
        renamed.sender = "hello@shop.example";
        let lists = [OFFERS, renamed, DIGEST, UNNAMED];
        let [_, renamed, ..] = &lists;
        let day_15 = |request: Entry, list: &List<'_>| {
            follow_up(
                &earlier(&[request]),
                &lists,
                list,
                [arrival("new", Some(MONDAY + 15 * DAY))].into_iter(),
                MONDAY + 20 * DAY,
            )
        };
        let accepted = |to| request(to, Status::HttpObserved, Some(202));
        assert_eq!(
            day_15(accepted("offers"), renamed),
            FollowUp::NeedsAttention
        );
        assert_eq!(day_15(accepted("offers"), &DIGEST), FollowUp::NoRequest);
        for list in [&UNNAMED, &OFFERS] {
            assert_eq!(day_15(accepted("unnamed"), list), FollowUp::NoRequest);
        }
    }

    #[test]
    fn each_message_is_judged_by_its_own_arrival_date() {
        let accepted = [request("offers", Status::HttpObserved, Some(202))];
        assert_eq!(after(&accepted, &[13], 13), FollowUp::ExpectedArrival);
        assert_eq!(after(&accepted, &[13], 20), FollowUp::ExpectedArrival);
        assert_eq!(after(&accepted, &[14], 20), FollowUp::ExpectedArrival);
        assert_eq!(after(&accepted, &[13, 15], 20), FollowUp::NeedsAttention);
        assert_eq!(after(&accepted, &[-1], 20), FollowUp::NoNewArrival);
        assert_eq!(after(&accepted, &[], 20), FollowUp::NoNewArrival);
    }

    #[test]
    fn a_filing_rule_settles_late_mail_until_new_mail_reaches_the_inbox() {
        let history = earlier(&[request("offers", Status::HttpObserved, Some(202))]);
        let look = |mail: &[(i64, bool, Option<i64>)]| {
            let arrivals = mail.iter().map(|&(day, inbox, rule)| Arrival {
                inbox,
                filed_since: rule.map(|day| MONDAY + day * DAY),
                ..arrival("new", Some(MONDAY + day * DAY))
            });
            let now = MONDAY + 30 * DAY;
            follow_up(&history, &[OFFERS], &OFFERS, arrivals, now)
        };
        let (before, after) = ((15, true, Some(16)), (17, true, Some(16)));
        assert_eq!(look(&[before]), FollowUp::Filed);
        assert_eq!(look(&[(17, false, Some(16))]), FollowUp::Filed);
        assert_eq!(look(&[before, after]), FollowUp::ReachedInbox);
        assert_eq!(look(&[(3, true, Some(1))]), FollowUp::ExpectedArrival);
        assert_eq!(look(&[(3, true, Some(1)), before]), FollowUp::Filed);
        // The rule of one account decides nothing about mail in another.
        let elsewhere = (15, false, None);
        assert_eq!(look(&[after, elsewhere]), FollowUp::NeedsAttention);
        assert!(FollowUp::ReachedInbox.needs_attention());
        assert!(!FollowUp::Filed.needs_attention());
    }

    #[test]
    fn a_filing_rule_holds_for_its_list_until_the_user_removes_it() {
        let since = |history: &[Record], list| filed_since(history, &[OFFERS, DIGEST], list);
        let mut history = vec![choice(Status::Muted, Step::RuleSaved, MONDAY)];
        assert_eq!(since(&history, &OFFERS), Some(MONDAY));
        assert_eq!(since(&history, &DIGEST), None);
        assert_eq!(since(&history, &OTHER_ADDRESS), None);
        history.push(choice(Status::MuteRemoved, Step::RuleRemoved, MONDAY + DAY));
        assert_eq!(since(&history, &OFFERS), None);
    }

    #[test]
    fn known_messages_and_unreliable_dates_never_need_attention() {
        let accepted = [request("offers", Status::HttpObserved, Some(200))];
        let look = |identity, at| {
            follow_up(
                &earlier(&accepted),
                &[OFFERS],
                &OFFERS,
                [arrival(identity, at)].into_iter(),
                MONDAY + 20 * DAY,
            )
        };
        assert_eq!(
            look("seen", Some(MONDAY + 15 * DAY)),
            FollowUp::NoNewArrival
        );
        assert_eq!(look("new", None), FollowUp::UnknownArrival);
        assert_eq!(
            look("new", Some(MONDAY + 30 * DAY)),
            FollowUp::UnknownArrival
        );
    }

    #[test]
    fn only_a_proven_acceptance_starts_the_grace_period() {
        for code in [302, 404, 500] {
            let refused = [request("offers", Status::HttpObserved, Some(code))];
            assert_eq!(after(&refused, &[15], 20), FollowUp::AcceptanceUnproven);
        }
        let mut marked = request("offers", Status::Submitted, None);
        marked.method = Method::LocalMail;
        marked.smtp = Some(smtp::Outcome::Uncertain {
            stage: smtp::Stage::Data,
        });
        marked.resolved = Some(Resolution::Sent);
        assert_eq!(
            after(std::slice::from_ref(&marked), &[15], 20),
            FollowUp::AcceptanceUnproven
        );
        marked.smtp = Some(smtp::Outcome::Accepted {
            code: 250,
            enhanced: None,
        });
        marked.resolved = None;
        assert_eq!(after(&[marked], &[15], 20), FollowUp::NeedsAttention);
    }

    #[test]
    fn a_later_request_replaces_an_accepted_one_only_when_it_may_have_gone_out() {
        let accepted = request("offers", Status::HttpObserved, Some(202));
        let not_sent = request("offers", Status::NotSent, None);
        let unknown = request("offers", Status::Uncertain, None);
        assert_eq!(
            after(&[accepted.clone(), not_sent], &[15], 20),
            FollowUp::NeedsAttention
        );
        assert_eq!(
            after(&[accepted, unknown], &[15], 20),
            FollowUp::OutcomeUnknown
        );
        assert_eq!(after(&[], &[15], 20), FollowUp::NoRequest);
    }

    #[test]
    fn a_claim_never_says_more_than_the_reply_proves() {
        for (code, claim, attention) in [
            (200, Claim::Acknowledged, false),
            (202, Claim::AcceptedForProcessing, false),
            (204, Claim::Acknowledged, false),
            (302, Claim::Redirected, true),
            (404, Claim::Refused, true),
            (503, Claim::ServerError, true),
            (100, Claim::OutcomeUnknown, true),
        ] {
            let answered = Claim::of(&request("offers", Status::HttpObserved, Some(code)));
            assert_eq!((answered, answered.needs_attention()), (claim, attention));
        }
        let (stage, enhanced) = (smtp::Stage::Rcpt, None);
        for (status, outcome, claim, attention) in [
            (
                Status::Submitted,
                smtp::Outcome::Accepted {
                    code: 250,
                    enhanced: enhanced.clone(),
                },
                Claim::MailAccepted,
                false,
            ),
            (
                Status::NotSent,
                smtp::Outcome::Rejected {
                    code: 550,
                    enhanced,
                },
                Claim::MailRejected,
                true,
            ),
            (
                Status::NotSent,
                smtp::Outcome::NotSent {
                    stage,
                    code: Some(550),
                },
                Claim::MailRejected,
                true,
            ),
            (
                Status::NotSent,
                smtp::Outcome::NotSent {
                    stage: smtp::Stage::Auth,
                    code: Some(535),
                },
                Claim::SignInFailed,
                true,
            ),
            (
                Status::NotSent,
                smtp::Outcome::NotSent { stage, code: None },
                Claim::NotSent,
                true,
            ),
            (
                Status::Uncertain,
                smtp::Outcome::Uncertain { stage },
                Claim::OutcomeUnknown,
                true,
            ),
        ] {
            let mut mail = request("offers", status, None);
            mail.method = Method::LocalMail;
            mail.smtp = Some(outcome);
            assert_eq!(
                (Claim::of(&mail), Claim::of(&mail).needs_attention()),
                (claim, attention)
            );
        }
    }

    #[test]
    fn the_users_own_finding_never_reads_as_an_answer_from_the_sender() {
        for (status, resolution, claim) in [
            (Status::HttpObserved, Resolution::Sent, Claim::MarkedSent),
            (Status::Submitted, Resolution::Sent, Claim::MarkedSent),
            (Status::NotSent, Resolution::NotSent, Claim::MarkedNotSent),
        ] {
            let mut marked = request("offers", status, None);
            marked.resolved = Some(resolution);
            assert_eq!(Claim::of(&marked), claim);
            assert!(!claim.needs_attention());
        }
    }

    /// The names serde knows for an enum, which it lists when it meets another one.
    fn names<T: serde::de::DeserializeOwned>() -> Vec<String> {
        let error = serde_json::from_str::<T>("\"?\"").err().unwrap();
        let names = error.to_string();
        names
            .split('`')
            .skip(3)
            .step_by(2)
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn the_workbench_words_every_claim_follow_up_reason_and_suggestion() {
        let file = include_str!("../../ui/src/workbench/subscription-wording.ts");
        let table = |start: &str| {
            let (_, rest) = file.split_once(start).expect(start);
            rest.split_once("\n}").expect("the end of the table").0
        };
        let claims = table("const claims:");
        let follow_ups = table("const followUps:");
        let reasons = table("const reasons:");
        let suggestions = table("const suggestions:");
        for (table, names, one) in [
            (claims, names::<Claim>(), "rule_removed"),
            (follow_ups, names::<FollowUp>(), "no_new_arrival"),
            (reasons, names::<Reason>(), "not_saved"),
            (
                table("const withholdings:"),
                names::<super::super::shared::Withheld>(),
                "no_method",
            ),
            (table("const gaps:"), names::<Gap>(), "read_elsewhere"),
            (table("const causes:"), names::<Cause>(), "rejection"),
        ] {
            assert!(names.iter().any(|name| name == one), "{names:?}");
            for name in names {
                assert!(
                    table.contains(&format!("\n  {name}: ")),
                    "subscription-wording.ts has no sentence for {name}"
                );
            }
        }
        for verdict in [Verdict::Suggested, Verdict::NotSuggested] {
            let state = serde_json::to_value(verdict).unwrap()["state"].clone();
            let name = format!("\n  {}: ", state.as_str().unwrap());
            assert!(suggestions.contains(&name), "no sentence for {name}");
        }
        let days = GRACE_SECONDS / DAY;
        assert_eq!(follow_ups.matches(&format!("{days} days")).count(), 2);
        assert_eq!(follow_ups.matches(&format!("{days} Tage")).count(), 2);
    }
}
