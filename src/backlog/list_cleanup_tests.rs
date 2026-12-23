use super::super::{
    CHANGED, Options, Outcome, Preview, Status, SyntheticMailbox, Undo, advance, preview,
    read_state::{Approval, Skipped},
    retention, start,
    synthetic::read_state,
    tests::installed,
    undo, undo_preview,
};
use super::*;
use crate::{
    census::{EncryptedStore, parse_headers},
    engine::{Fixture, PreviewInput},
};

const ALIAS: &str = "alias@home.example.test";
const OFFERS: &str = "List-Id: Daily offers <offers.shop.example>\r\n";
const NOW: u64 = 1_793_000_000;

struct Account {
    _root: tempfile::TempDir,
    store: EncryptedStore,
    state: AccountState,
    mailbox: SyntheticMailbox,
    provider: Provider,
}
fn message(uid: usize, from: &str, to: &str, subject: &str, extra: &str) -> Fixture {
    Fixture {
        delivery: Default::default(),
        observed_flags: Some(Default::default()),
        id: format!("cleanup-{uid}"),
        current_folder: "INBOX".into(),
        headers: format!(
            "From: {from}\r\nTo: {to}\r\nDelivered-To: {to}\r\nSubject: {subject}\r\n{extra}Message-ID: <cleanup-{uid}@example.test>\r\n\r\n"
        ),
    }
}
/// Messages 1 to 4 are certain matches, 5 to 8 are left out, and 9 to 12 have
/// nothing to do with the list at this address.
fn account(provider: Provider) -> Account {
    let mut input: PreviewInput =
        serde_json::from_str(include_str!("../../examples/sample.json")).unwrap();
    input.context.account = "synthetic-list-cleanup".into();
    let shop = "news@shop.example";
    input.messages = vec![
        message(1, shop, ALIAS, "Monday offers", OFFERS),
        message(2, shop, ALIAS, "Tuesday offers", OFFERS),
        message(
            3,
            "hello@shop.example",
            ALIAS,
            "New sender",
            "List-Id: <OFFERS.shop.example>\r\n",
        ),
        message(4, shop, ALIAS, "Undated offers", OFFERS),
        message(5, shop, ALIAS, "Your receipt", OFFERS),
        message(6, shop, ALIAS, "About your account", ""),
        message(
            7,
            shop,
            ALIAS,
            "Two lists",
            &format!("{OFFERS}List-Id: <digest.shop.example>\r\n"),
        ),
        message(
            8,
            shop,
            ALIAS,
            "Two addresses",
            &format!("{OFFERS}Delivered-To: other@home.example.test\r\n"),
        ),
        message(9, shop, "other@home.example.test", "Other address", OFFERS),
        message(
            10,
            shop,
            ALIAS,
            "Digest",
            "List-Id: <digest.shop.example>\r\n",
        ),
        message(11, "alex@people.example", ALIAS, "Lunch", ""),
        message(12, shop, ALIAS, "Filed offers", OFFERS),
    ];
    if provider != Provider::Gmail {
        input.messages[11].current_folder = "Shopping".into();
    }
    let mut census = crate::engine::synthetic_census(&input).unwrap();
    for folder in census.folders.values_mut() {
        for m in folder.messages.values_mut() {
            m.internal_date = format!("{:02}-Oct-2026 10:00:00 +0000", m.uid);
            m.flags.clear();
            m.flags_observed = true;
            m.gmail_labels = if provider == Provider::Gmail {
                BTreeSet::from(["\\Inbox".into(), "Kept".into()])
            } else {
                BTreeSet::new()
            };
        }
    }
    let inbox = census.folders.get_mut("INBOX").unwrap();
    inbox.messages.get_mut(&2).unwrap().flags = ["\\Flagged".into(), "\\Seen".into()].into();
    inbox.messages.get_mut(&4).unwrap().internal_date = "unknown".into();
    if provider == Provider::Gmail {
        let filed = inbox.messages.get_mut(&12).unwrap();
        filed.gmail_labels.remove("\\Inbox");
    }
    census.folder_roles.entry("INBOX".into()).or_default();
    let (root, store, state, mailbox) = installed(input, census);
    Account {
        _root: root,
        store,
        state,
        mailbox: mailbox.with_system_folders(provider),
        provider,
    }
}
impl Account {
    fn matches(&self) -> Matches {
        self.matches_in(None).unwrap()
    }
    fn matches_in(&self, folder: Option<&str>) -> Result<Matches, String> {
        let scope = ListScope {
            list_id: "Daily offers <Offers.shop.example>".into(),
            recipient: ALIAS.into(),
        };
        let census = &self.mailbox.snapshot().census;
        matches(&self.state, census, self.provider, scope, folder, NOW)
    }
    fn options(&self, uids: &[u32], placement: Placement) -> Options {
        let listed = self.matches();
        let all = listed
            .messages
            .iter()
            .chain(listed.left_out.iter().map(|l| &l.message));
        Options {
            scope: Scope::Inbox,
            protect_flagged: false,
            selected: None,
            intent: Intent::CleanUpList(ListCleanup {
                messages: all
                    .filter(|m| uids.contains(&m.selected.uid))
                    .map(|m| m.selected.clone())
                    .collect(),
                scope: listed.scope,
                mark_read: placement == Placement::Keep,
                placement,
                uidvalidity: listed.uidvalidity,
            }),
        }
    }
    fn preview(&self, options: Options) -> Result<Preview, String> {
        preview(
            &self.state,
            self.provider,
            self.store.keys(),
            options,
            Some(&self.mailbox),
        )
    }
    fn start(&mut self, uids: &[u32], placement: Placement) -> String {
        self.run(self.options(uids, placement))
    }
    /// Marks the messages as read too.
    fn start_read(&mut self, uids: &[u32], placement: Placement) -> String {
        self.run(self.reading(uids, placement))
    }
    fn reading(&self, uids: &[u32], placement: Placement) -> Options {
        let mut options = self.options(uids, placement);
        if let Intent::CleanUpList(cleanup) = &mut options.intent {
            cleanup.mark_read = true;
        }
        options
    }
    fn run(&mut self, options: Options) -> String {
        let preview = self.preview(options).unwrap();
        let receipt = preview.receipt.clone();
        let approval = Approval {
            receipt: &receipt,
            without_undo: preview.read_undo == Some(false),
        };
        start(&mut self.state, preview, approval).unwrap();
        self.store.save_state(&mut self.state).unwrap();
        receipt
    }
    fn advance(&mut self, run: &str) {
        advance(&self.store, &mut self.state, &mut self.mailbox, run).unwrap();
    }
    fn undo(&mut self, run: &str) {
        let p = undo_preview(&self.state, &self.mailbox, self.store.keys(), run).unwrap();
        undo(
            &self.store,
            &mut self.state,
            &mut self.mailbox,
            run,
            Some(&p.receipt),
        )
        .unwrap();
    }
    fn unread(&mut self, run: &str) {
        let (state, keys) = (&mut self.state, self.store.keys());
        let p = read_state::undo_preview(state, &self.mailbox, keys, run).unwrap();
        let (store, mailbox) = (&self.store, &mut self.mailbox);
        read_state::undo(store, state, mailbox, run, Some(&p.receipt)).unwrap();
    }
    /// The subjects of the messages in `folder` by read state.
    fn subjects(&self, folder: &str, read: bool) -> Vec<&str> {
        let census = &self.mailbox.snapshot().census;
        let messages = census.folders.get(folder).into_iter();
        let mut subjects: Vec<_> = messages
            .flat_map(|f| f.messages.values())
            .filter(|m| m.flags.contains("\\Seen") == read)
            .map(|m| m.headers.subject.as_str())
            .collect();
        subjects.sort();
        subjects
    }
    fn edit<T>(&mut self, uid: u32, edit: impl FnOnce(&mut MessageRecord) -> T) {
        let inbox = self.mailbox.state.census.folders.get_mut("INBOX").unwrap();
        edit(inbox.messages.get_mut(&uid).unwrap());
    }
    fn expunge(&mut self, uid: u32) {
        let inbox = self.mailbox.state.census.folders.get_mut("INBOX").unwrap();
        inbox.messages.remove(&uid);
        inbox.live_uids.remove(&uid);
    }
    fn uids(&self, folder: &str) -> Vec<u32> {
        let census = &self.mailbox.snapshot().census;
        census
            .folders
            .get(folder)
            .map_or(vec![], |f| f.messages.keys().copied().collect())
    }
}
fn reasons(preview: &Preview) -> Vec<(u32, Reason)> {
    let aside = preview.plan.set_aside.iter();
    let mut reasons: Vec<_> = aside.map(|s| (s.uid, s.reason)).collect();
    reasons.sort();
    reasons
}
fn moved(preview: &Preview) -> Vec<(u32, &str)> {
    preview
        .plan
        .changes
        .iter()
        .map(|c| (c.source.uid, c.destination.as_str()))
        .collect()
}

