use super::*;
use crate::census::{
    Direction, HeaderRecord, MessageRecord, ScanState,
    report::{Counts, SenderClass, classify},
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
enum ListIdentity {
    Absent,
    Exact(String),
    Ambiguous(String),
}
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
struct SubscriptionKey {
    sender: String,
    recipient: String,
    recipient_uncertainty: Option<String>,
    list: ListIdentity,
}
#[derive(Serialize)]
pub struct Candidate {
    pub id: String,
    /// The same for every row of one list at one address, in every account.
    pub list_key: String,
    pub account: String,
    pub sender: String,
    pub domain: Option<String>,
    pub recipient: String,
    pub recipient_evidence: String,
    /// The alias this mail came through, unless it came to the account's own login.
    pub alias: Option<String>,
    pub list_id: Option<String>,
    /// The list's name as the sender wrote it. `list_id` is in lowercase.
    pub list_name: Option<String>,
    /// When the last message of this row arrived, by the provider's time. The row
    /// with the last one names the list.
    pub last_arrival: Option<i64>,
    pub list_evidence: String,
    pub class: SenderClass,
    pub count_12_months: usize,
    pub read_share: Option<f64>,
    pub newest_dated_seen_message: Option<i64>,
    pub unread_volume: usize,
    pub rank: usize,
    pub suggestion: subscription_rules::Suggestion,
    pub flags_known: bool,
    pub authentication: String,
    pub original_header_survives: bool,
    pub relay_alias_initially_selected: bool,
    pub methods: Vec<Method>,
    /// Whether Mailroom could send the message itself if a test proved the
    /// receiving address as a sender.
    pub needs_sender_proof: bool,
    pub role: String,
    pub source: String,
    pub header_digest: String,
    pub source_ids: Vec<String>,
    pub follow_up: subscription_rules::FollowUp,
    /// The accepted request behind `follow_up`, and the time after which a new
    /// message needs attention.
    pub follow_up_request: Option<String>,
    pub follow_up_from: Option<i64>,
    /// The messages of this row, each with its arrival and whether it is in the
    /// inbox now.
    #[serde(skip)]
    arrivals: Vec<(String, Option<i64>, bool)>,
    /// When the user saved the filing rule in force for this list in this account.
    #[serde(skip)]
    filed_since: Option<i64>,
    /// Requests with an unknown outcome that may already have reached this list.
    pub request_blocked_by: Vec<String>,
}
impl Candidate {
    /// Whether a **Keep** in force blocks requests to this list.
    pub(super) fn kept(&self) -> bool {
        self.suggestion.verdict
            == subscription_rules::Verdict::LeftOut(subscription_rules::Cause::Keep)
    }
    pub(super) fn list(&self) -> subscription_rules::List<'_> {
        subscription_rules::List {
            subscription: &self.id,
            sender: &self.sender,
            recipient: &self.recipient,
            list_id: self.list_id.as_deref(),
        }
    }
}
#[derive(Serialize)]
pub struct Report {
    pub version: String,
    pub complete: bool,
    pub revision: u64,
    pub as_of: i64,
    pub last_completed_at: Option<i64>,
    pub census_age_seconds: Option<i64>,
    pub rows: Vec<Candidate>,
    pub warnings: Vec<String>,
    /// This account's requests with an unknown outcome.
    #[serde(skip)]
    pub(crate) unsettled: Vec<Unsettled>,
}
impl Report {
    /// Withdraws every request that could repeat one of `requests`, whichever
    /// account sent it, and names it once. Filing rules, **Keep** and cleanup stay available.
    pub(crate) fn block(&mut self, requests: &[Unsettled]) {
        for row in &mut self.rows {
            let blocks: Vec<_> = requests
                .iter()
                .filter(|r| r.blocks(&row.list()) && !row.request_blocked_by.contains(&r.id))
                .map(|r| r.id.clone())
                .collect();
            if !blocks.is_empty() {
                row.methods.retain(|m| !subscription_rules::is_request(m));
                row.request_blocked_by.extend(blocks);
                if !matches!(
                    row.suggestion.verdict,
                    subscription_rules::Verdict::LeftOut(_)
                ) {
                    row.suggestion.verdict =
                        subscription_rules::Verdict::LeftOut(subscription_rules::Cause::Request);
                }
            }
        }
    }
}
/// Judges the mail since each request over every row of its list, whichever
/// sender name or account a row belongs to. `history` runs in time order.
pub(crate) fn judge_follow_up(rows: &mut [&mut Candidate], history: &[Record], now: i64) {
    let judged: Vec<_> = {
        let lists: Vec<_> = rows.iter().map(|row| row.list()).collect();
        let mut arrivals: BTreeMap<&str, Vec<_>> = BTreeMap::new();
        for row in rows.iter() {
            let list = arrivals.entry(&row.list_key).or_default();
            list.extend((row.arrivals.iter()).map(|(identity, at, inbox)| {
                subscription_rules::Arrival {
                    identity,
                    at: *at,
                    inbox: *inbox,
                    filed_since: row.filed_since,
                }
            }));
        }
        rows.iter()
            .zip(&lists)
            .map(|(row, list)| {
                let arrivals = arrivals[row.list_key.as_str()].iter().copied();
                (
                    subscription_rules::follow_up(history, &lists, list, arrivals, now),
                    subscription_rules::grace(history, &lists, list).unzip(),
                )
            })
            .collect()
    };
    for (row, (follow_up, (request, from))) in rows.iter_mut().zip(judged) {
        row.follow_up = follow_up;
        row.follow_up_request = request;
        row.follow_up_from = from;
    }
}
/// This account's requests with an unknown outcome, without building a report
/// for an account that has none.
pub(crate) fn unsettled(
    state: &AccountState,
    provider: Provider,
    keys: &CensusKeys,
    as_of: i64,
    trust: Trust<'_>,
) -> Result<Vec<Unsettled>, String> {
    if !state
        .unsubscribe
        .records()
        .iter()
        .any(|r| outcome_unknown(&r.entry))
    {
        return Ok(Vec::new());
    }
    Ok(report(state, provider, keys, as_of, trust)?.unsettled)
}
/// What the census holds about the messages of one row.
struct RowFacts<'a> {
    bulk: bool,
    messages: Vec<&'a Message<'a>>,
}
struct Message<'a> {
    headers: &'a HeaderRecord,
    identity: String,
    at: Option<i64>,
    inbox: bool,
    read: Option<bool>,
    proven: bool,
    imported: bool,
    /// Whether people can write to the list.
    discussion: bool,
}
/// Joins the rows of one list. A new sender name or list name starts a new row,
/// and the suggestion is about the list. `naming` holds all received mail that
/// names the list, with or without a row. A message in it that may have reached
/// `recipient` can prevent a suggestion.
fn evidence<'a>(
    rows: &[&'a RowFacts<'a>],
    naming: &[&'a Message<'a>],
    recipient: &str,
    scanned_at: Option<i64>,
) -> subscription_rules::Evidence<'a> {
    let possible: Vec<_> = (naming.iter().copied())
        .filter(|m| !m.imported && may_have_reached(m.headers, recipient))
        .collect();
    subscription_rules::Evidence {
        scanned_at,
        bulk: rows.iter().any(|r| r.bulk) && !possible.iter().any(|m| m.discussion),
        deliveries: rows
            .iter()
            .flat_map(|r| r.messages.iter().copied())
            .map(|m| (m, m.proven))
            .chain(possible.iter().map(|m| (*m, false)))
            .filter(|(m, _)| !m.imported)
            .map(|(m, proven)| subscription_rules::Delivery {
                identity: &m.identity,
                at: m.at,
                inbox: m.inbox,
                read: m.read,
                proven,
            })
            .collect(),
    }
}
/// What Mailroom may rely on in this account's mail.
#[derive(Clone, Copy)]
pub(crate) struct Trust<'a> {
    /// Whether `Delivered-To` names the address that received the message.
    pub recipients: bool,
    /// The authserv-id of the provider's own `Authentication-Results`.
    pub authserv: Option<&'a str>,
}
impl Trust<'_> {
    /// Whether the message itself proves which address received it.
    fn proves_recipient(self, h: &HeaderRecord) -> bool {
        self.recipients && delivered_address(h).is_some()
    }
}
/// Whether no relay for alias addresses rewrote the headers.
fn original_headers(h: &HeaderRecord) -> bool {
    !h.evidence
        .keys()
        .any(|k| k.starts_with("x-simplelogin-") || k.starts_with("x-anonaddy-"))
}

