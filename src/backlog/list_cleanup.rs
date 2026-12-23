//! Cleanup of the inbox messages of one mailing list at one receiving address.
//! It lists the matches, says which actions the account can carry out safely,
//! and rechecks the exact messages the user selected before each plan.

use super::{
    Change, Identity, Intent, MoveMethod, Operation, Plan, Scope, imap_move::Resolution,
    system_placement,
};
use crate::{
    acquisition::Provider,
    census::{AccountState, Census, FolderCensus, MessageRecord},
    unsubscribe::candidates::{MessageList, delivered_address, may_have_reached, message_list},
};
use chrono::{DateTime, Datelike, FixedOffset};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Messages in one cleanup. The selection has to fit the request body limit.
pub const LIMIT: usize = 2_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListScope {
    pub list_id: String,
    pub recipient: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Placement {
    Archive,
    File {
        folder: String,
    },
    Trash,
    /// Leaves the message in the inbox, for **Mark as read** alone. Since
    /// schema 38.
    Keep,
}
/// One selected message as the user saw it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selected {
    pub uid: u32,
    /// Digest of everything a recheck compares.
    pub state: String,
    pub read: bool,
    pub flagged: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListCleanup {
    pub scope: ListScope,
    pub placement: Placement,
    /// Marks the messages as read after they are filed. Since schema 38.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mark_read: bool,
    pub uidvalidity: u32,
    /// Empty in a plan, whose changes and set-aside messages replace it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub messages: Vec<Selected>,
}

/// Why a message stays out of a cleanup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    AmbiguousList,
    /// No proof that the provider delivered it to exactly this address.
    AmbiguousAddress,
    /// Same sender and address, without a list identifier.
    NoListId,
    Receipt,
    SystemMail,
    Deleted,
    MissingIdentity,
    LeftInbox,
    StarChanged,
    ReadStateChanged,
    Changed,
    AlreadyFiled,
    AlreadyRead,
    UnfinishedCleanup,
    /// A run moved it, and the saved scan is older than that.
    MovedSinceScan,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetAside {
    pub uid: u32,
    pub sender: String,
    pub reason: Reason,
}

#[derive(Debug, Serialize)]
pub struct Message {
    #[serde(flatten)]
    pub selected: Selected,
    pub sender: String,
    pub subject: String,
    /// When the provider received it, or none when that is unreliable.
    pub delivered: Option<i64>,
    pub read_known: bool,
    /// Whether **Select all** may include it.
    pub bulk: bool,
}
#[derive(Debug, Serialize)]
pub struct LeftOut {
    #[serde(flatten)]
    pub message: Message,
    pub reason: Reason,
}
/// Why the account cannot carry out an action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unavailable {
    NoArchive,
    NoFolder,
    NoTrash,
    /// The last scan saw a Gmail server without MOVE, the only command
    /// Mailroom uses for Trash there.
    NoMove,
}
#[derive(Debug, Serialize)]
pub struct Actions {
    pub archive: Option<Unavailable>,
    pub file: Option<Unavailable>,
    pub mark_read: Option<Unavailable>,
    pub trash: Option<Unavailable>,
    pub folders: Vec<String>,
}
#[derive(Debug, Serialize)]
pub struct Matches {
    pub scope: ListScope,
    pub uidvalidity: u32,
    pub scanned_at: Option<i64>,
    pub limit: usize,
    pub messages: Vec<Message>,
    pub left_out: Vec<LeftOut>,
    pub actions: Actions,
}

