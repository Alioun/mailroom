//! The subscription rules: what a record proves about its action, which lists an
//! unsettled request blocks, and what mail that arrives after a request means.
//! They work from saved facts and the time they are given, and contact no one.
use super::{Entry, Method, Record, Status};
use crate::send::{Resolution, smtp};
use serde::{Deserialize, Serialize};

/// How long a sender may take to process an accepted request.
const GRACE_SECONDS: i64 = 14 * 86400;

/// The list a report row stands for.
pub(super) struct List<'a> {
    pub subscription: &'a str,
    pub sender: &'a str,
    pub recipient: &'a str,
    /// The `List-Id` header, when the messages carry exactly one.
    pub list_id: Option<&'a str>,
}
impl List<'_> {
    fn identifiers(&self) -> Vec<&str> {
        self.list_id.map_or(vec![], list_identifiers)
    }
    fn identifier(&self) -> Option<&str> {
        self.list_id.and_then(list_identifier)
    }
    /// Whether both rows prove that they stand for one list.
    fn same_as(&self, other: &List<'_>) -> bool {
        self.identifier().is_some()
            && self.identifier() == other.identifier()
            && self.recipient == other.recipient
    }
    /// Whether requests to both rows could ask one list twice. A row that names
    /// several lists could stand for each of them. Without exactly one, it could
    /// also stand for any list from its sender to its address.
    pub(super) fn overlaps(&self, other: &List<'_>) -> bool {
        let theirs = other.identifiers();
        let shared = (self.identifiers().iter()).any(|id| !id.is_empty() && theirs.contains(id));
        let unproven = self.identifier().is_none() || other.identifier().is_none();
        self.recipient == other.recipient && (shared || unproven && self.sender == other.sender)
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
        Some(list) => Some(List {
            subscription: &record.entry.subscription,
            sender: &record.entry.sender_key,
            recipient: &list.recipient,
            list_id: list.list_id.as_deref(),
        }),
        None => lists
            .iter()
            .find(|l| l.subscription == record.entry.subscription)
            .map(|l| List { ..*l }),
    }
}