#[test]
fn only_certain_inbox_matches_can_be_selected_and_the_rest_say_why() {
    for provider in [Provider::MailboxOrg, Provider::Gmail] {
        let listed = account(provider).matches();
        assert_eq!(listed.scope.list_id, "offers.shop.example");
        let messages: Vec<_> = listed
            .messages
            .iter()
            .map(|m| (m.selected.uid, m.bulk, m.delivered.is_some()))
            .collect();
        assert_eq!(
            messages,
            [
                (3, true, true),
                (2, false, true),
                (1, true, true),
                (4, false, false)
            ],
            "Starred and undated messages are never part of a bulk selection"
        );
        let left_out: Vec<_> = listed
            .left_out
            .iter()
            .map(|l| (l.message.selected.uid, l.reason))
            .collect();
        assert_eq!(
            left_out,
            [
                (8, Reason::AmbiguousAddress),
                (7, Reason::AmbiguousList),
                (6, Reason::NoListId),
                (5, Reason::Receipt),
            ]
        );
    }
}

#[test]
fn the_mail_of_a_list_is_found_in_the_folder_that_a_rule_files_into() {
    let subjects = |provider, folder| {
        let listed = account(provider).matches_in(Some(folder))?;
        Ok::<_, String>((listed.messages.into_iter().map(|m| m.subject)).collect::<Vec<_>>())
    };
    let filed = subjects(Provider::MailboxOrg, "Shopping").unwrap();
    assert_eq!(filed, ["Filed offers"], "none of the mail in the inbox");
    let unknown = subjects(Provider::MailboxOrg, "New folder").unwrap_err();
    assert_eq!(unknown, "folder_unscanned");
    let labelled = subjects(Provider::Gmail, "Kept").unwrap();
    assert_eq!(labelled[0], "Filed offers", "archived mail counts too");
    assert!(subjects(Provider::Gmail, "Other").unwrap().is_empty());
}