fn has_flag(m: &MessageRecord, flag: &str) -> bool {
    m.flags.iter().any(|f| f.eq_ignore_ascii_case(flag))
}
fn sender(m: &MessageRecord) -> String {
    m.headers
        .effective_sender
        .as_ref()
        .map(|s| s.address.clone())
        .unwrap_or_default()
}
fn delivered(m: &MessageRecord) -> Option<DateTime<FixedOffset>> {
    internal_date(&m.internal_date)
}
fn internal_date(value: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_str(value, "%d-%b-%Y %H:%M:%S %z").ok()
}
/// When the provider received a message, unless its date lies in the future.
fn received(value: &str, now: u64) -> Option<i64> {
    internal_date(value)
        .map(|d| d.timestamp())
        .filter(|at| u64::try_from(*at).is_ok_and(|at| at <= now))
}
/// Every observed fact a change relies on. `\Recent` only says which session
/// saw the message first.
fn state(m: &MessageRecord) -> String {
    let flags: BTreeSet<_> = m
        .flags
        .iter()
        .filter(|f| !f.eq_ignore_ascii_case("\\Recent"))
        .collect();
    let bytes = serde_json::to_vec(&(
        &m.headers.message_id_hash,
        &m.gmail_message_id,
        m.size,
        &m.internal_date,
        flags,
        &m.gmail_labels,
    ))
    .expect("message state encoding");
    data_encoding::HEXLOWER.encode(&Sha256::digest(bytes)[..8])
}
fn describe(m: &MessageRecord, now: u64) -> Message {
    let flagged = has_flag(m, "\\Flagged");
    let delivered = received(&m.internal_date, now);
    Message {
        selected: Selected {
            uid: m.uid,
            state: state(m),
            read: has_flag(m, "\\Seen"),
            flagged,
        },
        sender: sender(m),
        subject: m.headers.subject.clone(),
        delivered,
        read_known: m.flags_observed,
        bulk: !flagged && delivered.is_some(),
    }
}

/// The folder that shows the account's inbox: All Mail for a scanned Gmail
/// account, otherwise INBOX.
fn inbox(census: &Census, provider: Provider) -> Option<(&String, &FolderCensus)> {
    let all_mail = census.folders.iter().find(|(name, _)| {
        provider == Provider::Gmail
            && census
                .folder_roles
                .get(*name)
                .is_some_and(|roles| roles.contains("all"))
    });
    all_mail.or_else(|| {
        census
            .folders
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("INBOX"))
    })
}
fn in_inbox(m: &MessageRecord, provider: Provider) -> bool {
    provider != Provider::Gmail
        || m.gmail_labels
            .iter()
            .any(|l| l.eq_ignore_ascii_case("\\Inbox"))
}

/// Whether the message belongs to the scope: not at all, only possibly or for
/// another reason left out, or certainly.
fn belongs(
    m: &MessageRecord,
    scope: &ListScope,
    senders: &BTreeSet<String>,
    invoices: &BTreeSet<&str>,
) -> Option<Result<(), Reason>> {
    let h = &m.headers;
    let address = delivered_address(h);
    if !may_have_reached(h, &scope.recipient) {
        return None;
    }
    let from_list_sender = senders.contains(&sender(m));
    let verdict = match message_list(h) {
        MessageList::Exact(id) if id == scope.list_id => match address {
            Some(_) => Ok(()),
            None => Err(Reason::AmbiguousAddress),
        },
        MessageList::Exact(_) => return None,
        MessageList::Ambiguous(ids)
            if from_list_sender || ids.iter().any(|id| *id == scope.list_id) =>
        {
            Err(Reason::AmbiguousList)
        }
        MessageList::Absent if from_list_sender => Err(Reason::NoListId),
        _ => return None,
    };
    let hash = h.message_id_hash.as_deref();
    if crate::invoice::receipt_subject(&h.subject) || hash.is_some_and(|h| invoices.contains(h)) {
        return Some(Err(Reason::Receipt));
    }
    if verdict.is_ok() {
        if system_placement(&BTreeSet::new(), m) {
            return Some(Err(Reason::SystemMail));
        }
        if has_flag(m, "\\Deleted") {
            return Some(Err(Reason::Deleted));
        }
        if hash.is_none() {
            return Some(Err(Reason::MissingIdentity));
        }
    }
    Some(verdict)
}
/// The addresses that sent this list to this address.
fn senders(folder: &FolderCensus, scope: &ListScope) -> BTreeSet<String> {
    folder
        .messages
        .values()
        .filter(|m| {
            delivered_address(&m.headers) == Some(scope.recipient.as_str())
                && matches!(message_list(&m.headers), MessageList::Exact(id) if id == scope.list_id)
        })
        .map(sender)
        .filter(|s| !s.is_empty())
        .collect()
}

