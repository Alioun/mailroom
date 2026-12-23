pub(crate) mod trial;
use super::{
    AccountPaths, Accounts, AcquisitionError, CredentialBackend, Provider, SecretValue,
    imap::{Folder, Listing, MailRead, Metadata},
    scan::{self, Cancellation, ScanProgress},
};
use crate::census::{AccountId, Census};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};
use zeroize::Zeroizing;

/// Names the made-up provider in the `Authentication-Results` of its messages.
pub(crate) const AUTHSERV: &str = "mx.fake.test";

#[derive(Default)]
struct MemoryCredentials(Mutex<BTreeMap<String, Zeroizing<Vec<u8>>>>);
impl CredentialBackend for MemoryCredentials {
    fn delete(&self, reference: &str) -> Result<(), AcquisitionError> {
        self.0
            .lock()
            .expect("synthetic credentials")
            .remove(reference);
        Ok(())
    }
    fn get(&self, reference: &str) -> Result<SecretValue, AcquisitionError> {
        self.0
            .lock()
            .expect("synthetic credentials")
            .get(reference)
            .map(|v| SecretValue::new(v.to_vec()))
            .ok_or(AcquisitionError::CredentialMissing)
    }
    fn put(&self, reference: &str, value: &SecretValue) -> Result<(), AcquisitionError> {
        self.0
            .lock()
            .expect("synthetic credentials")
            .insert(reference.to_owned(), Zeroizing::new(value.bytes().to_vec()));
        Ok(())
    }
    fn delete_owned(
        &self,
        reference: &str,
        owned: &dyn Fn(&[u8]) -> bool,
    ) -> Result<bool, AcquisitionError> {
        let mut values = self.0.lock().expect("synthetic credentials");
        let checked = values.get(reference).is_some_and(|v| owned(v));
        Ok(checked && values.remove(reference).is_some())
    }
}