#[test]
fn a_header_that_names_two_lists_matches_neither() {
    let mut a = account(Provider::MailboxOrg);
    let mut named = |uid, header: &str| {
        a.edit(uid, |m| {
            let headers = &mut m.headers.evidence;
            headers.insert("list-id".into(), vec![header.into()]);
        });
    };
    named(1, "<digest.shop.example>, <offers.shop.example>");
    named(3, "\"Offers, <all> news\" <offers.shop.example>");
    let listed = a.matches();
    let uids: Vec<_> = listed.messages.iter().map(|m| m.selected.uid).collect();
    assert_eq!(uids, [3, 2, 4]);
    assert!(
        listed
            .left_out
            .iter()
            .any(|l| l.message.selected.uid == 1 && l.reason == Reason::AmbiguousList)
    );
}

#[test]
fn only_the_provider_proves_the_receiving_address() {
    for provider in [Provider::MailboxOrg, Provider::Gmail] {
        let mut a = account(provider);
        // Blind copies to another alias: the visible headers still name this one.
        let options = a.options(&[1, 2, 3, 4], Placement::Archive);
        a.edit(1, |m| m.headers.delivered_to.clear());
        // The second record names no address, but it is a second record.
        a.edit(4, |m| {
            let raw = format!("Delivered-To: {ALIAS}\r\nDelivered-To: <broken\r\n\r\n");
            let parsed = parse_headers(raw.as_bytes(), m.headers.direction).unwrap();
            assert_eq!(parsed.delivered_to, m.headers.delivered_to);
            m.headers.evidence.insert(
                "delivered-to".into(),
                parsed.evidence["delivered-to"].clone(),
            );
        });
        a.edit(3, |m| {
            m.headers.original_to = std::mem::take(&mut m.headers.delivered_to);
        });
        let listed = a.matches();
        for uid in [1, 3, 4] {
            assert!(listed.messages.iter().all(|m| m.selected.uid != uid));
            assert!(
                listed
                    .left_out
                    .iter()
                    .any(|l| l.message.selected.uid == uid && l.reason == Reason::AmbiguousAddress)
            );
        }
        let p = a.preview(options).unwrap();
        assert_eq!(moved(&p).len(), 1);
        assert_eq!(
            reasons(&p),
            [1, 3, 4].map(|uid| (uid, Reason::AmbiguousAddress))
        );
    }
}