fn with_role<'a>(census: &'a Census, role: &str) -> Option<&'a str> {
    let mut folders = census
        .folder_roles
        .iter()
        .filter(|(_, roles)| roles.contains(role))
        .map(|(name, _)| name.as_str());
    folders.next().filter(|_| folders.next().is_none())
}
/// Folders and labels the user may file into.
fn filing_folders(census: &Census, provider: Provider) -> Vec<String> {
    let system = with_role(census, "all").and_then(|name| name.split_once('/'));
    census
        .folder_roles
        .iter()
        .filter(|(name, roles)| {
            !name.eq_ignore_ascii_case("INBOX")
                && *name != crate::acquisition::takeout::TAKEOUT_FOLDER
                && !roles.iter().any(|r| {
                    [
                        "all", "sent", "drafts", "junk", "spam", "trash", "noselect", "flagged",
                    ]
                    .contains(&r.as_str())
                })
                && (provider != Provider::Gmail
                    || system.is_none_or(|(root, _)| name.split('/').next() != Some(root)))
        })
        .map(|(name, _)| name.clone())
        .collect()
}
/// Whether the last scan read the server's capabilities and found that it
/// cannot move a message and name the one it moved.
fn lacks_move(census: &Census) -> bool {
    let scan = census.acquisition.last_successful.as_ref();
    let known = scan.map(|s| &s.imap_capabilities);
    known.is_some_and(|c| !c.is_empty() && !(c.contains("MOVE") && c.contains("UIDPLUS")))
}
fn actions(census: &Census, provider: Provider) -> Actions {
    let gmail = provider == Provider::Gmail;
    let folders = filing_folders(census, provider);
    let archive = with_role(census, if gmail { "all" } else { "archive" });
    Actions {
        archive: archive.is_none().then_some(Unavailable::NoArchive),
        file: folders.is_empty().then_some(Unavailable::NoFolder),
        mark_read: None,
        trash: if with_role(census, "trash").is_none() {
            Some(Unavailable::NoTrash)
        } else if gmail && lacks_move(census) {
            Some(Unavailable::NoMove)
        } else {
            None
        },
        folders,
    }
}
/// Where `placement` puts the message. The archive's folder for the delivery
/// year is used when the account has one, otherwise the archive itself.
fn destination(
    census: &Census,
    provider: Provider,
    placement: &Placement,
    inbox: &str,
    m: &MessageRecord,
) -> Result<String, String> {
    let actions = actions(census, provider);
    let refused = match placement {
        Placement::Archive => actions.archive,
        Placement::Trash => actions.trash,
        Placement::File { folder } => {
            (!actions.folders.contains(folder)).then_some(Unavailable::NoFolder)
        }
        Placement::Keep => actions.mark_read,
    };
    if refused.is_some() {
        return Err("cleanup_unavailable".into());
    }
    let role = |role| {
        with_role(census, role)
            .map(str::to_owned)
            .ok_or_else(|| "cleanup_unavailable".to_owned())
    };
    match placement {
        Placement::File { folder } => Ok(folder.clone()),
        Placement::Keep => Ok(inbox.to_owned()),
        Placement::Trash => role("trash"),
        Placement::Archive if provider == Provider::Gmail => role("all"),
        Placement::Archive => {
            let root = role("archive")?;
            Ok(delivered(m)
                .map(|at| format!("{root}/{:04}", at.year()))
                .filter(|year| census.folder_roles.contains_key(year))
                .unwrap_or(root))
        }
    }
}