pub(crate) fn accounts(root: &std::path::Path) -> Accounts {
    Accounts::new(
        AccountPaths {
            config: root.join("config"),
            data: root.join("data"),
        },
        Arc::new(MemoryCredentials::default()),
    )
}
/// The made-up mailbox. `tests` holds the headers of the sending tests it received,
/// and `trial` the messages of the trial lists.
struct SyntheticMail {
    tests: BTreeMap<u32, String>,
    trial: BTreeMap<u32, trial::Message>,
    /// The folders beside the inbox.
    folders: BTreeSet<String>,
}
impl SyntheticMail {
    /// Delivers every sending test the account waits for, each under its own UID.
    fn new(state: &crate::census::AccountState, trial: Option<Provider>) -> Self {
        let to = state.census.account_login.as_deref().unwrap_or_default();
        let sent = state
            .setup
            .sending
            .iter()
            .filter_map(|(alias, s)| Some((alias, s.waiting.as_ref()?)));
        let now = crate::census::acquisition::now();
        Self {
            trial: trial.map_or_else(BTreeMap::new, |p| trial::mail(p, state, now)),
            folders: trial.map_or_else(BTreeSet::new, |p| trial::folders(p, state)),
            tests: sent
                .map(|(alias, sent)| {
                    let digest = crate::unsubscribe::digest(sent.message_id.as_bytes());
                    let uid = u32::from_str_radix(&digest[..6], 16).expect("hex digest");
                    (1001 + uid, format!("From: <{alias}>\r\nTo: <{to}>\r\nDelivered-To: {to}\r\nDate: 24 Oct 2026 10:00:00 +0000\r\nSubject: Sending test\r\nMessage-ID: {}\r\n\r\n", sent.message_id))
                })
                .collect(),
        }
    }
}
impl MailRead for SyntheticMail {
    fn adapter(&self) -> &'static str {
        "mailroom/synthetic/v1"
    }
    fn capabilities(&self) -> BTreeSet<String> {
        BTreeSet::new()
    }
    fn count(&mut self, _: &Folder) -> crate::census::acquisition::CountObservation {
        crate::census::acquisition::CountObservation::unknown(
            crate::census::acquisition::UnknownCount::NotRequested,
        )
    }
    fn folders(&mut self) -> Result<Vec<Folder>, AcquisitionError> {
        let folder = |name: &str| Folder {
            roles: BTreeSet::new(),
            attributes: BTreeSet::new(),
            delimiter: Some("/".into()),
            selectable: true,
            wire: name.into(),
            name: name.into(),
            sent: false,
            all: false,
            excluded: false,
        };
        let others = self.folders.iter().map(|name| folder(name));
        Ok([folder("INBOX")].into_iter().chain(others).collect())
    }
    fn inventory(
        &mut self,
        folder: &Folder,
        _: Option<u64>,
    ) -> Result<(Listing, Option<BTreeMap<u32, Metadata>>), AcquisitionError> {
        let trial = (self.trial.iter())
            .filter(|(_, m)| m.folder == folder.name)
            .map(|(uid, _)| *uid);
        if folder.name != "INBOX" {
            let listing = Listing {
                validity: 7,
                uids: trial.collect(),
                modseq: None,
            };
            return Ok((listing, None));
        }
        let count = 100;
        #[cfg(test)]
        let count = if cancel_fixture() { 601 } else { count };
        Ok((
            Listing {
                validity: 7,
                uids: (1..=count)
                    .chain(trial)
                    .chain(self.tests.keys().copied())
                    .collect(),
                modseq: None,
            },
            None,
        ))
    }
    fn header_batch(&self) -> usize {
        25
    }
    fn metadata(&mut self, uids: &[u32]) -> Result<BTreeMap<u32, Metadata>, AcquisitionError> {
        Ok(uids
            .iter()
            .map(|uid| {
                if let Some(message) = self.trial.get(uid) {
                    return (*uid, message.metadata());
                }
                (
                    *uid,
                    Metadata {
                        uid: *uid,
                        size: 1024,
                        date: "24-Oct-2026 10:00:00 +0000".into(),
                        flags: if uid % 3 == 0 {
                            BTreeSet::from(["\\Seen".into(), "\\Flagged".into()])
                        } else {
                            BTreeSet::new()
                        },
                        gmail_id: Some(uid.to_string()),
                        thread_id: None,
                        labels: if *uid == 99 {
                            BTreeSet::from(["\\Sent".into()])
                        } else {
                            BTreeSet::from(["Synthetic label".into(), "\\Inbox".into()])
                        },
                    },
                )
            })
            .collect())
    }
    fn headers(&mut self, uids: &[u32]) -> Result<BTreeMap<u32, Vec<u8>>, AcquisitionError> {
        Ok(uids.iter().map(|uid| {
            if let Some(message) = self.trial.get(uid) {
                return (*uid, message.headers());
            }
            if let Some(test) = self.tests.get(uid) {
                return (*uid, test.clone().into_bytes());
            }
            let category = *uid;
            #[cfg(test)]
            let category = if cancel_fixture() && *uid > 100 { 1 } else { category };
            let (sender, markers) = match category {
                1..=40 => ("Synthetic shop <news@shop.example>", "Authentication-Results: mx.fake.test; dkim=pass header.d=shop.example header.s=fixture header.b=synthetic-signature\r\nList-Id: <offers.shop.example>\r\nList-Unsubscribe: <https://shop.example/remove?token=synthetic-private-token>, <mailto:leave@shop.example?subject=unsubscribe&body=synthetic-mail-token>\r\nList-Unsubscribe-Post: List-Unsubscribe=One-Click\r\nDKIM-Signature: v=1; d=shop.example; s=fixture; h=list-unsubscribe:list-unsubscribe-post; b=synthetic-signature\r\nFeedback-ID: fixture:AmazonSES\r\n"),
                41..=60 => ("=?UTF-8?Q?Alex_M=C3=BCster?= <alex@people.example>", "In-Reply-To: <synthetic@example.test>\r\n"),
                61..=70 => ("Receipts <receipts@platform.example>", "Auto-Submitted: auto-generated\r\nReturn-Path: <bounce@amazonses.com>\r\n"),
                71..=80 => ("Discussion <team@community.example>", "List-Id: <team.community.example>\r\nList-Post: <mailto:team@community.example>\r\n"),
                81..=90 => ("Relay <rewritten@relay.example>", "X-SimpleLogin-Original-From: Claimed shop <news@claimed.example>\r\nX-SimpleLogin-Envelope-To: shop@alias.example.test\r\nList-Unsubscribe: <https://claimed.example/remove?token=synthetic-relay-token>\r\nList-Unsubscribe-Post: List-Unsubscribe=One-Click\r\n"),
                91..=92 => ("Small <small@tail.example>", ""),
                93..=94 => ("Other <other@tail.example>", ""),
                99 => ("owner@example.test", "Cc: alex@people.example\r\n"),
                _ => ("sender@example.test", ""),
            };
            let date = if *uid == 98 { "invalid date".into() } else { format!("{} Oct 2026 10:00:00 +0000", 1 + uid % 23) };
            let recipient = if (21..=30).contains(uid) { "alias@home.example.test" } else { "team@home.example.test" };
            let markers = if (31..=40).contains(uid) { markers.replace("<offers.shop.example>", "<updates.shop.example>") } else { markers.into() };
            (*uid, format!("From: {sender}\r\nTo: owner@example.test\r\nDelivered-To: {recipient}\r\nDate: {date}\r\nSubject: Synthetic account header {uid}\r\nMessage-ID: <synthetic-account-{uid}@example.test>\r\n{markers}\r\n").into_bytes())
        }).collect())
    }
}
/// Scans the made-up mailbox of a demo session, with the trial lists in it.
pub(crate) fn scan_with_trial(
    accounts: &Accounts,
    id: &AccountId,
    cancel: Cancellation,
    progress: impl FnMut(ScanProgress),
) -> Result<Census, AcquisitionError> {
    scan_mail(accounts, id, true, cancel, progress)
}
#[cfg(test)]
pub(crate) fn scan(
    accounts: &Accounts,
    id: &AccountId,
    cancel: Cancellation,
    progress: impl FnMut(ScanProgress),
) -> Result<Census, AcquisitionError> {
    scan_mail(accounts, id, false, cancel, progress)
}
fn scan_mail(
    accounts: &Accounts,
    id: &AccountId,
    trial: bool,
    cancel: Cancellation,
    progress: impl FnMut(ScanProgress),
) -> Result<Census, AcquisitionError> {
    let account = accounts.load(id)?;
    let store = accounts.store(&account)?;
    let mut mail = SyntheticMail::new(&store.load_state()?, trial.then_some(account.provider));
    let mut census = store.load()?;
    super::lifecycle::boundary("acquisition_running")?;
    scan::run(
        &mut mail,
        account.provider,
        &mut census,
        &store,
        &cancel,
        progress,
    )?;
    #[cfg(test)]
    if std::env::var("MAILROOM_WINDDOWN_FIXTURE").ok().as_deref() == Some("1")
        && std::env::var_os("MAILROOM_DURABLE_BROWSER_FIXTURE").is_some()
    {
        crate::winddown::synthetic::install(&mut census, account.provider);
        store.save(&census)?;
    }
    Ok(census)
}

#[cfg(test)]
fn cancel_fixture() -> bool {
    std::env::var("MAILROOM_BACKLOG_CANCEL_FIXTURE").is_ok_and(|v| v == "1")
        && std::env::var_os("MAILROOM_DURABLE_BROWSER_FIXTURE").is_some()
}