#[test]
fn payment_mail_and_known_invoices_stay_out() {
    use crate::invoice::{Attachment, Body, ContentEvidence, Source};
    let mut a = account(Provider::MailboxOrg);
    let options = a.options(&[1, 2, 3, 4], Placement::Trash);
    a.edit(1, |m| m.headers.subject = "Payment received".into());
    a.edit(2, |m| {
        m.headers.subject = "Deine Bestellung ist bezahlt".into()
    });
    // Mailroom read the original from another folder than the inbox.
    let hash = a.mailbox.snapshot().census.folders["INBOX"].messages[&3]
        .headers
        .message_id_hash
        .clone();
    let source = Source {
        id: "Archive/7/9".into(),
        folder: "Archive".into(),
        uidvalidity: 7,
        uid: 9,
        message_id_hash: hash,
        original: String::new(),
        evidence: ContentEvidence::Known {
            body: Body::Other,
            attachments: vec![Attachment {
                name: "document.pdf".into(),
                media_type: "application/pdf".into(),
                bytes: vec![1],
            }],
        },
        acquired: true,
    };
    a.state.invoices.sources.insert(source.id.clone(), source);
    let listed = a.matches();
    let offered: Vec<_> = listed.messages.iter().map(|m| m.selected.uid).collect();
    assert_eq!(offered, [4]);
    let p = a.preview(options).unwrap();
    assert_eq!(moved(&p), [(4, "Trash")]);
    let aside = [1, 2, 3].map(|uid| (uid, Reason::Receipt));
    assert_eq!(reasons(&p), aside);
}

#[test]
fn a_date_in_the_future_is_unknown() {
    let mut a = account(Provider::MailboxOrg);
    a.edit(1, |m| m.internal_date = "01-Oct-2036 10:00:00 +0000".into());
    let listed = a.matches();
    let first = listed
        .messages
        .iter()
        .find(|m| m.selected.uid == 1)
        .unwrap();
    assert_eq!((first.delivered, first.bulk), (None, false));
}

