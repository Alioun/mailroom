//! What an account's subscription actions need besides its mail: proof that it
//! may send from an alias, and a connection to the alias provider that forwards
//! to it. This module keeps the evidence and says what state each need is in.
//! It sends nothing itself. `simplelogin` holds the only request it relies on.
pub(crate) mod simplelogin;
#[cfg(test)]
pub(crate) mod tests;
use super::{safety::Mail, uris};
use crate::{
    acquisition::{
        ConnectionState, KeySlot, Provider,
        takeout::{TAKEOUT_ADAPTER, TAKEOUT_FOLDER},
    },
    census::{AccountState, Direction, HeaderRecord, MessageRecord, ScanState},
    send::{
        smtp::{Outcome, Stage},
        wiring::submission,
    },
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use zeroize::Zeroizing;

/// How many changes of one alias's forwarding stay on record.
const FORWARDING_LIMIT: usize = 32;
/// How many senders **Addresses** names for one alias.
const SENDER_LIMIT: usize = 10;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Aggregate {
    /// The connected alias provider. Its API key is in the credential store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias_provider: Option<Connection>,
    /// Where each alias forwarded, oldest first. A new record starts when it changes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub forwarding: BTreeMap<String, Vec<Forwarding>>,
    /// What is known about sending from each alias.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sending: BTreeMap<String, Sending>,
}
impl Aggregate {
    pub(crate) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    /// Where the credential store keeps the API key.
    pub key: KeySlot,
    pub connected_at: i64,
    /// The last check that read every forwarding record.
    pub succeeded_at: i64,
    /// The check after it that failed, if any.
    pub failed: Option<FailedCheck>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FailedCheck {
    pub at: i64,
    pub reason: ReadFailure,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadFailure {
    /// The provider no longer accepts the key.
    KeyRefused,
    /// No usable answer, so nothing is known about the key or the aliases.
    Unreachable,
}
/// Where an alias forwarded between two dates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Forwarding {
    /// Sorted. Empty when the alias is switched off or gone.
    pub forwards_to: Vec<String>,
    pub noticed_at: i64,
    pub checked_at: i64,
}
/// Every alias the provider listed, and where it forwards now.
pub(crate) type Listing = BTreeMap<String, Vec<String>>;

/// Evidence about one alias as a sender. It holds for one login and mail server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sending {
    pub login: String,
    pub server: String,
    /// The test message Mailroom still looks for in the mailbox.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<SentTest>,
    /// When the test message that arrived from the alias was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proved_at: Option<i64>,
    /// When a server refused or replaced the alias as sender.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused_at: Option<i64>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SentTest {
    pub message_id: String,
    pub sent_at: i64,
}

fn own_login(state: &AccountState) -> &str {
    state.census.account_login.as_deref().unwrap_or_default()
}
fn server(provider: Provider) -> String {
    let (host, port) = submission(provider);
    format!("{host}:{port}")
}
/// The evidence for `alias` that still fits the account's login and mail server.
fn sending<'a>(state: &'a AccountState, provider: Provider, alias: &str) -> Option<&'a Sending> {
    state
        .setup
        .sending
        .get(alias)
        .filter(|s| s.login == own_login(state) && s.server == server(provider))
}
/// Whether the account may send as `address`: its own login, or a tested alias.
pub(crate) fn may_send_from(state: &AccountState, provider: Provider, address: &str) -> bool {
    (!address.is_empty() && address == own_login(state))
        || sending(state, provider, address).is_some_and(|s| s.proved_at.is_some())
}

/// The alias that received a message, and whether an alias provider relayed it.
/// `None` when the message came to the account's own login or to no single address.
pub(super) fn alias(state: &AccountState, headers: &HeaderRecord) -> Option<(String, bool)> {
    let relayed = headers
        .evidence
        .get("x-simplelogin-envelope-to")
        .filter(|v| v.len() == 1)
        .map(|v| {
            v[0].trim()
                .trim_matches(['<', '>'])
                .trim()
                .to_ascii_lowercase()
        });
    let (address, relayed) = match (relayed, headers.delivered_to.as_slice()) {
        (Some(address), _) => (address, true),
        (None, [one]) => (one.address.clone(), false),
        _ => return None,
    };
    (crate::rules::config::mailbox(&address) && address != own_login(state))
        .then_some((address, relayed))
}
fn received(state: &AccountState) -> impl Iterator<Item = &MessageRecord> {
    state
        .census
        .folders
        .values()
        .flat_map(|f| f.messages.values())
        .filter(|m| m.headers.direction == Direction::Received)
}