pub(crate) fn uris(h: &HeaderRecord) -> Vec<String> {
    let Some(values) = h.evidence.get("list-unsubscribe").filter(|v| v.len() == 1) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for part in values[0].split(',') {
        let raw = part.trim();
        let Some(uri) = raw.strip_prefix('<').and_then(|s| s.strip_suffix('>')) else {
            return Vec::new();
        };
        if uri.contains(['<', '>']) {
            return Vec::new();
        }
        out.push(uri.into());
    }
    out
}
pub(crate) fn source<'a>(state: &'a AccountState, id: &str) -> Option<&'a MessageRecord> {
    state.census.folders.iter().find_map(|(name, f)| {
        f.messages
            .values()
            .find(|m| source_id(name, f.uidvalidity, m.uid) == id)
    })
}
fn source_id(folder: &str, validity: u32, uid: u32) -> String {
    digest(format!("{folder}/{validity}/{uid}").as_bytes())
}
/// The address the provider recorded as the receiving one. `To` and
/// `X-Original-To` only claim it, and more than one record leaves it open, even
/// when only one of them parses.
pub(crate) fn delivered_address(h: &HeaderRecord) -> Option<&str> {
    let recorded = h.evidence.get("delivered-to").map_or(0, Vec::len);
    match h.delivered_to.as_slice() {
        [only] if recorded == 1 => Some(&only.address),
        _ => None,
    }
}
/// Whether the message reached `address`, or could have, because no single
/// record says which address did.
pub(crate) fn may_have_reached(h: &HeaderRecord, address: &str) -> bool {
    match delivered_address(h) {
        Some(proven) => proven == address,
        None => [&h.delivered_to, &h.original_to, &h.to]
            .into_iter()
            .flatten()
            .any(|to| to.address == address),
    }
}
/// The address the headers name, proven or not, when they name exactly one.
fn receiving_address(h: &HeaderRecord) -> Option<&str> {
    let recipients = if !h.delivered_to.is_empty() {
        &h.delivered_to
    } else if !h.original_to.is_empty() {
        &h.original_to
    } else {
        &h.to
    };
    match recipients.as_slice() {
        [only] => Some(&only.address),
        _ => None,
    }
}
/// What a message's `List-Id` headers say about its list.
pub(crate) enum MessageList {
    Absent,
    Exact(String),
    /// The identifiers of repeated or unreadable headers, or of one header that
    /// names several lists.
    Ambiguous(Vec<String>),
}
pub(crate) fn message_list(h: &HeaderRecord) -> MessageList {
    let Some(headers) = h.evidence.get("list-id") else {
        return MessageList::Absent;
    };
    let identifiers: Vec<_> = headers
        .iter()
        .flat_map(|v| subscription_rules::list_identifiers(v))
        .filter(|id| !id.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    match (headers.as_slice(), identifiers.as_slice()) {
        ([header], [id]) if !header.chars().any(char::is_control) => MessageList::Exact(id.clone()),
        _ => MessageList::Ambiguous(identifiers),
    }
}
/// The name that a `List-Id` header shows before its identifier.
pub(super) fn list_name(header: &str) -> Option<String> {
    subscription_rules::list_identifier(header)?;
    let line = format!("List-Id: {}", header.rsplit_once('<')?.0);
    let decoded = mailparse::parse_header(line.as_bytes()).ok()?.0.get_value();
    let name = decoded.trim();
    let name = match name.strip_prefix('"').and_then(|n| n.strip_suffix('"')) {
        Some(quoted) => quoted.replace("\\\"", "\"").trim().to_owned(),
        None => name.to_owned(),
    };
    // A direction character could reorder the words around the name in an approval.
    let refused = |c: char| c.is_control() || turns_text(c);
    (!name.is_empty() && !name.contains(refused)).then_some(name)
}
/// Whether `c` is one of the Unicode characters that only set the reading direction.
fn turns_text(c: char) -> bool {
    matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}
fn arrival_identity(provider: Provider, source: &str, m: &MessageRecord) -> String {
    m.gmail_message_id
        .as_ref()
        .filter(|_| provider == Provider::Gmail)
        .map(|v| digest(format!("gmail/{v}").as_bytes()))
        .or_else(|| m.headers.message_id_hash.clone())
        .unwrap_or_else(|| source.into())
}
fn date(m: &MessageRecord) -> Option<i64> {
    chrono::DateTime::parse_from_rfc2822(m.headers.date.as_deref()?)
        .ok()
        .map(|d| d.timestamp())
}
/// Whether the message is in the inbox now. Gmail keeps it in All Mail and marks
/// it with a label.
fn in_inbox(provider: Provider, folder: &str, m: &MessageRecord) -> bool {
    folder.eq_ignore_ascii_case("INBOX")
        || provider == Provider::Gmail
            && m.gmail_labels
                .iter()
                .any(|l| l.eq_ignore_ascii_case(crate::backlog::gmail_label::INBOX))
}
fn seen(m: &MessageRecord) -> bool {
    m.flags.iter().any(|f| f.eq_ignore_ascii_case("\\Seen"))
}
fn arrival(m: &MessageRecord) -> Option<i64> {
    chrono::DateTime::parse_from_str(&m.internal_date, "%d-%b-%Y %H:%M:%S %z")
        .ok()
        .map(|d| d.timestamp())
}
pub(crate) fn report(
    state: &AccountState,
    provider: Provider,
    keys: &CensusKeys,
    as_of: i64,
    trust: Trust<'_>,
) -> Result<Report, String> {
    let census = &state.census;
    let base = census
        .report(keys, as_of, provider == Provider::Gmail)
        .map_err(|_| "Cannot derive unsubscribe census")?;
    let config = state
        .workspace
        .as_ref()
        .and_then(|w| {
            crate::rules::config::documents(
                &w.input.documents.preset_yaml,
                &w.input.documents.override_yaml,
            )
            .ok()
        })
        .map(|(_, c)| c);
    let mut canonical: BTreeMap<String, (String, MessageRecord)> = BTreeMap::new();
    let mut inbox = BTreeSet::new();
    // An imported archive shows neither the delivery time nor today's flags.
    let mut imported = BTreeSet::new();
    for (folder, f) in &census.folders {
        for m in f
            .messages
            .values()
            .filter(|m| m.headers.direction == Direction::Received)
        {
            let source = source_id(folder, f.uidvalidity, m.uid);
            let id = if provider == Provider::Gmail {
                m.gmail_message_id
                    .as_ref()
                    .map(|v| format!("gmail/{v}"))
                    .unwrap_or(source.clone())
            } else {
                source.clone()
            };
            if folder == crate::acquisition::takeout::TAKEOUT_FOLDER {
                imported.insert(source.clone());
            }
            let in_inbox = in_inbox(provider, folder, m);
            if let Some((first, prior)) = canonical.get_mut(&id) {
                if in_inbox {
                    inbox.insert(first.clone());
                }
                prior.flags.extend(m.flags.clone());
                prior.flags_observed &= m.flags_observed && prior.headers == m.headers;
            } else {
                if in_inbox {
                    inbox.insert(source.clone());
                }
                canonical.insert(id, (source, m.clone()));
            }
        }
    }
    let received: BTreeMap<&str, Message> = canonical
        .values()
        .map(|(source, m)| {
            let headers = &m.headers;
            // An empty identifier beside another leaves the list open.
            let list_named = matches!(message_list(headers), MessageList::Exact(_))
                && (headers.evidence["list-id"].iter())
                    .all(|v| subscription_rules::list_identifier(v).is_some());
            let message = Message {
                headers,
                identity: arrival_identity(provider, source, m),
                at: arrival(m),
                inbox: inbox.contains(source),
                read: m.flags_observed.then(|| seen(m)),
                proven: list_named && trust.proves_recipient(headers) && original_headers(headers),
                imported: imported.contains(source),
                discussion: classify(headers, false) == SenderClass::ListWithPeople,
            };
            (source.as_str(), message)
        })
        .collect();
    let mut groups: BTreeMap<SubscriptionKey, Vec<(String, &MessageRecord)>> = BTreeMap::new();
    for (source, m) in canonical.values() {
        let h = &m.headers;
        let Some(sender) = h.effective_sender.as_ref() else {
            continue;
        };
        let Some(class) = base
            .senders
            .iter()
            .find(|s| s.sender.as_deref() == Some(&sender.address))
        else {
            continue;
        };
        if class.class == SenderClass::Person {
            continue;
        }
        let recipient = receiving_address(h).unwrap_or_default().to_owned();
        let list = match h.evidence.get("list-id") {
            None => ListIdentity::Absent,
            Some(v)
                if v.len() == 1
                    && !v[0].trim().is_empty()
                    && !v[0].chars().any(char::is_control) =>
            {
                ListIdentity::Exact(v[0].trim().to_ascii_lowercase())
            }
            Some(v) => ListIdentity::Ambiguous(digest(
                &serde_json::to_vec(v).map_err(|_| "List evidence encoding")?,
            )),
        };
        let recipient_uncertainty = recipient.is_empty().then(|| {
            digest(
                &serde_json::to_vec(&(&h.delivered_to, &h.original_to, &h.to))
                    .expect("Recipient evidence encoding"),
            )
        });
        groups
            .entry(SubscriptionKey {
                sender: sender.address.clone(),
                recipient,
                recipient_uncertainty,
                list,
            })
            .or_default()
            .push((source.clone(), m));
    }
    let now = chrono::DateTime::from_timestamp(as_of, 0).ok_or("Invalid census date")?;
    let start = now
        .checked_sub_months(chrono::Months::new(12))
        .ok_or("Invalid census window")?
        .timestamp();
    let complete = base.complete && census.acquisition_state == ScanState::Complete;
    let mut rows = Vec::new();
    let mut facts = Vec::new();
    for (key, mut messages) in groups {
        let sender = key.sender.clone();
        let recipient = key.recipient.clone();
        let list_id = match &key.list {
            ListIdentity::Exact(v) => Some(v.clone()),
            _ => None,
        };
        let list_known = !matches!(key.list, ListIdentity::Ambiguous(_));
        let list_evidence = match key.list {
            ListIdentity::Absent => "absent_exact_from_fallback",
            ListIdentity::Exact(_) => "exact_full_header_ascii_casemap",
            ListIdentity::Ambiguous(_) => "ambiguous_no_from_fallback",
        }
        .to_owned();
        // The message that arrived last names the current way to unsubscribe, also
        // when it came after the review began.
        messages.sort_by_key(|(id, m)| {
            let dated = date(m).filter(|d| *d <= as_of);
            (arrival(m).or(dated), dated, id.clone())
        });
        let (source, newest) = messages.last().ok_or("Empty subscription")?;
        let h = &newest.headers;
        let classification = base
            .senders
            .iter()
            .find(|s| s.sender.as_deref() == Some(&sender))
            .ok_or("Sender missing")?;
        let mut counts = Counts::default();
        for (_, m) in &messages {
            counts.add(m, as_of);
        }
        let flags_known = messages.iter().all(|(_, m)| m.flags_observed);
        let read_12 = messages
            .iter()
            .filter(|(_, m)| seen(m) && date(m).is_some_and(|d| d >= start && d <= as_of))
            .count();
        let id = keys.identity_binding_for(
            b"mailroom/subscription/v1",
            &serde_json::to_vec(&(census.account.as_str(), &key))
                .map_err(|_| "Subscription encoding")?,
        );
        let header_digest = digest(&serde_json::to_vec(h).map_err(|_| "Header encoding")?);
        let authentication = authority::one_click(h, trust.authserv);
        let originals = original_headers(h);
        let recipient_known = trust.proves_recipient(h);
        let mut methods = vec![Method::Keep];
        let mut needs_sender_proof = false;
        let urls = uris(h);
        let valid_https = urls
            .iter()
            .filter(|s| s.starts_with("https://"))
            .collect::<Vec<_>>();
        if valid_https.len() == 1 && safety::Endpoint::parse(valid_https[0]).is_ok() {
            methods.push(Method::BrowserPreparation);
            if recipient_known
                && list_known
                && authentication == authority::PASS
                && originals
                && h.evidence
                    .get("list-unsubscribe-post")
                    .is_some_and(|v| v == &["List-Unsubscribe=One-Click"])
            {
                methods.push(Method::OneClick);
            }
        }
        if urls.iter().filter(|s| s.starts_with("mailto:")).count() == 1
            && urls
                .iter()
                .any(|s| safety::Mail::parse(s, &recipient).is_ok())
        {
            methods.push(Method::MailAppPreparation);
            if recipient_known && originals && list_known {
                if setup::may_send_from(state, provider, &recipient) {
                    methods.push(Method::LocalMail);
                } else {
                    needs_sender_proof = true;
                }
            }
        }
        let role = config
            .as_ref()
            .map(|c| {
                c.roles
                    .addresses
                    .get(&recipient)
                    .or_else(|| {
                        recipient
                            .split_once('@')
                            .and_then(|(_, d)| c.roles.domains.get(d))
                    })
                    .copied()
                    .unwrap_or(crate::rules::config::Role::Unknown)
            })
            .unwrap_or(crate::rules::config::Role::Unknown);
        let role = match role {
            crate::rules::config::Role::Personal => "personal",
            crate::rules::config::Role::Business => "business",
            _ => "unknown_or_mixed",
        }
        .to_owned();
        if recipient_known
            && role != "unknown_or_mixed"
            && !recipient.is_empty()
            && h.from.len() == 1
            && list_known
        {
            methods.push(Method::Mute);
        }
        if config
            .as_ref()
            .is_some_and(|c| c.ledger.iter().any(|e| e.address == recipient))
        {
            methods.push(Method::RetirementPreparation);
        }
        methods.sort_by_key(|m| match m {
            Method::OneClick => 0,
            Method::BrowserPreparation => 1,
            Method::MailAppPreparation => 2,
            Method::LocalMail => 3,
            Method::RetirementPreparation => 4,
            Method::Mute => 5,
            Method::Keep => 6,
            Method::RemoveMute => 7,
        });
        let source_ids: Vec<_> = messages
            .iter()
            .map(|(id, m)| arrival_identity(provider, id, m))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let own: Vec<_> = messages
            .iter()
            .map(|(id, _)| &received[id.as_str()])
            .collect();
        let arrivals = (own.iter())
            .map(|m| (m.identity.clone(), m.at, m.inbox))
            .collect();
        let last_arrival = own.iter().filter_map(|m| m.at).max();
        facts.push(RowFacts {
            bulk: (own.iter())
                .any(|m| !m.imported && classify(m.headers, false) == SenderClass::Bulk),
            messages: own,
        });
        let list_key = subscription_rules::List {
            subscription: &id,
            sender: &sender,
            recipient: &recipient,
            list_id: list_id.as_deref(),
        }
        .key();
        rows.push(Candidate {
            id,
            list_key,
            account: census.account.as_str().into(),
            sender,
            domain: classification.domain.clone(),
            recipient,
            alias: setup::alias(state, h).map(|(address, _)| address),
            recipient_evidence: if recipient_known {
                "provider_delivered_to"
            } else {
                "unknown_or_header_claim"
            }
            .into(),
            list_id,
            list_name: match h.evidence.get("list-id").map(Vec::as_slice) {
                Some([header]) => list_name(header),
                _ => None,
            },
            last_arrival,
            list_evidence,
            class: classification.class,
            count_12_months: counts.last_12_months,
            read_share: (flags_known && counts.last_12_months > 0)
                .then_some(read_12 as f64 / counts.last_12_months.max(1) as f64),
            newest_dated_seen_message: counts.latest_read_message_date,
            unread_volume: if flags_known {
                counts.last_12_months - read_12
            } else {
                0
            },
            rank: 0,
            suggestion: subscription_rules::Suggestion {
                verdict: subscription_rules::Verdict::NotSuggested,
                count: 0,
                dates: BTreeSet::new(),
            },
            flags_known,
            authentication: authentication.into(),
            original_header_survives: originals,
            relay_alias_initially_selected: false,
            methods,
            needs_sender_proof,
            role,
            source: source.clone(),
            header_digest,
            source_ids,
            follow_up: subscription_rules::FollowUp::NoRequest,
            follow_up_request: None,
            follow_up_from: None,
            arrivals,
            filed_since: None,
            request_blocked_by: Vec::new(),
        });
    }
    let lists: Vec<_> = rows.iter().map(Candidate::list).collect();
    let history = &state.unsubscribe.records();
    let unsettled = subscription_rules::unsettled(history, &lists);
    let scanned_at = census.last_completed_at.filter(|_| complete);
    let mut naming: BTreeMap<String, Vec<&Message>> = BTreeMap::new();
    for message in received.values() {
        let identifiers = match message_list(message.headers) {
            MessageList::Absent => continue,
            MessageList::Exact(id) => vec![id],
            MessageList::Ambiguous(ids) => ids,
        };
        for id in identifiers {
            naming.entry(id).or_default().push(message);
        }
    }
    let judged: Vec<_> = lists
        .iter()
        .map(|list| {
            let same_list: Vec<_> = lists
                .iter()
                .zip(&facts)
                .filter(|(other, _)| list.covers(other))
                .map(|(_, facts)| facts)
                .collect();
            let naming = list.identifier().and_then(|id| naming.get(id));
            let suggestion = subscription_rules::suggestion(
                history,
                &lists,
                list,
                &evidence(
                    &same_list,
                    naming.map_or(&[], Vec::as_slice),
                    list.recipient,
                    scanned_at,
                ),
                as_of,
            );
            let filed_since = subscription_rules::filed_since(history, &lists, list);
            (suggestion, filed_since)
        })
        .collect();
    let mut known: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for row in &rows {
        let list = known.entry(row.list_key.clone()).or_default();
        list.extend(row.source_ids.iter().cloned());
    }
    for (row, (suggestion, filed_since)) in rows.iter_mut().zip(judged) {
        // A request covers every message that Mailroom knew of its list.
        row.source_ids = known[&row.list_key].iter().cloned().collect();
        row.suggestion = suggestion;
        row.filed_since = filed_since;
        if row.kept() {
            row.methods.retain(|m| !subscription_rules::is_request(m));
        }
    }
    judge_follow_up(&mut rows.iter_mut().collect::<Vec<_>>(), history, as_of);
    rows.sort_by(|a, b| b.unread_volume.cmp(&a.unread_volume).then(a.id.cmp(&b.id)));
    for (i, row) in rows.iter_mut().enumerate() {
        row.rank = i + 1;
    }
    let mut report = Report { version: base.version, complete, revision: state.revision, as_of, last_completed_at: census.last_completed_at, census_age_seconds: census.last_completed_at.filter(|t| *t <= as_of).map(|t| as_of-t), rows, warnings: vec!["Date of a currently Seen message is not the time the owner read it. Missing flag evidence prevents suggestions.".into(), "Real DKIM/provider/recipient provenance remains unknown. Header syntax grants no send authority. Partial or old census needs explicit refresh.".into(), "Approve each account, receiving address and mailing list separately. Sender grouping grants no authority. No automatic alias disabling.".into()], unsettled: Vec::new() };
    report.block(&unsettled);
    report.unsettled = unsettled;
    Ok(report)
}