#[test]
fn unavailable_actions_name_their_reason_and_never_become_another_action() {
    let mut gmail = account(Provider::Gmail);
    let actions = gmail.matches().actions;
    assert_eq!((actions.trash, actions.mark_read), (None, None));
    assert_eq!((actions.archive, actions.file), (None, None));
    assert_eq!(actions.folders, ["Newsletters"]);
    gmail.mailbox.state.census.acquisition.last_successful =
        Some(crate::census::acquisition::Snapshot {
            version: 1,
            adapter: "mailroom/synthetic/v1".into(),
            account: gmail.state.census.account.clone(),
            provider: Provider::Gmail,
            attempt_id: String::new(),
            topology_observed_at: 0,
            completed_at: None,
            imap_capabilities: ["IMAP4REV1".into(), "MOVE".into()].into(),
            folders: vec![],
        });
    let actions = gmail.matches().actions;
    assert_eq!(actions.trash, Some(Unavailable::NoMove));
    assert_eq!((actions.mark_read, actions.archive), (None, None));
    let mut mailbox = account(Provider::MailboxOrg);
    mailbox.mailbox.state.census.folder_roles.remove("Trash");
    mailbox.mailbox.state.census.folder_roles.remove("Archive");
    let actions = mailbox.matches().actions;
    assert_eq!(actions.archive, Some(Unavailable::NoArchive));
    assert_eq!(actions.trash, Some(Unavailable::NoTrash));
    let elsewhere = Placement::File {
        folder: "Missing".into(),
    };
    for (account, placement) in [
        (&gmail, Placement::Trash),
        (&gmail, elsewhere.clone()),
        (&mailbox, Placement::Trash),
        (&mailbox, Placement::Archive),
        (&mailbox, elsewhere),
    ] {
        let refused = account.preview(account.options(&[1], placement));
        assert_eq!(refused.err().unwrap(), "cleanup_unavailable");
    }
}

#[test]
fn archive_uses_the_year_folder_only_when_the_account_has_one() {
    let mut a = account(Provider::MailboxOrg);
    let p = a.preview(a.options(&[1, 4], Placement::Archive)).unwrap();
    assert_eq!(moved(&p), [(1, "Archive"), (4, "Archive")]);
    let roles = &mut a.mailbox.state.census.folder_roles;
    roles.insert("Archive/2026".into(), BTreeSet::new());
    let p = a.preview(a.options(&[1, 4], Placement::Archive)).unwrap();
    assert_eq!(moved(&p), [(1, "Archive/2026"), (4, "Archive")]);
}

#[test]
fn the_recheck_sets_changed_messages_aside_and_keeps_the_rest() {
    let mut a = account(Provider::MailboxOrg);
    let options = a.options(&[1, 2, 3, 4, 5], Placement::Archive);
    a.edit(1, |m| m.flags.insert("\\Flagged".into()));
    a.edit(3, |m| m.flags.insert("\\Seen".into()));
    a.expunge(4);
    let p = a.preview(options).unwrap();
    assert_eq!(
        moved(&p),
        [(2, "Archive")],
        "A starred message moves when chosen"
    );
    assert_eq!(
        reasons(&p),
        [
            (1, Reason::StarChanged),
            (3, Reason::ReadStateChanged),
            (4, Reason::LeftInbox),
            (5, Reason::Receipt),
        ]
    );
}

#[test]
fn malformed_selections_are_refused() {
    let a = account(Provider::MailboxOrg);
    let valid = a.options(&[1], Placement::Archive);
    let refused = |change: fn(&mut Options)| {
        let mut options = valid.clone();
        change(&mut options);
        a.preview(options).is_err()
    };
    fn cleanup(options: &mut Options) -> &mut ListCleanup {
        match &mut options.intent {
            Intent::CleanUpList(cleanup) => cleanup,
            _ => unreachable!(),
        }
    }
    assert!(refused(|o| o.protect_flagged = true));
    assert!(refused(|o| o.scope = Scope::EveryFolder));
    assert!(refused(|o| o.selected = Some(BTreeSet::new())));
    assert!(refused(|o| cleanup(o).messages.clear()));
    assert!(refused(|o| {
        let first = cleanup(o).messages[0].clone();
        cleanup(o).messages.push(first);
    }));
    assert!(refused(|o| {
        let first = cleanup(o).messages[0].clone();
        cleanup(o).messages = (1..=LIMIT as u32 + 1)
            .map(|uid| Selected {
                uid,
                ..first.clone()
            })
            .collect();
    }));
}