/// The messages of `scope` in the inbox, or in `folder` when it is given, newest
/// first. `census` may be older than the last run of `state`.
pub(crate) fn matches(
    state: &AccountState,
    census: &Census,
    provider: Provider,
    scope: ListScope,
    folder: Option<&str>,
    now: u64,
) -> Result<Matches, String> {
    let list_id = crate::unsubscribe::list_identifier(&scope.list_id).ok_or("list_scope")?;
    let scope = ListScope {
        list_id: list_id.to_ascii_lowercase(),
        recipient: scope.recipient,
    };
    if scope.recipient.is_empty() {
        return Err("list_scope".into());
    }
    // Gmail keeps a label's mail in All Mail, beside the inbox.
    let (name, folder, label) = match folder {
        Some(name) if provider != Provider::Gmail => {
            let found = census.folders.get_key_value(name);
            let (name, folder) = found.ok_or("folder_unscanned")?;
            (name, folder, None)
        }
        label => {
            let (name, folder) = inbox(census, provider).ok_or("scan_incomplete")?;
            (name, folder, label)
        }
    };
    let there = |m: &&MessageRecord| match label {
        Some(label) => m.gmail_labels.contains(label),
        None => in_inbox(m, provider),
    };
    let senders = senders(folder, &scope);
    let invoices = state.invoices.evidenced();
    let (moved, unfinished) = (moved_since(state, census), unfinished(state));
    let (mut messages, mut left_out) = (vec![], vec![]);
    for m in folder.messages.values().filter(there) {
        let id = message_id(name, folder.uidvalidity, m.uid, &m.gmail_message_id);
        let verdict = belongs(m, &scope, &senders, &invoices).map(|verdict| {
            if moved.contains(&id) {
                Err(Reason::MovedSinceScan)
            } else if unfinished.contains(&id) {
                Err(Reason::UnfinishedCleanup)
            } else {
                verdict
            }
        });
        match verdict {
            None => {}
            Some(Ok(())) => messages.push(describe(m, now)),
            Some(Err(reason)) => left_out.push(LeftOut {
                message: describe(m, now),
                reason,
            }),
        }
    }
    messages.sort_by_key(|m| std::cmp::Reverse((m.delivered, m.selected.uid)));
    left_out.sort_by_key(|m| std::cmp::Reverse((m.message.delivered, m.message.selected.uid)));
    Ok(Matches {
        scope,
        uidvalidity: folder.uidvalidity,
        scanned_at: census.last_completed_at,
        limit: LIMIT,
        messages,
        left_out,
        actions: actions(census, provider),
    })
}

