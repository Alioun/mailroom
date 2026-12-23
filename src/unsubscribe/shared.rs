//! The one request for a list that an alias forwards to several of the user's
//! accounts. It says which accounts share the request, whether Mailroom may
//! offer it, and what to do when their copies of its record disagree.
use super::{
    candidates::Report,
    events::{AccountName, Event, Reach, Shared, Step, Version},
    setup::{Aggregate, Forwarding},
    *,
};
use crate::send::smtp;

/// How long a check of the forwarding counts as current.
const CHECK_SECONDS: i64 = 24 * 60 * 60;

/// Why Mailroom does not offer the shared request. `alone` says whether the
/// accounts keep their own requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[serde(rename_all = "snake_case")]
pub(crate) enum Withheld {
    /// No account has a connected alias provider.
    NotConnected,
    /// The last check of the forwarding failed.
    CheckFailed,
    CheckTooOld,
    /// The connected alias provider does not list the alias.
    NotListed,
    /// Two connected accounts hold different forwarding for the alias.
    RecordsDisagree,
    /// The alias no longer forwards to more than one account.
    OneAccount,
    /// The forwarding changed, and no mail proves the new one in every account.
    ForwardingChanged,
    /// An account has no mail that proves the list came through this alias.
    DeliveryUnproven,
    AccountRecovering,
    ScanIncomplete,
    /// One of the accounts keeps the list.
    Kept,
    /// A request with an unknown outcome may already have reached the list.
    EarlierRequest,
    /// The list's mail names no request that Mailroom can verify for the alias.
    NoMethod,
}
impl Withheld {
    pub(crate) fn reason(self) -> Reason {
        match self {
            Self::Kept => Reason::Kept,
            Self::EarlierRequest => Reason::EarlierRequest,
            Self::AccountRecovering => Reason::AccountRecovering,
            Self::ScanIncomplete => Reason::ScanIncomplete,
            _ => Reason::Unavailable,
        }
    }
}

/// How one account's copy belongs to the shared request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Part {
    /// The offer behind the request, the same in every copy.
    pub id: String,
    /// What the user approves, and what each account's copy records.
    #[serde(flatten)]
    pub request: Shared,
}
/// The request as the confirmation names it.
pub(super) fn wording(request: &Shared) -> String {
    // The sender chose the list's name, so escape what could hide text.
    format!(
        "{} from the list {:?}, once",
        request.alias, request.list_id
    )
}
/// Everyone in `reach`, as the confirmation names them after "for". Nobody else has
/// to be there, but someone has.
pub(super) fn everyone(reach: &Reach) -> String {
    let mut named = Vec::new();
    if !reach.accounts.is_empty() {
        named.push(logins(&reach.accounts));
    }
    if !reach.other_mailboxes.is_empty() {
        // Other people chose these addresses, so escape what could hide text.
        let others = reach.other_mailboxes.iter().map(|to| format!("{to:?}"));
        let others = others.collect::<Vec<_>>().join(" and ");
        named.push(format!("everyone who reads {others}"));
    }
    named.join(" and for ")
}
pub(super) fn logins(accounts: &[AccountName]) -> String {
    let logins: Vec<_> = accounts.iter().map(|a| a.login.as_str()).collect();
    logins.join(" and ")
}

/// What one account knows about aliases and the lists behind them.
pub(crate) struct Side {
    name: AccountName,
    recovering: bool,
    complete: bool,
    setup: Aggregate,
    rows: Vec<Row>,
}
struct Row {
    alias: String,
    list_id: String,
    arrived_at: Option<i64>,
    kept: bool,
    /// The requests that this account can make for the alias, best first.
    requests: Vec<ActionPlan>,
    /// The account's own facts about the list, which its copy records.
    own: ActionPlan,
}
impl Side {
    /// `report` is `None` for an account that has no readable mail data.
    pub(crate) fn new(
        name: AccountName,
        state: Option<&AccountState>,
        report: Option<&Report>,
        recovering: bool,
        as_of: i64,
    ) -> Self {
        let rows = state
            .zip(report)
            .filter(|_| !recovering)
            .map(|(state, report)| rows(state, report, as_of))
            .unwrap_or_default();
        Self {
            name,
            recovering,
            complete: report.is_some_and(|r| r.complete),
            setup: state.map(|s| s.setup.clone()).unwrap_or_default(),
            rows,
        }
    }
    /// Whether the alias provider names this account's mailbox, by its exact address.
    fn receives(&self, forwards_to: &[String]) -> bool {
        forwards_to
            .iter()
            .any(|to| to.eq_ignore_ascii_case(&self.name.login))
    }
    fn latest(&self, alias: &str) -> Option<&Forwarding> {
        self.setup.forwarding.get(alias)?.last()
    }
}
fn rows(state: &AccountState, report: &Report, as_of: i64) -> Vec<Row> {
    let mut rows = Vec::new();
    for row in &report.rows {
        let Some(through) = &row.through else {
            continue;
        };
        let describe = |method: &Method| describe(state, row, as_of, method, None).ok();
        let Some(own) = describe(&Method::Keep) else {
            continue;
        };
        rows.push(Row {
            alias: through.alias.clone(),
            list_id: through.list_id.clone(),
            arrived_at: through.arrived_at,
            kept: row.kept(),
            requests: through.requests.iter().filter_map(describe).collect(),
            own,
        });
    }
    rows
}