#[test]
fn filing_keeps_the_read_state_and_undo_leaves_later_moves_alone() {
    let mut a = account(Provider::MailboxOrg);
    let run = a.start(&[1, 2, 3], Placement::Trash);
    a.edit(3, |m| m.flags.insert("\\Flagged".into()));
    a.advance(&run);
    let saved = &a.state.backlog[0];
    assert_eq!(saved.status, Status::Completed);
    assert!(matches!(&saved.outcomes[..], [
        Outcome::Applied { .. },
        Outcome::Applied { .. },
        Outcome::Conflict { reason },
    ] | [
        Outcome::Applied { .. },
        Outcome::Conflict { reason },
        Outcome::Applied { .. },
    ] | [
        Outcome::Conflict { reason },
        Outcome::Applied { .. },
        Outcome::Applied { .. },
    ] if reason == CHANGED));
    assert_eq!(a.uids("Trash").len(), 2);
    assert!(
        a.uids("INBOX").contains(&3),
        "A message starred after approval stays"
    );
    let trash = &a.mailbox.snapshot().census.folders["Trash"];
    let read = |m: &&MessageRecord| m.flags.contains("\\Seen");
    assert_eq!(trash.messages.values().filter(read).count(), 1);
    // The user moves one of them on.
    let trash = a.mailbox.state.census.folders.get_mut("Trash").unwrap();
    let elsewhere = *trash.messages.keys().next().unwrap();
    trash.messages.remove(&elsewhere);
    trash.live_uids.remove(&elsewhere);
    let inbox = a.uids("INBOX").len();
    a.undo(&run);
    assert_eq!(a.uids("INBOX").len(), inbox + 1);
    let undone = &a.state.backlog[0].undo;
    assert_eq!(
        undone
            .iter()
            .filter(|u| matches!(u, Undo::Restored { .. }))
            .count(),
        1
    );
    assert_eq!(
        undone
            .iter()
            .filter(|u| matches!(u, Undo::Conflict { .. }))
            .count(),
        1
    );
}

#[test]
fn gmail_changes_only_the_inbox_and_the_chosen_label() {
    let labels = |a: &Account, uid| {
        a.mailbox.snapshot().census.folders["INBOX"].messages[&uid]
            .gmail_labels
            .clone()
    };
    let set = |v: &[&str]| -> BTreeSet<String> { v.iter().map(|s| s.to_string()).collect() };
    let mut a = account(Provider::Gmail);
    let archived = a.start(&[1], Placement::Archive);
    a.advance(&archived);
    assert_eq!(labels(&a, 1), set(&["Kept"]));
    let folder = "Newsletters".to_owned();
    let filed = a.start(&[2], Placement::File { folder });
    a.advance(&filed);
    assert_eq!(labels(&a, 2), set(&["Kept", "Newsletters"]));
    a.edit(2, |m| m.gmail_labels.insert("Later".into()));
    a.undo(&filed);
    assert_eq!(labels(&a, 2), set(&["\\Inbox", "Kept", "Later"]));
    // The label was there before the run, and the user then took it off.
    let folder = "Newsletters".to_owned();
    a.edit(3, |m| m.gmail_labels.insert(folder.clone()));
    let refiled = a.start(&[3], Placement::File { folder });
    a.advance(&refiled);
    a.edit(3, |m| m.gmail_labels.remove("Newsletters"));
    a.undo(&refiled);
    assert_eq!(labels(&a, 3), set(&["Kept"]));
}

