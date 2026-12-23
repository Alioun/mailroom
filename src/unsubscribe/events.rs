//! What Mailroom saves about each subscription action. An action keeps its
//! events in order and never changes one. A record is the state they add up to.
use super::{
    Entry, Method, Status,
    candidates::list_name,
    subscription_rules::{Claim, List},
};
use crate::{census::AccountState, send::smtp};
use serde::{Deserialize, Serialize};

/// Who made the observation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Mailroom,
    Provider,
    ListOperator,
    User,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    /// The user approved the action. `facts` is the digest of what the review showed.
    Approved {
        facts: String,
    },
    /// The list operator's server gave a final HTTP answer.
    Answered {
        code: u16,
    },
    /// How the submission of a request by email ended, reply codes only.
    MailReply {
        outcome: smtp::Outcome,
    },
    /// Nothing went out. From the user, this means that they stopped the batch.
    NotSent,
    /// The request may have gone out, and no final answer arrived.
    NoReply,
    /// The mail app confirmed that it opened the draft.
    DraftOpened,
    MarkedSent,
    MarkedNotSent,
    Kept,
    /// The user cleared **Keep**. `seen` holds the messages of the list that
    /// Mailroom knew by then, so only a later one counts as new.
    KeepCleared {
        seen: Vec<String>,
    },
    /// The user has seen the problem, so it no longer needs attention.
    Dismissed,
    RuleSaved,
    RuleRemoved,
    /// What a change to a filing rule did. The rule itself is in `Aggregate::filings`.
    Filing {
        outcome: super::filing::Outcome,
    },
    /// Messages in the account proved which list an earlier record belongs to.
    ListMatched {
        list_id: String,
        recipient: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub at: i64,
    pub source: Source,
    pub step: Step,
}
impl Event {
    pub(super) fn now(source: Source, step: Step) -> Self {
        Self {
            at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64),
            source,
            step,
        }
    }
}

/// Where a request goes, or what a filing rule should do, exactly as the user approved it. Message bodies are
/// never kept.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Target {
    Link {
        uri: String,
    },
    Mail {
        to: String,
        from: String,
        subject: String,
    },
    Filing {
        rule: String,
        /// `None` stops the filing.
        choice: Option<super::filing::Choice>,
    },
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub id: String,
    pub subscription: String,
    pub sender: String,
    pub recipient: String,
    /// The `List-Id` header, when the messages carry exactly one.
    pub list_id: Option<String>,
    /// Set when a relay delivered the messages to the account's login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relayed: Option<Origin>,
    pub method: Method,
    pub host: Option<String>,
    pub target: Option<Target>,
    pub payload_digest: String,
    /// The messages Mailroom had already seen from this list.
    pub source_ids: Vec<String>,
    pub events: Vec<Event>,
    /// What happened to the folder that a filing rule needed. It can be there although
    /// the rule never ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<super::filing::FolderResult>,
    /// The filing that this one replaced, on the latest action for its rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earlier: Option<super::filing::Earlier>,
    /// Set when this is one account's copy of a request for several accounts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<Shared>,
    /// The accounts whose **Keep** the review named as no longer in the way.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lifted_keeps: Vec<AccountName>,
    /// Everyone behind the address at the approval, when a check proved it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reaches: Option<Reach>,
}
/// Where relayed mail came from, by the sender's own headers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub alias: String,
    /// The sender's `List-Id` header, when the messages carry exactly one.
    pub list_id: Option<String>,
}
/// The one request that several accounts share, because `alias` forwards the
/// list to all of them. Each account holds a copy with the same ID and events.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shared {
    pub alias: String,
    /// The list's identifier, without the name shown before it.
    pub list_id: String,
    /// The accounts as the user approved them. Later changes leave them alone.
    pub accounts: Vec<AccountName>,
    /// The account whose mail or mail server makes the request.
    pub sent_by: AccountName,
}
/// Everyone that gets the mail of an alias, by a check that proves it. Unsubscribing
/// ends the list for all of them, whichever account does it. Both lists are empty
/// when the alias forwards to nobody.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reach {
    pub accounts: Vec<AccountName>,
    /// Mailboxes that belong to no connected account.
    pub other_mailboxes: Vec<String>,
}
impl Reach {
    pub(crate) fn includes(&self, account: &str) -> bool {
        self.accounts.iter().any(|a| a.account == account)
    }
    pub(crate) fn nobody(&self) -> bool {
        self.accounts.is_empty() && self.other_mailboxes.is_empty()
    }
    /// Whether it names more than `account` itself, so the user has to know.
    pub(crate) fn beyond(&self, account: &str) -> bool {
        !self.other_mailboxes.is_empty() || self.accounts.iter().any(|a| a.account != account)
    }
}
/// An account with its login, which still names it once it is removed.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountName {
    pub account: String,
    pub login: String,
}
impl Action {
    /// Whether nothing has happened since the user approved it.
    pub(super) fn untouched(&self) -> bool {
        self.events
            .iter()
            .all(|e| matches!(e.step, Step::Approved { .. }))
    }
    /// The filing rule that it is about, and the choice for it.
    pub(crate) fn filing(&self) -> Option<(&str, Option<&super::filing::Choice>)> {
        match &self.target {
            Some(Target::Filing { rule, choice }) => Some((rule, choice.as_ref())),
            _ => None,
        }
    }
}