/// Where an alias forwards, as the accounts' checks last found it.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Standing {
    pub forwards_to: Vec<String>,
    pub noticed_at: i64,
    pub checked_at: i64,
    /// Where it forwarded before, if any check found something else.
    pub before: Option<Forwarding>,
}
fn known_forwarding(sides: &[Side], alias: &str) -> Option<Standing> {
    let records = || {
        sides
            .iter()
            .filter_map(|s| s.setup.forwarding.get(alias))
            .flatten()
    };
    let now = records().max_by_key(|f| f.checked_at)?;
    let before = records()
        .filter(|f| f.forwards_to != now.forwards_to)
        .max_by_key(|f| f.checked_at);
    // Several accounts can have noticed the same change, each at its own check.
    let noticed_at = records()
        .filter(|f| f.forwards_to == now.forwards_to)
        .filter(|f| before.is_none_or(|b| f.noticed_at > b.checked_at))
        .map(|f| f.noticed_at)
        .min();
    Some(Standing {
        forwards_to: now.forwards_to.clone(),
        noticed_at: noticed_at.unwrap_or(now.checked_at),
        checked_at: now.checked_at,
        before: before.cloned(),
    })
}
/// Until when the checks prove where `alias` forwards, if they do at `now`. When
/// the accounts disagree, one of them is out of date, and nothing says which one.
fn proven_until(sides: &[Side], alias: &str, now: i64) -> Result<i64, Withheld> {
    let connected = || {
        sides
            .iter()
            .filter_map(|s| Some((s, s.setup.alias_provider.as_ref()?)))
    };
    if connected().next().is_none() {
        return Err(Withheld::NotConnected);
    }
    let checked = connected()
        .filter(|(_, connection)| connection.failed.is_none())
        .filter_map(|(side, _)| side.latest(alias))
        .max_by_key(|f| f.checked_at);
    let Some(checked) = checked else {
        return Err(if connected().any(|(_, c)| c.failed.is_some()) {
            Withheld::CheckFailed
        } else {
            Withheld::NotListed
        });
    };
    // A later check through a connection that is gone counts as well.
    if connected()
        .filter_map(|(side, _)| side.latest(alias))
        .any(|f| f.forwards_to != checked.forwards_to)
        || known_forwarding(sides, alias).is_some_and(|f| f.forwards_to != checked.forwards_to)
    {
        return Err(Withheld::RecordsDisagree);
    }
    if (0..=CHECK_SECONDS).contains(&(now - checked.checked_at)) {
        Ok(checked.checked_at + CHECK_SECONDS)
    } else {
        Err(Withheld::CheckTooOld)
    }
}
/// Everyone behind an address, and until when the checks prove that.
#[derive(Clone)]
pub(crate) struct Proven {
    pub reach: Reach,
    pub until: i64,
}
/// Who gets the mail of `address`, or why no current check proves it. The offers, the
/// **Keep** rules, the approvals and the page all go by this one answer. It can name
/// nobody, because an alias that is switched off forwards nowhere.
pub(crate) fn proven(sides: &[Side], address: &str, now: i64) -> Result<Proven, Withheld> {
    let until = proven_until(sides, address, now)?;
    let to = known_forwarding(sides, address).map_or_else(Vec::new, |f| f.forwards_to);
    let receiving = sides.iter().filter(|s| s.receives(&to));
    let mut accounts: Vec<_> = receiving.map(|s| s.name.clone()).collect();
    accounts.sort();
    let connected = |to| sides.iter().any(|s| s.receives(std::slice::from_ref(to)));
    let other_mailboxes = to.iter().filter(|to| !connected(to)).cloned().collect();
    Ok(Proven {
        reach: Reach {
            accounts,
            other_mailboxes,
        },
        until,
    })
}
/// Until when a check proves that `alias` no longer forwards to `account`, so a
/// **Keep** there says nothing about the other accounts.
pub(crate) fn left_account(sides: &[Side], account: &str, alias: &str, now: i64) -> Option<i64> {
    let proven = proven(sides, alias, now).ok()?;
    (!proven.reach.includes(account)).then_some(proven.until)
}