#[test]
fn an_unfinished_cleanup_holds_only_its_own_messages() {
    let mut a = account(Provider::MailboxOrg);
    let first = a.start(&[1], Placement::Archive);
    let listed = a.matches().left_out;
    assert!(
        listed
            .iter()
            .any(|l| l.message.selected.uid == 1 && l.reason == Reason::UnfinishedCleanup)
    );
    let p = a.preview(a.options(&[1, 3], Placement::Archive)).unwrap();
    assert_eq!(moved(&p), [(3, "Archive")]);
    assert_eq!(reasons(&p), [(1, Reason::UnfinishedCleanup)]);
    let second = a.start(&[3], Placement::Archive);
    a.advance(&second);
    a.advance(&first);
    assert!(
        a.state
            .backlog
            .iter()
            .all(|r| r.status == Status::Completed)
    );
}

#[test]
fn undo_closes_ninety_days_after_completion() {
    let mut a = account(Provider::MailboxOrg);
    let run = a.start(&[1], Placement::Archive);
    a.advance(&run);
    let done = a.state.backlog[0].completed_at.unwrap();
    assert!(done <= retention::now());
    a.state.backlog[0].completed_at = Some(done - retention::WINDOW_SECS);
    let refused = undo_preview(&a.state, &a.mailbox, a.store.keys(), &run);
    assert_eq!(refused.err().unwrap(), "undo_expired");
}

#[test]
fn a_plan_records_its_scope_without_the_selection() {
    let mut a = account(Provider::MailboxOrg);
    a.start(&[1], Placement::Archive);
    let saved = a.store.load_state().unwrap();
    let cleanup = saved.backlog[0].plan.options.intent.cleanup().unwrap();
    assert_eq!(cleanup.scope.recipient, ALIAS);
    assert!(cleanup.messages.is_empty());
}

#[test]
fn marking_as_read_alone_leaves_the_messages_in_the_inbox() {
    let mut a = account(Provider::MailboxOrg);
    a.edit(3, |m| m.flags.insert("\\Seen".into()));
    let before = a.uids("INBOX");
    let run = a.start(&[1, 2, 3, 4], Placement::Keep);
    let aside = [2, 3].map(|uid| (uid, Reason::AlreadyRead));
    let planned = &a.state.backlog[0].plan;
    let mut found: Vec<_> = planned
        .set_aside
        .iter()
        .map(|s| (s.uid, s.reason))
        .collect();
    found.sort();
    assert_eq!(found, aside);
    a.advance(&run);
    assert_eq!(a.uids("INBOX"), before);
    let read = a.subjects("INBOX", true);
    assert!(read.contains(&"Monday offers") && read.contains(&"Undated offers"));
    let summary = a.state.backlog[0].read_summary().unwrap();
    assert_eq!((summary.marked, summary.undoable), (2, 2));
    let filing = undo_preview(&a.state, &a.mailbox, a.store.keys(), &run);
    assert!(filing.is_err(), "The run filed nothing");
    a.unread(&run);
    let unread = a.subjects("INBOX", false);
    assert!(unread.contains(&"Monday offers") && unread.contains(&"Undated offers"));
    assert!(a.subjects("INBOX", true).contains(&"Tuesday offers"));
}

#[test]
fn filing_and_read_state_are_undone_separately() {
    for read_first in [true, false] {
        let mut a = account(Provider::MailboxOrg);
        let run = a.start_read(&[1, 2], Placement::Archive);
        a.advance(&run);
        assert_eq!(
            a.subjects("Archive", true),
            ["Monday offers", "Tuesday offers"]
        );
        if read_first {
            a.unread(&run);
            assert_eq!(a.subjects("Archive", false), ["Monday offers"]);
            a.undo(&run);
            assert!(a.subjects("INBOX", false).contains(&"Monday offers"));
        } else {
            a.undo(&run);
            assert!(a.subjects("INBOX", true).contains(&"Monday offers"));
        }
        assert!(a.uids("Archive").is_empty());
        assert!(a.subjects("INBOX", true).contains(&"Tuesday offers"));
    }
}