/// Records what the provider just listed, for the aliases this account's mail
/// came through. An alias on record that the list no longer names forwards nowhere.
pub(crate) fn record_forwarding(
    state: &mut AccountState,
    listing: &Listing,
    key: KeySlot,
    at: i64,
) {
    let mut aliases: BTreeSet<String> = received(state)
        .filter_map(|m| alias(state, &m.headers))
        .map(|(address, _)| address)
        .filter(|address| listing.contains_key(address))
        .collect();
    aliases.extend(state.setup.forwarding.keys().cloned());
    for alias in aliases {
        let forwards_to = listing.get(&alias).cloned().unwrap_or_default();
        let records = state.setup.forwarding.entry(alias).or_default();
        match records.last_mut() {
            Some(last) if last.forwards_to == forwards_to => last.checked_at = at,
            _ => records.push(Forwarding {
                forwards_to,
                noticed_at: at,
                checked_at: at,
            }),
        }
        if records.len() > FORWARDING_LIMIT {
            records.remove(0);
        }
    }
    let connected_at = state
        .setup
        .alias_provider
        .as_ref()
        .map_or(at, |c| c.connected_at);
    state.setup.alias_provider = Some(Connection {
        key,
        connected_at,
        succeeded_at: at,
        failed: None,
    });
}