/// Whether `account` may send its own request to the list of one of its rows, which
/// the sender knows by `address`. An error says why the shared request is withheld
/// too, or `None` when it is on offer instead.
pub(crate) fn alone(
    sides: &[Side],
    offers: &[Offer],
    (account, subscription): (&str, &str),
    address: &str,
    now: i64,
) -> Result<(), Option<Withheld>> {
    let offer = offers.iter().find(|o| o.has_row(account, subscription));
    if let Some(offer) = offer.filter(|o| o.applies()) {
        return Err(offer.withheld);
    }
    // The request would stop the list in accounts that the user never approved it for.
    if proven(sides, address, now).map_or(0, |p| p.reach.accounts.len()) < 2 {
        return Ok(());
    }
    let withheld = offer.and_then(|o| o.withheld);
    Err(withheld.or(Some(Withheld::DeliveryUnproven)))
}

#[derive(Clone, Debug, Serialize)]
struct Member {
    #[serde(flatten)]
    name: AccountName,
    /// The row of the list in this account, if it has mail of it.
    subscription: Option<String>,
}
/// The shared request for one list at one alias, offered or withheld.
#[derive(Serialize)]
pub(crate) struct Offer {
    pub id: String,
    alias: String,
    list_id: String,
    /// The accounts that the alias forwards to, or the ones with mail of the
    /// list while no check proves the forwarding.
    accounts: Vec<Member>,
    /// Why Mailroom withholds the request, or nothing when it offers it.
    pub withheld: Option<Withheld>,
    methods: Vec<Method>,
    /// The accounts with a **Keep** that blocks the request.
    kept_in: Vec<AccountName>,
    /// The requests with an unknown outcome that block it.
    blocked_by: Vec<String>,
    forwarding: Option<Standing>,
    /// When the check of the forwarding gets too old for the request.
    #[serde(skip)]
    proven_until: Option<i64>,
    /// Every row of the list, by account.
    #[serde(skip)]
    rows: Vec<(String, String)>,
    #[serde(skip)]
    requests: Vec<ActionPlan>,
    /// What each account's copy records about its own row.
    #[serde(skip)]
    copies: Vec<ActionPlan>,
}
impl Offer {
    /// Whether the shared request takes the place of the accounts' own requests.
    fn applies(&self) -> bool {
        matches!(
            self.withheld,
            None | Some(Withheld::Kept | Withheld::EarlierRequest)
        )
    }
    /// Whether the row is about this list at this alias.
    pub(super) fn has_row(&self, account: &str, subscription: &str) -> bool {
        (self.rows.iter()).any(|(a, s)| a == account && s == subscription)
    }
    /// Whether the request belongs to this row, which a selection names.
    pub(crate) fn names(&self, account: &str, subscription: &str) -> bool {
        self.accounts
            .iter()
            .any(|m| m.name.account == account && m.subscription.as_deref() == Some(subscription))
    }
    /// One copy of the request by `method` for each account.
    pub(crate) fn copies(&self, method: &Method) -> Result<Vec<ActionPlan>, Reason> {
        if let Some(withheld) = self.withheld {
            return Err(withheld.reason());
        }
        let request = self.requests.iter().find(|r| r.method == *method);
        let request = request.ok_or(Reason::Unavailable)?;
        let names = || self.accounts.iter().map(|m| m.name.clone());
        let part = Part {
            id: self.id.clone(),
            request: Shared {
                alias: self.alias.clone(),
                list_id: self.list_id.clone(),
                accounts: names().collect(),
                sent_by: names()
                    .find(|n| n.account == request.account)
                    .ok_or(Reason::Unavailable)?,
            },
        };
        Ok(self
            .copies
            .iter()
            .map(|own| ActionPlan {
                subscription: own.subscription.clone(),
                account: own.account.clone(),
                sender: own.sender.clone(),
                recipient: own.recipient.clone(),
                list_id: own.list_id.clone(),
                relayed: own.relayed.clone(),
                source: own.source.clone(),
                header_digest: own.header_digest.clone(),
                source_ids: own.source_ids.clone(),
                role: own.role.clone(),
                shared: Some(part.clone()),
                proven_until: self.proven_until,
                ..request.clone()
            })
            .collect())
    }
}