/// An action as the rules and the screens see it. It leaves out the target,
/// whose link can carry a private token.
#[derive(Clone, Serialize)]
pub struct Record {
    #[serde(flatten)]
    pub entry: Entry,
    /// The list the record itself names. `None` means only messages can tell.
    pub list: Option<SavedList>,
    /// Saved before Mailroom kept events, so its first status has no source.
    pub earlier: bool,
    pub events: Vec<Event>,
    pub claim: Claim,
    pub needs_attention: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared: Option<Shared>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reaches: Option<Reach>,
    /// What each account's copy says, while the copies disagree.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<Version>,
}
/// What one account's copy of a shared request says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Version {
    #[serde(flatten)]
    pub name: AccountName,
    pub claim: Claim,
    /// The last thing the copy recorded.
    pub event: Option<Event>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SavedList {
    pub recipient: String,
    pub list_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relayed: Option<Origin>,
}
impl SavedList {
    pub(super) fn list<'a>(&'a self, subscription: &'a str, sender: &'a str) -> List<'a> {
        List {
            subscription,
            sender,
            recipient: &self.recipient,
            list_id: self.list_id.as_deref(),
            relayed: self.relayed.as_ref(),
            former: None,
        }
    }
}
impl Record {
    /// Whether the user stopped the request before it went out, and did nothing
    /// about it since.
    pub(crate) fn stopped(&self) -> bool {
        matches!(
            self.events.last(),
            Some(Event {
                source: Source::User,
                step: Step::NotSent,
                ..
            })
        )
    }
    /// The address that the sender uses for the list, when the record names it.
    pub(crate) fn address(&self) -> Option<&str> {
        let list = self.list.as_ref()?;
        Some(list.list("", "").sent_to().0)
    }
    /// Names the list the way `Candidate::list_key` does.
    pub(crate) fn list_key(&self) -> String {
        match &self.list {
            Some(list) => list
                .list(&self.entry.subscription, &self.entry.sender_key)
                .key(),
            None => self.entry.subscription.clone(),
        }
    }
    /// The name in the saved `List-Id` header, which is in lowercase. That
    /// breaks an encoded name, so such a name stays out.
    pub(crate) fn list_name(&self) -> Option<String> {
        let list = self.list.as_ref()?;
        let header = list.list("", "").sent_to().1?;
        list_name(header).filter(|_| !header.contains("=?"))
    }
}

impl super::Aggregate {
    /// Every action, earlier records first. Changes to filing rules are not among
    /// them, because `filings` holds how each rule stands.
    pub(crate) fn records(&self) -> Vec<Record> {
        let earlier = self.history.iter().map(|entry| {
            let events = self.later.get(&entry.id).cloned().unwrap_or_default();
            let mut entry = entry.clone();
            // An interim reply (1xx) is no answer, unless the user settled the request.
            let interim = entry.status == Status::HttpObserved
                && entry.http_status.is_some_and(|code| code < 200)
                && entry.resolved.is_none();
            if entry.status == Status::Intent || interim {
                entry.status = Status::Uncertain;
            }
            record(entry, None, true, events)
        });
        let actions = self.actions.iter().filter(|a| a.filing().is_none());
        let actions = actions.map(|a| {
            let not_started = self.not_started.contains(&a.id) && a.untouched();
            let mut record = action_record(a, not_started);
            if not_started {
                record.claim = Claim::NotStarted;
                record.needs_attention = false;
            }
            if let Some(versions) = self.disputed.get(&a.id) {
                // No copy is right until a check or the user settles it.
                record.entry.status = Status::Uncertain;
                record.entry.resolved = None;
                record.claim = Claim::OutcomeUnknown;
                record.needs_attention = true;
                record.versions.clone_from(versions);
            }
            record
        });
        earlier.chain(actions).collect()
    }
    pub(crate) fn record(&self, id: &str) -> Option<Record> {
        self.records().into_iter().find(|r| r.entry.id == id)
    }
    /// When the user approved the action `id`.
    pub(crate) fn approved_at(&self, id: &str) -> Option<i64> {
        let action = self.actions.iter().find(|a| a.id == id)?;
        Some(action.events.first()?.at)
    }
    /// Adds an event after the earlier ones, which stay as they are.
    pub(super) fn append(&mut self, id: &str, event: Event) -> Result<(), String> {
        if let Some(action) = self.actions.iter_mut().find(|a| a.id == id) {
            action.events.push(event);
        } else if self.history.iter().any(|e| e.id == id) {
            self.later.entry(id.into()).or_default().push(event);
        } else {
            return Err("Unknown subscription action".into());
        }
        Ok(())
    }
    /// The approved action, if nothing has happened to it yet.
    pub(super) fn untouched(&self, id: &str, method: Method) -> Option<&Action> {
        self.actions
            .iter()
            .find(|a| a.id == id && a.method == method && a.untouched())
    }
}