/// Names one message in every run and scan. Gmail's own ID is the same in all
/// of its labels.
pub(crate) fn message_id(
    folder: &str,
    uidvalidity: u32,
    uid: u32,
    gmail_id: &Option<String>,
) -> String {
    match gmail_id {
        Some(id) => format!("gmail/{id}"),
        None => format!("{folder}/{uidvalidity}/{uid}"),
    }
}
pub(super) fn key(source: &Identity) -> String {
    message_id(
        &source.folder,
        source.uidvalidity,
        source.uid,
        &source.gmail_id,
    )
}
/// A message that Undo would change, for the user to recognize.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Affected {
    pub sender: String,
    /// None when no scanned folder still lists the message.
    pub subject: Option<String>,
    pub delivered: Option<i64>,
}
/// Finds messages in the saved scan by `Message-ID` and arrival, which stay the
/// same in every folder.
pub(crate) struct Known<'a> {
    messages: BTreeMap<(&'a str, &'a str), &'a MessageRecord>,
    now: u64,
}
impl<'a> Known<'a> {
    pub(crate) fn new(census: &'a Census, now: u64) -> Self {
        let messages = census
            .folders
            .values()
            .flat_map(|f| f.messages.values())
            .filter_map(|m| {
                let id = m.headers.message_id_hash.as_deref()?;
                Some(((id, m.internal_date.as_str()), m))
            })
            .collect();
        Self { messages, now }
    }
    /// `planned` is the sender the run recorded.
    pub(crate) fn describe(&self, id: &str, internal_date: &str, planned: &str) -> Affected {
        let found = self.messages.get(&(id, internal_date));
        Affected {
            sender: found
                .map(|m| sender(m))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| planned.into()),
            subject: found.map(|m| m.headers.subject.clone()),
            delivered: received(internal_date, self.now),
        }
    }
}
/// Messages that a run verifiably took out of the inbox after `census` saw
/// them there.
fn moved_since(state: &AccountState, census: &Census) -> BTreeSet<String> {
    // A MOVE retires the source UID, so only an older scan still lists it.
    let moves = state.protocol_backlog.runs.iter().flat_map(|run| {
        run.batches.iter().flat_map(|batch| {
            let source = batch.command().source();
            batch
                .resolutions()
                .into_iter()
                .filter(|(_, r)| matches!(r, Resolution::Verified { .. }))
                .map(|(uid, _)| {
                    message_id(
                        &source.name.decoded,
                        source.uidvalidity.get(),
                        uid.get(),
                        &None,
                    )
                })
        })
    });
    // Gmail keeps the UID. A scan after the run shows where the message is now,
    // also while an unfinished Undo still claims other messages. Undo gives up
    // what a stopped run had left to do.
    let scanned = census.last_completed_at.and_then(|t| u64::try_from(t).ok());
    let labels = state
        .gmail_backlog
        .runs
        .iter()
        .filter(|run| {
            let closed = run.closed.as_ref().map(|c| c.at);
            let ended = closed.or(run.completed_at).or(run.undo_started_at);
            ended.is_none() || scanned.is_none() || scanned <= ended
        })
        .flat_map(|run| {
            run.held()
                .into_iter()
                .filter(|(_, held)| held.out_of_inbox)
                .map(|(id, _)| format!("gmail/{}", id.as_str()))
        });
    moves.chain(labels).collect()
}
/// Messages of runs that have not ended. Only a second cleanup of the same
/// messages waits for them.
fn unfinished(state: &AccountState) -> BTreeSet<String> {
    unfinished_besides(state, "")
}
/// The messages that a run other than `run` may still change.
pub(crate) fn unfinished_besides(state: &AccountState, run: &str) -> BTreeSet<String> {
    let synthetic = state
        .backlog
        .iter()
        .filter(|r| r.id != run && !super::ended(r))
        .map(|r| &r.plan);
    let moves = state
        .protocol_backlog
        .runs
        .iter()
        .filter(|r| r.id != run)
        .flat_map(|r| r.claims());
    let labels = state
        .gmail_backlog
        .runs
        .iter()
        .filter(|r| r.id != run)
        .flat_map(|r| r.claims())
        .map(|id| format!("gmail/{}", id.as_str()));
    synthetic
        .flat_map(|plan| plan.changes.iter().map(|c| key(&c.source)))
        .chain(moves)
        .chain(labels)
        .collect()
}

/// Why the message no longer is what the user selected.
fn changed(selected: &Selected, m: &MessageRecord) -> Option<Reason> {
    if state(m) == selected.state {
        None
    } else if has_flag(m, "\\Flagged") != selected.flagged {
        Some(Reason::StarChanged)
    } else if has_flag(m, "\\Seen") != selected.read {
        Some(Reason::ReadStateChanged)
    } else {
        Some(Reason::Changed)
    }
}