#[test]
fn undo_leaves_a_read_state_alone_that_changed_later() {
    let mut a = account(Provider::MailboxOrg);
    let run = a.start(&[1, 3, 4], Placement::Keep);
    a.advance(&run);
    a.edit(1, |m| m.flags.insert("\\Flagged".into()));
    a.expunge(4);
    let skipped = [(Skipped::ChangedLater, 1), (Skipped::Moved, 1)];
    let p = read_state::undo_preview(&a.state, &a.mailbox, a.store.keys(), &run).unwrap();
    assert_eq!((p.messages.len(), p.skipped), (1, skipped.into()));
    a.unread(&run);
    let summary = a.state.backlog[0].read_summary().unwrap().undo.unwrap();
    assert_eq!(summary.restored, 1);
    assert_eq!(summary.skipped, skipped.into());
    assert!(a.subjects("INBOX", true).contains(&"Monday offers"));
    assert!(a.subjects("INBOX", false).contains(&"New sender"));
}

#[test]
fn undo_of_the_read_state_waits_for_an_unfinished_run() {
    let mut a = account(Provider::MailboxOrg);
    let run = a.start(&[1, 3], Placement::Keep);
    a.advance(&run);
    let next = a.start(&[1], Placement::Archive);
    let p = read_state::undo_preview(&a.state, &a.mailbox, a.store.keys(), &run).unwrap();
    assert_eq!(p.messages.len(), 1);
    assert_eq!(p.skipped, [(Skipped::Unfinished, 1)].into());
    a.advance(&next);
    let p = read_state::undo_preview(&a.state, &a.mailbox, a.store.keys(), &run).unwrap();
    assert_eq!(p.skipped, [(Skipped::Moved, 1)].into());
}

#[test]
fn a_read_state_without_undo_needs_its_own_approval() {
    let mut a = account(Provider::Gmail);
    let p = a.preview(a.options(&[1], Placement::Keep)).unwrap();
    assert_eq!(p.read_undo, Some(false));
    let receipt = p.receipt.clone();
    assert!(start(&mut a.state, p, &receipt).is_err());
    assert!(a.state.backlog.is_empty());
    let run = a.start(&[1], Placement::Keep);
    a.advance(&run);
    assert!(a.subjects("INBOX", true).contains(&"Monday offers"));
    let refused = read_state::undo_preview(&a.state, &a.mailbox, a.store.keys(), &run);
    assert!(refused.is_err());
    // The approval names a limit, so it is wrong where there is none.
    let p = a.preview(a.options(&[3], Placement::Archive)).unwrap();
    let approval = Approval {
        receipt: &p.receipt.clone(),
        without_undo: true,
    };
    assert!(start(&mut a.state, p, approval).is_err());
}

#[test]
fn trash_is_never_combined_with_another_action() {
    for provider in [Provider::MailboxOrg, Provider::Gmail] {
        let a = account(provider);
        assert!(a.preview(a.options(&[1], Placement::Trash)).is_ok());
        assert!(a.preview(a.reading(&[1], Placement::Trash)).is_err());
    }
}

#[test]
fn undo_of_gmail_trash_closes_when_gmail_may_delete() {
    let mut a = account(Provider::Gmail);
    let run = a.start(&[1], Placement::Trash);
    a.advance(&run);
    let month = 30 * 24 * 60 * 60;
    let moved = a.state.backlog[0].trashed_at.unwrap();
    a.state.backlog[0].trashed_at = Some(moved - month + 60);
    assert!(undo_preview(&a.state, &a.mailbox, a.store.keys(), &run).is_ok());
    a.state.backlog[0].trashed_at = Some(moved - month);
    let refused = undo_preview(&a.state, &a.mailbox, a.store.keys(), &run);
    assert_eq!(refused.err().unwrap(), "undo_expired");
}