/// A code for one test message, which nobody can guess before it is sent.
pub(crate) fn test_code() -> String {
    format!("{:032x}", rand::random::<u128>())
}
/// `direct` says whether saved mail arrived at the alias without a relay.
fn test_blocked(state: &AccountState, direct: bool) -> Option<TestBlocked> {
    if !crate::rules::config::mailbox(own_login(state)) {
        Some(TestBlocked::Login)
    } else {
        (!direct).then_some(TestBlocked::NoMail)
    }
}
/// The one message that tests sending from `alias`, from there to the account's
/// login. Its Message-ID follows from the text, so `code` makes both unique.
pub(crate) fn test_mail(state: &AccountState, alias: &str, code: &str) -> Result<Mail, String> {
    let to = own_login(state);
    if code.len() != 32 || !code.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Test code".into());
    }
    let direct =
        received(state).any(|m| self::alias(state, &m.headers) == Some((alias.to_owned(), false)));
    match test_blocked(state, direct) {
        None => {}
        Some(TestBlocked::NoMail) => {
            return Err("Mailroom has no mail that arrived at this address".into());
        }
        Some(TestBlocked::Login) => {
            return Err("Mailroom cannot write to this account's login".into());
        }
    }
    // The text stays ASCII, so every mail server takes it as it is.
    Ok(Mail {
        to: to.into(),
        from: alias.into(),
        subject: Zeroizing::new("Sending test / Sendetest".into()),
        body: Zeroizing::new(format!(
            "This message checks that {alias} works as a sender. You can delete it.\n\nDiese Nachricht testet, ob {alias} als Absender funktioniert. Danach kannst du sie entfernen.\n\nCode: {code}\n"
        )),
    })
}
/// Records that the test message is about to be sent. An earlier proof stays
/// until this test says something else.
pub(crate) fn begin_test(state: &mut AccountState, provider: Provider, mail: &Mail, at: i64) {
    let mut entry = sending(state, provider, &mail.from)
        .cloned()
        .unwrap_or(Sending {
            login: own_login(state).into(),
            server: server(provider),
            waiting: None,
            proved_at: None,
            refused_at: None,
        });
    entry.waiting = mail.message_id(at).map(|message_id| SentTest {
        message_id,
        sent_at: at,
    });
    state.setup.sending.insert(mail.from.clone(), entry);
}
/// Keeps what the mail server's answer to any message says about `from` as a
/// sender. A refused sender also ends the test that waits for it.
pub(crate) fn note_answer(state: &mut AccountState, from: &str, outcome: &Outcome, at: i64) {
    let Some(entry) = state.setup.sending.get_mut(from) else {
        return;
    };
    if refuses_sender(outcome) {
        entry.proved_at = None;
        entry.refused_at = Some(at);
        entry.waiting = None;
    }
}
/// Keeps the answer to the test message itself. A test the server did not take
/// is over, so Mailroom stops looking for it.
pub(crate) fn note_test_answer(state: &mut AccountState, from: &str, outcome: &Outcome, at: i64) {
    note_answer(state, from, outcome, at);
    if matches!(outcome, Outcome::NotSent { .. } | Outcome::Rejected { .. })
        && let Some(entry) = state.setup.sending.get_mut(from)
    {
        entry.waiting = None;
    }
}
/// Whether the answer means that this login may not send from this address.
pub(crate) fn refuses_sender(outcome: &Outcome) -> bool {
    match outcome {
        // 530, 535 and 538 ask for a login, 552 is about the size.
        Outcome::NotSent {
            stage: Stage::Mail,
            code: Some(code),
        } => (500..600).contains(code) && ![530, 535, 538, 552].contains(code),
        _ => false,
    }
}
/// The folders whose mail the latest scan read from the provider in full, when
/// that scan began at or after `at`. Imported mail is never among them.
fn read_since<'a>(state: &'a AccountState, mail_server: &str, at: i64) -> BTreeSet<&'a str> {
    let facts = &state.census.acquisition;
    let (Some(latest), Some(read)) = (&facts.latest, &facts.last_successful) else {
        return BTreeSet::new();
    };
    if latest.state != ScanState::Complete
        || latest.id != read.attempt_id
        || latest.started_at < at
        || server(read.provider) != mail_server
        || read.adapter == TAKEOUT_ADAPTER
    {
        return BTreeSet::new();
    }
    read.folders
        .iter()
        .filter(|f| f.selected_complete && f.name != TAKEOUT_FOLDER)
        .map(|f| f.name.as_str())
        .collect()
}
/// Looks for each awaited test message in what a scan read from the provider
/// after it was sent, and keeps what it shows. Returns whether anything changed.
pub(crate) fn settle(state: &mut AccountState) -> bool {
    let mut found = Vec::new();
    for (alias, entry) in &state.setup.sending {
        let Some(sent) = entry.waiting.as_ref() else {
            continue;
        };
        if entry.login != own_login(state) {
            continue;
        }
        let read = read_since(state, &entry.server, sent.sent_at);
        let hash = super::digest(sent.message_id.as_bytes());
        let arrived = state
            .census
            .folders
            .iter()
            .filter(|(name, _)| read.contains(name.as_str()))
            .flat_map(|(_, f)| f.messages.values())
            .find(|m| {
                // Gmail keeps one copy of a message to oneself, marked as sent and as inbox.
                m.headers.message_id_hash.as_ref() == Some(&hash)
                    && (m.headers.direction == Direction::Received
                        || m.gmail_labels
                            .iter()
                            .any(|l| l.eq_ignore_ascii_case("\\Inbox")))
            });
        if let Some(m) = arrived {
            let kept = matches!(m.headers.from.as_slice(), [from] if from.address == *alias);
            found.push((alias.clone(), sent.sent_at, kept));
        }
    }
    for (alias, sent_at, kept) in &found {
        let entry = state.setup.sending.get_mut(alias).expect("found above");
        entry.waiting = None;
        entry.proved_at = kept.then_some(*sent_at);
        entry.refused_at = (!kept).then_some(*sent_at);
    }
    !found.is_empty()
}

