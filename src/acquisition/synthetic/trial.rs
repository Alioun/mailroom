//! Made-up mailing lists for trying out the subscription screens, and how their
//! made-up senders answer. Only the synthetic mailbox and the synthetic delivery
//! use them, and nothing here contacts anyone. Every address ends in the reserved
//! domain `.example`.
use super::{AUTHSERV, Metadata};
use crate::{acquisition::Provider, send::smtp, unsubscribe::one_click};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

const TEAM: &str = "team@home.example.test";
/// An alias that forwards to every made-up account.
const ALIAS: &str = "alias@home.example.test";
/// Trial messages have UIDs from here on. Sending tests start at 1001.
const FIRST_UID: u32 = 701;
/// How long a trial sender takes to answer, so that a batch can be watched and
/// stopped.
const PAUSE: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 1200 });

struct List {
    /// The messages take turns with these senders and the list name each one uses.
    senders: &'static [(&'static str, &'static str)],
    domain: &'static str,
    /// Whether the list takes one-click requests, or only email.
    one_click: bool,
    /// The address that the sender knows. Both accounts get the mail to the alias.
    recipient: &'static str,
    /// When its messages arrived, in days before the scan.
    days_ago: &'static [i64],
}
static LISTS: [List; 5] = [
    List {
        // Most of its unread mail still carries the old name.
        senders: &[
            ("news", "Garden news"),
            ("hello", "Garden letters"),
            ("hello", "Garden letters"),
        ],
        domain: "garden.example",
        one_click: true,
        recipient: ALIAS,
        days_ago: &[2, 9, 16, 30, 44, 58],
    },
    List {
        senders: &[("news", "Book corner")],
        domain: "books.example",
        one_click: true,
        recipient: TEAM,
        days_ago: &[5, 12, 25, 40, 61],
    },
    List {
        senders: &[("deals", "Travel deals")],
        domain: "travel.example",
        one_click: true,
        recipient: ALIAS,
        days_ago: &[1, 8, 22, 37, 50, 70, 80],
    },
    List {
        senders: &[("weekly", "Music weekly")],
        domain: "music.example",
        one_click: true,
        recipient: ALIAS,
        days_ago: &[3, 10, 20, 34, 48],
    },
    List {
        senders: &[("club", "Kitchen club")],
        domain: "kitchen.example",
        one_click: false,
        recipient: TEAM,
        days_ago: &[6, 20, 45],
    },
];

/// The trial list at `host`, once its server has had a moment to answer.
fn trial(host: &str) -> Option<&'static str> {
    let list = LISTS.iter().find(|l| l.domain == host)?;
    std::thread::sleep(PAUSE);
    Some(list.domain)
}
/// How the made-up server at `uri` answers a one-click request.
pub(crate) fn answer(uri: &str) -> one_click::Outcome {
    let host = uri
        .strip_prefix("https://")
        .and_then(|u| u.split('/').next());
    match host.and_then(trial) {
        Some("books.example") => one_click::Outcome::Status { code: 410 },
        Some("travel.example") => one_click::Outcome::Uncertain {
            stage: one_click::Stage::Response,
        },
        _ => one_click::Outcome::Status { code: 202 },
    }
}
/// How the made-up mail provider answers a message to `recipient`.
pub(crate) fn mail_answer(recipient: &str) -> smtp::Outcome {
    recipient.split_once('@').and_then(|(_, host)| trial(host));
    smtp::Outcome::Accepted {
        code: 250,
        enhanced: None,
    }
}
/// Whether a batch that reaches this sender breaks off once, as if Mailroom had
/// closed.
pub(crate) fn interrupts(sender: &str) -> bool {
    sender.ends_with("@music.example")
}

pub(super) struct Message {
    uid: u32,
    at: chrono::DateTime<chrono::Utc>,
    list: &'static List,
    sender: &'static str,
    name: &'static str,
}
/// The trial messages of an account, as a scan at `now` finds them. They count from
/// the start of the day, so a forwarded message has the same time in every account.
pub(super) fn mail(provider: Provider, now: i64) -> BTreeMap<u32, Message> {
    let today = now - now.rem_euclid(86400);
    LISTS
        .iter()
        .filter(|list| list.recipient == ALIAS || provider != Provider::Gmail)
        .flat_map(|list| list.days_ago.iter().enumerate().map(move |m| (list, m)))
        .zip(FIRST_UID..)
        .map(|((list, (i, days)), uid)| {
            let (sender, name) = list.senders[i % list.senders.len()];
            let message = Message {
                uid,
                at: chrono::DateTime::from_timestamp(today - days * 86400, 0).unwrap_or_default(),
                list,
                sender,
                name,
            };
            (uid, message)
        })
        .collect()
}
impl Message {
    pub fn metadata(&self) -> Metadata {
        Metadata {
            uid: self.uid,
            size: 1024,
            date: self.at.format("%d-%b-%Y %H:%M:%S +0000").to_string(),
            flags: BTreeSet::new(),
            gmail_id: Some(self.uid.to_string()),
            thread_id: None,
            labels: BTreeSet::from(["\\Inbox".into()]),
        }
    }
    pub fn headers(&self) -> Vec<u8> {
        let Self {
            uid, list, name, ..
        } = self;
        let (domain, recipient) = (list.domain, list.recipient);
        let (sender, date) = (self.sender, self.at.to_rfc2822());
        let mailto = format!("<mailto:leave@{domain}?subject=unsubscribe>");
        let unsubscribe = if list.one_click {
            format!(
                "List-Unsubscribe: <https://{domain}/leave?list=trial>, {mailto}\r\nList-Unsubscribe-Post: List-Unsubscribe=One-Click\r\n"
            )
        } else {
            format!("List-Unsubscribe: {mailto}\r\n")
        };
        format!("From: {name} <{sender}@{domain}>\r\nTo: {recipient}\r\nDelivered-To: {recipient}\r\nDate: {date}\r\nSubject: {name} {uid}\r\nMessage-ID: <trial-{uid}@{domain}>\r\nAuthentication-Results: {AUTHSERV}; dkim=pass header.d={domain} header.s=trial header.b=synthetic-signature\r\nList-Id: {name} <news.{domain}>\r\n{unsubscribe}DKIM-Signature: v=1; d={domain}; s=trial; h=list-unsubscribe:list-unsubscribe-post; b=synthetic-signature\r\n\r\n").into_bytes()
    }
}