/// What an action's own events add up to.
fn action_record(a: &Action, not_started: bool) -> Record {
    let entry = Entry {
        id: a.id.clone(),
        subscription: a.subscription.clone(),
        sender_key: a.sender.clone(),
        method: a.method.clone(),
        time: a.events.first().map_or(0, |e| e.at),
        // An approved request without a result may have gone out.
        status: match a.method {
            _ if not_started => Status::Prepared,
            Method::OneClick | Method::LocalMail => Status::Uncertain,
            _ => Status::Prepared,
        },
        host: a.host.clone(),
        payload_digest: a.payload_digest.clone(),
        source_ids: a.source_ids.clone(),
        http_status: None,
        success: "unknown".into(),
        smtp: None,
        resolved: None,
    };
    let list = SavedList {
        recipient: a.recipient.clone(),
        list_id: a.list_id.clone(),
        relayed: a.relayed.clone(),
    };
    let mut record = record(entry, Some(list), false, a.events.clone());
    record.shared.clone_from(&a.shared);
    record.reaches.clone_from(&a.reaches);
    record
}
/// What one copy of a shared request says by itself.
pub(super) fn claim(action: &Action) -> Claim {
    action_record(action, false).claim
}
fn record(
    mut entry: Entry,
    mut list: Option<SavedList>,
    earlier: bool,
    events: Vec<Event>,
) -> Record {
    let mut dismissed = false;
    for event in &events {
        entry.status = match &event.step {
            Step::Approved { .. } | Step::Filing { .. } => continue,
            // An observed answer replaces what the user recorded before it.
            Step::Answered { code } => {
                entry.resolved = None;
                entry.http_status = Some(*code);
                Status::HttpObserved
            }
            Step::MailReply { outcome } => {
                entry.resolved = None;
                entry.smtp = Some(outcome.clone());
                match outcome {
                    smtp::Outcome::Accepted { .. } => Status::Submitted,
                    smtp::Outcome::NotSent { .. } | smtp::Outcome::Rejected { .. } => {
                        Status::NotSent
                    }
                    smtp::Outcome::Uncertain { .. } => Status::Uncertain,
                }
            }
            Step::NotSent => {
                entry.resolved = None;
                Status::NotSent
            }
            Step::NoReply => Status::Uncertain,
            Step::DraftOpened => Status::HandedOff,
            Step::MarkedSent => {
                entry.resolved = Some(crate::send::Resolution::Sent);
                match entry.method {
                    Method::OneClick => Status::HttpObserved,
                    _ => Status::Submitted,
                }
            }
            Step::MarkedNotSent => {
                entry.resolved = Some(crate::send::Resolution::NotSent);
                Status::NotSent
            }
            Step::Kept => Status::Kept,
            Step::KeepCleared { .. } => Status::KeepCleared,
            Step::Dismissed => {
                dismissed = true;
                continue;
            }
            Step::RuleSaved => Status::Muted,
            Step::RuleRemoved => Status::MuteRemoved,
            Step::ListMatched { list_id, recipient } => {
                list = Some(SavedList {
                    recipient: recipient.clone(),
                    list_id: Some(list_id.clone()),
                    relayed: None,
                });
                continue;
            }
        };
        // A dismissal covers only the status the user saw.
        dismissed = false;
    }
    let claim = Claim::of(&entry);
    let mut record = Record {
        entry,
        list,
        earlier,
        events,
        claim,
        needs_attention: claim.needs_attention() && !dismissed,
        shared: None,
        reaches: None,
        versions: Vec::new(),
    };
    // The user who stopped a request knows that it was not sent.
    record.needs_attention &= !record.stopped();
    record
}

/// Saves which list each earlier record belongs to while messages still prove
/// it, so deleting them later leaves the match in place.
pub(crate) fn match_earlier_records(
    state: &mut AccountState,
    rows: &[super::candidates::Candidate],
) -> bool {
    let matches: Vec<_> = state
        .unsubscribe
        .records()
        .into_iter()
        .filter(|r| r.list.is_none())
        .filter_map(|r| {
            let row = rows.iter().find(|row| row.id == r.entry.subscription)?;
            let step = Step::ListMatched {
                list_id: row.list_id.clone()?,
                recipient: row.recipient.clone(),
            };
            Some((r.entry.id, Event::now(Source::Mailroom, step)))
        })
        .collect();
    let changed = !matches.is_empty();
    for (id, event) in matches {
        state.unsubscribe.later.entry(id).or_default().push(event);
    }
    changed
}