/// Fills `plan` with the selected messages that are still what the user saw,
/// and sets the others aside with a reason.
pub(super) fn project(
    plan: &mut Plan,
    census: &Census,
    method: MoveMethod,
    state: &AccountState,
) -> Result<(), String> {
    let provider = plan.provider;
    let options = &mut plan.options;
    let Intent::CleanUpList(cleanup) = &mut options.intent else {
        return Err("Not a list cleanup".into());
    };
    let selection = std::mem::take(&mut cleanup.messages);
    let unique: BTreeSet<_> = selection.iter().map(|s| s.uid).collect();
    if options.scope != Scope::Inbox
        || options.protect_flagged
        || options.selected.is_some()
        || selection.is_empty()
        || selection.len() > LIMIT
        || unique.len() != selection.len()
        || !match cleanup.placement {
            Placement::Archive | Placement::File { .. } => true,
            Placement::Trash => !cleanup.mark_read,
            Placement::Keep => cleanup.mark_read,
        }
    {
        return Err("Invalid list cleanup".into());
    }
    let (name, folder) = inbox(census, provider).ok_or("scan_incomplete")?;
    let senders = senders(folder, &cleanup.scope);
    let invoices = state.invoices.evidenced();
    let unfinished = unfinished(state);
    for selected in &selection {
        let current = folder
            .messages
            .get(&selected.uid)
            .filter(|_| folder.uidvalidity == cleanup.uidvalidity);
        let mut set_aside = |reason| {
            plan.set_aside.push(SetAside {
                uid: selected.uid,
                sender: current.map(sender).unwrap_or_default(),
                reason,
            });
        };
        let Some(m) = current.filter(|m| in_inbox(m, provider)) else {
            set_aside(Reason::LeftInbox);
            continue;
        };
        let id = message_id(name, folder.uidvalidity, m.uid, &m.gmail_message_id);
        if unfinished.contains(&id) {
            set_aside(Reason::UnfinishedCleanup);
            continue;
        }
        if let Some(reason) = changed(selected, m) {
            set_aside(reason);
            continue;
        }
        match belongs(m, &cleanup.scope, &senders, &invoices) {
            Some(Ok(())) => {}
            Some(Err(reason)) => {
                set_aside(reason);
                continue;
            }
            None => return Err("Selected message is not on the list".into()),
        }
        let (Some(hash), gmail_id) = (&m.headers.message_id_hash, &m.gmail_message_id) else {
            set_aside(Reason::MissingIdentity);
            continue;
        };
        let destination = destination(census, provider, &cleanup.placement, name, m)?;
        if provider == Provider::Gmail && gmail_id.is_none() {
            set_aside(Reason::MissingIdentity);
            continue;
        }
        let operation = if cleanup.placement == Placement::Keep {
            if has_flag(m, "\\Seen") {
                set_aside(Reason::AlreadyRead);
                continue;
            }
            Operation::Keep
        } else if provider == Provider::Gmail {
            let archive = cleanup.placement == Placement::Archive;
            Operation::Gmail {
                add: (!archive && !m.gmail_labels.contains(&destination))
                    .then(|| destination.clone())
                    .into_iter()
                    .collect(),
                remove: m
                    .gmail_labels
                    .iter()
                    .filter(|l| l.eq_ignore_ascii_case("\\Inbox"))
                    .cloned()
                    .collect(),
            }
        } else if *name == destination {
            set_aside(Reason::AlreadyFiled);
            continue;
        } else {
            Operation::Imap {
                method: method.clone(),
            }
        };
        let group = plan.groups.entry(destination.clone()).or_default();
        group.count += 1;
        group.selected = true;
        plan.changes.push(Change {
            source: Identity {
                folder: name.clone(),
                uidvalidity: folder.uidvalidity,
                uid: m.uid,
                message_id_hash: hash.clone(),
                gmail_id: gmail_id.clone(),
            },
            flags: m.flags.clone(),
            original_labels: m.gmail_labels.clone(),
            destination,
            sender: sender(m),
            operation,
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "list_cleanup_tests.rs"]
mod tests;