/// What a need of the subscription actions is in. Only `NotSetUp` and `Expired`
/// have a fix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Ready,
    NotSetUp,
    Expired,
    /// This provider or Mailroom's connection to it cannot do it.
    Unavailable,
    /// Mailroom only reads this account, because it is not in the vault.
    NoVault,
    /// Mailroom could not check it.
    Unknown,
}
#[derive(Debug, Serialize)]
pub struct Need {
    pub state: State,
    pub checked_at: Option<i64>,
    pub succeeded_at: Option<i64>,
}
impl Need {
    fn unchecked(state: State) -> Self {
        Self {
            state,
            checked_at: None,
            succeeded_at: None,
        }
    }
}
#[derive(Debug, Serialize)]
pub struct Needs {
    /// Reading the mailbox and sending from its own login.
    pub mailbox: Need,
    pub one_click: Need,
    /// Activating a filing rule at the provider.
    pub filing: Need,
    /// Reading where aliases forward.
    pub alias_provider: Need,
}
#[derive(Debug, Serialize)]
pub struct AliasView {
    pub address: String,
    /// Whether an alias provider relays it, rather than the mail provider owning it.
    pub relayed: bool,
    pub messages: usize,
    pub senders: Vec<SenderUse>,
    /// Sending from it, when a list there takes unsubscribe messages by email.
    pub sending: Option<SendingView>,
    pub forwarding: Option<ForwardingView>,
}
#[derive(Debug, Serialize)]
pub struct SenderUse {
    pub sender: String,
    pub messages: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TestBlocked {
    /// No saved mail arrived directly at the alias.
    NoMail,
    /// Mailroom cannot address a message to the account's login.
    Login,
}
#[derive(Debug, Serialize)]
pub struct SendingView {
    pub state: State,
    /// Why no test can run now.
    pub blocked: Option<TestBlocked>,
    pub waiting_since: Option<i64>,
    pub proved_at: Option<i64>,
    pub refused_at: Option<i64>,
}
/// Where an alias forwards.
#[derive(Debug, Serialize)]
pub struct ForwardingView {
    pub records: Vec<Forwarding>,
    /// Whether the last record is what the provider says now, as far as Mailroom can check.
    pub current: bool,
    /// Whether the forwarding changed and no mail reached this account through
    /// the alias since Mailroom noticed it.
    pub changed: bool,
}
#[derive(Debug, Serialize)]
pub struct View {
    pub needs: Needs,
    pub aliases: Vec<AliasView>,
}

/// What the server knows about an account beyond its saved state.
#[derive(Clone, Copy)]
pub(crate) struct Access {
    pub connection: ConnectionState,
    /// Whether the provider's own signature results are established, which an
    /// automatic request requires.
    pub one_click: bool,
    /// Whether the last check of the rules at the provider still holds.
    pub rules_current: bool,
    /// Whether Mailroom may do more for this account than read it.
    pub writable: bool,
}
/// Every need and alias of one account.
pub(crate) fn view(state: &AccountState, provider: Provider, access: Access) -> View {
    let needs = Needs {
        mailbox: mailbox(state, access.connection),
        one_click: Need::unchecked(match access {
            Access {
                one_click: false, ..
            } => State::Unavailable,
            Access {
                writable: false, ..
            } => State::NoVault,
            _ => State::Ready,
        }),
        filing: filing(state, provider, access),
        alias_provider: if access.writable {
            alias_provider(state)
        } else {
            Need::unchecked(State::NoVault)
        },
    };
    let current = needs.alias_provider.state == State::Ready;
    let mut aliases = aliases(state, provider, current);
    if !access.writable {
        for sending in aliases.iter_mut().filter_map(|a| a.sending.as_mut()) {
            sending.state = State::NoVault;
        }
    }
    View { aliases, needs }
}
fn mailbox(state: &AccountState, connection: ConnectionState) -> Need {
    let latest = state.census.acquisition.latest.as_ref();
    let succeeded_at = state.census.last_completed_at;
    Need {
        state: match connection {
            ConnectionState::Failed => State::Expired,
            ConnectionState::Observed if latest.is_none_or(|a| a.state != ScanState::Failed) => {
                State::Ready
            }
            _ => State::Unknown,
        },
        checked_at: latest
            .map(|a| a.finished_at.unwrap_or(a.started_at))
            .max(succeeded_at),
        succeeded_at,
    }
}
/// Whether the provider refused the last sign-in to read its rules.
pub(crate) fn filing_ended(state: &AccountState) -> bool {
    use crate::census::sieve::Failure;
    let latest = state.sieve.latest.as_ref();
    matches!(
        latest.and_then(|a| a.failure),
        Some(Failure::Refused | Failure::CredentialUnavailable)
    )
}
fn filing(state: &AccountState, provider: Provider, access: Access) -> Need {
    if provider == Provider::Gmail {
        return Need::unchecked(State::Unavailable);
    }
    if !access.writable {
        return Need::unchecked(State::NoVault);
    }
    let latest = state.sieve.latest.as_ref();
    let succeeded_at = state
        .sieve
        .last_successful
        .as_ref()
        .map(|b| b.observed_at as i64);
    Need {
        state: match latest.and_then(|a| a.failure) {
            _ if filing_ended(state) => State::Expired,
            None if access.rules_current => State::Ready,
            None if latest.is_none() => State::NotSetUp,
            // The check failed, or something changed the rules or the account since.
            _ => State::Unknown,
        },
        checked_at: latest
            .map(|a| a.finished_at.unwrap_or(a.started_at) as i64)
            .max(succeeded_at),
        succeeded_at,
    }
}
fn alias_provider(state: &AccountState) -> Need {
    let Some(connection) = &state.setup.alias_provider else {
        return Need::unchecked(State::NotSetUp);
    };
    let failed = connection.failed.as_ref();
    Need {
        state: match failed.map(|f| f.reason) {
            None => State::Ready,
            Some(ReadFailure::KeyRefused) => State::Expired,
            Some(ReadFailure::Unreachable) => State::Unknown,
        },
        checked_at: Some(failed.map_or(connection.succeeded_at, |f| f.at)),
        succeeded_at: Some(connection.succeeded_at),
    }
}
fn aliases(state: &AccountState, provider: Provider, current: bool) -> Vec<AliasView> {
    #[derive(Default)]
    struct Use {
        relayed: bool,
        direct: bool,
        mail_requests: bool,
        senders: BTreeMap<String, usize>,
    }
    let mut uses: BTreeMap<String, Use> = BTreeMap::new();
    for m in received(state) {
        let h = &m.headers;
        let (Some((address, relayed)), Some(sender)) = (alias(state, h), &h.effective_sender)
        else {
            continue;
        };
        let used = uses.entry(address).or_default();
        used.relayed |= relayed;
        used.direct |= !relayed;
        used.mail_requests |= !relayed && uris(h).iter().any(|u| u.starts_with("mailto:"));
        *used.senders.entry(sender.address.clone()).or_default() += 1;
    }
    // Evidence stays visible after the mail behind it is gone.
    for address in state.setup.sending.keys() {
        uses.entry(address.clone()).or_default().mail_requests = true;
    }
    for address in state.setup.forwarding.keys() {
        uses.entry(address.clone()).or_default().relayed = true;
    }
    uses.into_iter()
        .map(|(address, used)| {
            let mut senders: Vec<_> = used
                .senders
                .into_iter()
                .map(|(sender, messages)| SenderUse { sender, messages })
                .collect();
            senders.sort_by(|a, b| b.messages.cmp(&a.messages).then(a.sender.cmp(&b.sender)));
            AliasView {
                relayed: used.relayed,
                messages: senders.iter().map(|s| s.messages).sum(),
                sending: used.mail_requests.then(|| {
                    sending_view(
                        sending(state, provider, &address),
                        test_blocked(state, used.direct),
                    )
                }),
                forwarding: state
                    .setup
                    .forwarding
                    .get(&address)
                    .map(|records| ForwardingView {
                        records: records.clone(),
                        current,
                        changed: awaits_delivery(state, &address, records),
                    }),
                senders: {
                    senders.truncate(SENDER_LIMIT);
                    senders
                },
                address,
            }
        })
        .collect()
}
fn awaits_delivery(state: &AccountState, address: &str, records: &[Forwarding]) -> bool {
    let [_, .., last] = records else {
        return false;
    };
    let mut folders = state.census.folders.iter();
    !folders.any(|(name, folder)| {
        name != TAKEOUT_FOLDER
            && folder.messages.values().any(|m| {
                m.headers.direction == Direction::Received
                    && alias(state, &m.headers).is_some_and(|(to, _)| to == address)
                    && super::candidates::arrival(m).is_some_and(|at| at > last.noticed_at)
            })
    })
}
fn sending_view(known: Option<&Sending>, blocked: Option<TestBlocked>) -> SendingView {
    let waiting_since = known.and_then(|s| s.waiting.as_ref()).map(|w| w.sent_at);
    let proved_at = known.and_then(|s| s.proved_at);
    SendingView {
        state: match (proved_at, waiting_since) {
            (Some(_), _) => State::Ready,
            (None, Some(_)) => State::Unknown,
            (None, None) => State::NotSetUp,
        },
        blocked,
        waiting_since,
        proved_at,
        refused_at: known.and_then(|s| s.refused_at),
    }
}
