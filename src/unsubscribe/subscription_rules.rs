//! The subscription rules: which lists an unsettled request blocks, and what
//! mail that arrives after a request means. They work from saved facts and the
//! time they are given, and contact no one.
use super::{Entry, Method, Record, Status};
use serde::Serialize;

/// How long a sender may take to process an accepted request.
const GRACE_SECONDS: i64 = 14 * 86400;

/// The list a report row stands for.
pub(super) struct List<'a> {
    pub subscription: &'a str,
    pub sender: &'a str,
    pub recipient: &'a str,
    /// The list identifier, when the messages carry exactly one.
    pub list_id: Option<&'a str>,
}
impl List<'_> {
    /// Whether both rows prove that they stand for one list.
    fn same_as(&self, other: &List<'_>) -> bool {
        self.list_id.is_some() && self.list_id == other.list_id && self.recipient == other.recipient
    }
    /// Whether requests to both rows could ask one list twice. A row without an
    /// identifier could stand for any list from its sender to its address.
    pub(super) fn overlaps(&self, other: &List<'_>) -> bool {
        self.same_as(other)
            || (self.list_id.is_none() || other.list_id.is_none())
                && self.sender == other.sender
                && self.recipient == other.recipient
    }
}

/// The identifier in a `List-Id` header without the name shown before it, which
/// senders change freely.
pub(super) fn list_identifier(header: &str) -> Option<&str> {
    let header = header.trim();
    let identifier = header
        .strip_suffix('>')
        .and_then(|h| h.rsplit_once('<'))
        .map_or(header, |(_, id)| id.trim());
    (!identifier.is_empty()).then_some(identifier)
}

/// The list a record stands for: the one it names, or else the row whose
/// messages still reproduce the saved subscription.
fn own_list<'l>(record: &'l Record, lists: &'l [List<'_>]) -> Option<List<'l>> {
    match &record.list {
        Some(list) => Some(List {
            subscription: &record.entry.subscription,
            sender: &record.entry.sender_key,
            recipient: &list.recipient,
            list_id: list.list_id.as_deref().and_then(list_identifier),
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

/// Whether Mailroom started a request and cannot tell how it ended.
pub(crate) fn outcome_unknown(entry: &Entry) -> bool {
    matches!(entry.status, Status::Intent | Status::Uncertain)
}

/// A request with an unknown outcome and what is known about its list.
#[derive(Clone, Debug)]
pub(crate) struct Unsettled {
    pub id: String,
    sender: String,
    /// The receiving address and the list identifier, when the list is known.
    list: Option<(String, Option<String>)>,
}
impl Unsettled {
    /// Whether another request to `list`, in any account, could repeat this one.
    pub(super) fn blocks(&self, list: &List<'_>) -> bool {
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

/// The requests in `history` with an unknown outcome.
pub(super) fn unsettled(history: &[Record], lists: &[List<'_>]) -> Vec<Unsettled> {
    history
        .iter()
        .filter(|r| outcome_unknown(&r.entry))
        .map(|r| Unsettled {
            id: r.entry.id.clone(),
            sender: r.entry.sender_key.clone(),
            list: own_list(r, lists)
                .map(|own| (own.recipient.to_owned(), own.list_id.map(str::to_owned))),
        })
        .collect()
}

/// Whether the record proves that the sender or the user's mail server
/// accepted the request. The user's own report is no proof.
fn accepted(entry: &Entry) -> bool {
    match entry.status {
        Status::HttpObserved => entry.http_status.is_some_and(|c| (200..300).contains(&c)),
        Status::Submitted => matches!(
            entry.smtp,
            Some(crate::send::smtp::Outcome::Accepted { .. })
        ),
        Status::MailHandoff => true,
        _ => false,
    }
}

/// A message of the list, as follow-up sees it.
pub(super) struct Arrival<'a> {
    pub identity: &'a str,
    /// When the provider received it, if that is known.
    pub at: Option<i64>,
}

/// What the mail since a request means for the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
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
    use crate::send::{Resolution, smtp};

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
        for header in ["", "offers <>", "<>"] {
            assert_eq!(list_identifier(header), None);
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
}