/// Every list at an alias that several accounts share or shared.
pub(crate) fn offers(sides: &[Side], unsettled: &[Unsettled], now: i64) -> Vec<Offer> {
    let lists: BTreeSet<(&str, &str)> = sides
        .iter()
        .flat_map(|s| &s.rows)
        .map(|r| (r.alias.as_str(), r.list_id.as_str()))
        .collect();
    lists
        .into_iter()
        .filter_map(|(alias, list_id)| offer(sides, unsettled, now, alias, list_id))
        .collect()
}
fn offer(
    sides: &[Side],
    unsettled: &[Unsettled],
    now: i64,
    alias: &str,
    list_id: &str,
) -> Option<Offer> {
    let of_list = |side: &'_ Side| -> Vec<usize> {
        let mut rows: Vec<_> = (0..side.rows.len())
            .filter(|i| side.rows[*i].alias == alias && side.rows[*i].list_id == list_id)
            .collect();
        // A new sender name starts a new row. The last mail names the current one.
        rows.sort_by_key(|i| std::cmp::Reverse(side.rows[*i].arrived_at));
        rows
    };
    let forwarding = known_forwarding(sides, alias);
    let proven = proven(sides, alias, now);
    let mut withheld = proven.as_ref().err().copied();
    let with_mail = || sides.iter().filter(|s| !of_list(s).is_empty());
    let named = |to: &[String]| sides.iter().filter(|s| s.receives(to)).count();
    let shared_before = with_mail().count() > 1
        || (forwarding.iter()).any(|f| {
            named(&f.forwards_to) > 1
                || (f.before.as_ref()).is_some_and(|b| named(&b.forwards_to) > 1)
        });
    if !shared_before {
        return None;
    }
    let mut members: Vec<&Side> = match &proven {
        Ok(proven) => (sides.iter())
            .filter(|s| proven.reach.includes(&s.name.account))
            .collect(),
        Err(_) => with_mail().collect(),
    };
    // The accounts come in no fixed order, and the approval names them in one.
    members.sort_by(|a, b| a.name.cmp(&b.name));
    if withheld.is_none() && members.len() < 2 {
        withheld = Some(Withheld::OneAccount);
    }
    let changed_at = forwarding
        .as_ref()
        .filter(|f| f.before.is_some())
        .map(|f| f.noticed_at);
    // The mail of each account, last first.
    let mail: Vec<Vec<&Row>> = members
        .iter()
        .map(|s| of_list(s).into_iter().map(|i| &s.rows[i]).collect())
        .collect();
    let lacking = || {
        members.iter().zip(&mail).find_map(|(side, rows)| {
            if side.recovering {
                return Some(Withheld::AccountRecovering);
            }
            if !side.complete {
                return Some(Withheld::ScanIncomplete);
            }
            let arrived = rows.first().map(|r| r.arrived_at);
            match (changed_at, arrived) {
                (None, Some(_)) => None,
                (None, None) => Some(Withheld::DeliveryUnproven),
                (Some(changed), Some(Some(at))) if at > changed => None,
                (Some(_), _) => Some(Withheld::ForwardingChanged),
            }
        })
    };
    withheld = withheld.or_else(lacking);
    let keeps = |rows: &[&Row]| rows.iter().any(|r| r.kept);
    let kept_in: Vec<_> = members
        .iter()
        .zip(&mail)
        .filter(|(_, rows)| keeps(rows))
        .map(|(side, _)| side.name.clone())
        .collect();
    let blocked_by: Vec<_> = unsettled
        .iter()
        .filter(|r| mail.iter().flatten().any(|row| r.blocks(&row.own.list())))
        .map(|r| r.id.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let newest = || mail.iter().filter_map(|rows| rows.first().copied());
    // The account with the last mail holds the current link. The first one wins a tie.
    let mut by_arrival: Vec<_> = newest().collect();
    by_arrival.sort_by_key(|r| std::cmp::Reverse(r.arrived_at));
    let mut requests: Vec<ActionPlan> = Vec::new();
    for request in by_arrival.iter().flat_map(|r| &r.requests) {
        if !requests.iter().any(|r| r.method == request.method) {
            requests.push(request.clone());
        }
    }
    withheld = withheld
        .or((!kept_in.is_empty()).then_some(Withheld::Kept))
        .or((!blocked_by.is_empty()).then_some(Withheld::EarlierRequest))
        .or(requests.is_empty().then_some(Withheld::NoMethod));
    Some(Offer {
        id: digest(format!("{alias}\n{list_id}").as_bytes()),
        alias: alias.into(),
        list_id: list_id.into(),
        accounts: members
            .iter()
            .zip(&mail)
            .map(|(side, rows)| Member {
                name: side.name.clone(),
                subscription: rows.first().map(|r| r.own.subscription.clone()),
            })
            .collect(),
        methods: if withheld.is_none() {
            requests.iter().map(|r| r.method.clone()).collect()
        } else {
            Vec::new()
        },
        withheld,
        kept_in,
        blocked_by,
        forwarding,
        proven_until: proven.ok().map(|p| p.until),
        rows: sides
            .iter()
            .flat_map(|s| of_list(s).into_iter().map(|i| &s.rows[i].own))
            .map(|own| (own.account.clone(), own.subscription.clone()))
            .collect(),
        copies: newest().map(|r| r.own.clone()).collect(),
        requests,
    })
}