/// Whether `method` asks the sender to stop, now or once the user sends the draft.
pub(crate) fn is_request(method: &Method) -> bool {
    matches!(
        method,
        Method::OneClick | Method::LocalMail | Method::MailAppPreparation
    )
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
    /// The user's mail server did not accept the sign-in.
    SignInFailed,
    /// The user's mail server could not be reached.
    ServerUnreachable,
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
    /// The receiving address and the `List-Id` header, when the list is known.
    list: Option<(String, Option<String>)>,
}
impl Covered {
    fn of(record: &Record, lists: &[List<'_>]) -> Self {
        Self {
            sender: record.entry.sender_key.clone(),
            list: own_list(record, lists)
                .map(|own| (own.recipient.to_owned(), own.list_id.map(str::to_owned))),
        }
    }
    fn overlaps(&self, list: &List<'_>) -> bool {
        match &self.list {
            Some((recipient, list_id)) => List {
                subscription: "",
                sender: &self.sender,
                recipient,
                list_id: list_id.as_deref(),
            }
            .overlaps(list),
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
}

/// The lists in `history` that the user set to **Keep**.
pub(crate) fn kept(history: &[Record]) -> Vec<Choice> {
    choices(history, |r| r.entry.status == Status::Kept)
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
}

/// Whether the record proves that the sender or the user's mail server
/// accepted the request. The user's own report is no proof.
fn accepted(entry: &Entry) -> bool {
    matches!(
        Claim::of(entry),
        Claim::Acknowledged | Claim::AcceptedForProcessing | Claim::MailAccepted
    )
}

/// A message of the list, as follow-up sees it.
pub(super) struct Arrival<'a> {
    pub identity: &'a str,
    /// When the provider received it, if that is known.
    pub at: Option<i64>,
}

/// What the mail since a request means for the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[serde(rename_all = "snake_case")]
pub enum FollowUp {
    NoRequest,
    /// Mailroom cannot tell how the request ended.
    OutcomeUnknown,
    /// Nothing proves that the request was accepted.
    AcceptanceUnproven,
    /// Mail arrived after the grace period.
    NeedsAttention,
    /// Mail arrived while the sender may still be processing the request.
    ExpectedArrival,
    /// A message Mailroom had not seen has no reliable arrival date.
    UnknownArrival,
    NoNewArrival,
}

/// Judges each message by its own arrival date, whenever the user looks. Only a
/// request that names exactly this list counts.
pub(super) fn follow_up<'a>(
    history: &[Record],
    lists: &[List<'_>],
    list: &List<'_>,
    arrivals: impl Iterator<Item = Arrival<'a>>,
    now: i64,
) -> FollowUp {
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
    // A later request that was never sent or was refused leaves the accepted one standing.
    let Some(request) = requests()
        .find(|e| outcome_unknown(e) || accepted(e))
        .or_else(|| requests().next())
    else {
        return FollowUp::NoRequest;
    };
    if outcome_unknown(request) {
        return FollowUp::OutcomeUnknown;
    }
    if !accepted(request) {
        return FollowUp::AcceptanceUnproven;
    }
    let (mut expected, mut unknown) = (false, false);
    for arrival in arrivals {
        if request.source_ids.iter().any(|id| id == arrival.identity) {
            continue;
        }
        match arrival.at.filter(|at| *at <= now) {
            None => unknown = true,
            Some(at) if at > request.time + GRACE_SECONDS => return FollowUp::NeedsAttention,
            Some(at) if at > request.time => expected = true,
            Some(_) => {}
        }
    }
    match (expected, unknown) {
        (true, _) => FollowUp::ExpectedArrival,
        (_, true) => FollowUp::UnknownArrival,
        _ => FollowUp::NoNewArrival,
    }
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
    fn after(history: &[Entry], days: &[i64], looked: i64) -> FollowUp {
        follow_up(
            &earlier(history),
            &[OFFERS],
            &OFFERS,
            days.iter().map(|d| Arrival {
                identity: "new",
                at: Some(MONDAY + d * DAY),
            }),
            MONDAY + looked * DAY,
        )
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
                [Arrival {
                    identity: "new",
                    at: Some(MONDAY + 15 * DAY),
                }]
                .into_iter(),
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
    fn known_messages_and_unreliable_dates_never_need_attention() {
        let accepted = [request("offers", Status::HttpObserved, Some(200))];
        let look = |identity, at| {
            follow_up(
                &earlier(&accepted),
                &[OFFERS],
                &OFFERS,
                [Arrival { identity, at }].into_iter(),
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
    fn the_workbench_words_every_claim_follow_up_and_reason() {
        let file = include_str!("../../ui/src/workbench/subscription-wording.ts");
        let table = |start: &str| {
            let (_, rest) = file.split_once(start).expect(start);
            rest.split_once("\n}").expect("the end of the table").0
        };
        let claims = table("const claims:");
        let follow_ups = table("const followUps:");
        let reasons = table("const reasons:");
        for (table, names, one) in [
            (claims, names::<Claim>(), "rule_removed"),
            (follow_ups, names::<FollowUp>(), "no_new_arrival"),
            (reasons, names::<Reason>(), "not_saved"),
        ] {
            assert!(names.iter().any(|name| name == one), "{names:?}");
            for name in names {
                assert!(
                    table.contains(&format!("\n  {name}: ")),
                    "subscription-wording.ts has no sentence for {name}"
                );
            }
        }
        let days = GRACE_SECONDS / DAY;
        assert_eq!(follow_ups.matches(&format!("{days} days")).count(), 2);
        assert_eq!(follow_ups.matches(&format!("{days} Tage")).count(), 2);
    }
}