/// What brings the copies of the shared requests together again.
#[derive(Default)]
pub(crate) struct Comparison {
    /// The events that a copy lacks: the position of its account, the ID of the
    /// record and the event.
    pub missing: Vec<(usize, String, Event)>,
    /// The requests that only the user can settle, with what each copy says.
    pub disputed: BTreeMap<String, Vec<Version>>,
}
/// What a copy last recorded about its request. A dismissal says nothing about it.
fn last_event(action: &Action) -> Option<&Event> {
    action
        .events
        .iter()
        .rfind(|e| !matches!(e.step, Step::Approved { .. } | Step::Dismissed))
}
/// Whether Mailroom itself saw how the request ended.
fn observed(step: &Step) -> bool {
    match step {
        Step::Answered { code } => *code >= 200,
        Step::MailReply { outcome } => !matches!(outcome, smtp::Outcome::Uncertain { .. }),
        Step::NotSent | Step::DraftOpened => true,
        _ => false,
    }
}
/// Compares the copies of every shared request. The one result that Mailroom
/// observed itself belongs in every copy. When it observed different ones, or
/// only the user's own notes differ, the copies stay in dispute.
pub(crate) fn compare(accounts: &[(AccountName, &AccountState)]) -> Comparison {
    let mut copies: BTreeMap<&str, Vec<(usize, &Action)>> = BTreeMap::new();
    for (i, (_, state)) in accounts.iter().enumerate() {
        for action in (state.unsubscribe.actions.iter()).filter(|a| a.shared.is_some()) {
            copies.entry(&action.id).or_default().push((i, action));
        }
    }
    let mut comparison = Comparison::default();
    for (id, copies) in copies {
        let step = |action| last_event(action).map(|e| &e.step);
        if copies.iter().all(|(_, a)| step(a) == step(copies[0].1)) {
            continue;
        }
        let seen = |which: fn(&Step) -> bool| {
            let mut distinct: Vec<&Event> = Vec::new();
            for event in copies.iter().flat_map(|(_, a)| &a.events) {
                if which(&event.step) && !distinct.iter().any(|d| d.step == event.step) {
                    distinct.push(event);
                }
            }
            distinct
        };
        let marks = seen(|s| matches!(s, Step::MarkedSent | Step::MarkedNotSent));
        let mut results = seen(observed);
        if results.is_empty() && marks.is_empty() {
            results = seen(|s| !matches!(s, Step::Approved { .. } | Step::Dismissed));
        }
        if let [result] = results[..] {
            for (account, action) in &copies {
                if step(action) != Some(&result.step) {
                    let missing = (*account, id.to_owned(), result.clone());
                    comparison.missing.push(missing);
                }
            }
            continue;
        }
        let mut versions: Vec<_> = copies
            .iter()
            .map(|(i, action)| Version {
                name: accounts[*i].0.clone(),
                claim: events::claim(action),
                event: last_event(action).cloned(),
            })
            .collect();
        versions.sort_by(|a, b| a.name.cmp(&b.name));
        comparison.disputed.insert(id.to_owned(), versions);
    }
    comparison
}
