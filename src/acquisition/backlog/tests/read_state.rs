//! Mark as read against the MOVE fake.
use super::*;
use crate::backlog::{
    Intent, Scope,
    list_cleanup::{ListCleanup, ListScope, Placement, matches},
    read_state::{self as model, Approval, MarksRead, Summary},
};

/// A mailbox with two unread list messages, 4 and 8.
fn mailbox(condstore: bool) -> Workflow {
    let w = Workflow::prepared(None, |root| {
        if condstore {
            std::fs::write(root.join("move-condstore"), "advertised").unwrap();
        }
    });
    list_with_trash(&w);
    w.edit_provider(|inbox| {
        for uid in [4, 8] {
            inbox.messages.get_mut(&uid).unwrap().flags.remove("\\Seen");
        }
    });
    w.scan();
    w
}
fn elsewhere() -> Placement {
    Placement::File {
        folder: "Personal/Studio".into(),
    }
}
impl Workflow {
    fn reading(&self, placement: Placement) -> Options {
        let saved = self.store().load_state().unwrap();
        let scope = ListScope {
            list_id: "news.studio.example".into(),
            recipient: "owner@home.example.test".into(),
        };
        let now = crate::backlog::retention::now();
        let provider = self.account.provider;
        let listed = matches(&saved, &saved.census, provider, scope, None, now).unwrap();
        assert_eq!(listed.messages.len(), 2);
        Options {
            scope: Scope::Inbox,
            protect_flagged: false,
            selected: None,
            intent: Intent::CleanUpList(ListCleanup {
                messages: listed.messages.into_iter().map(|m| m.selected).collect(),
                scope: listed.scope,
                placement,
                mark_read: true,
                uidvalidity: listed.uidvalidity,
            }),
        }
    }
    fn approve(&self, placement: Placement, without_undo: bool) -> Result<(), AcquisitionError> {
        let options = self.reading(placement);
        let p = self.preview_of(options.clone())?;
        let store = self.store();
        let mut saved = store.load_state().unwrap();
        self.repo.backlog_confirm(
            &self.account,
            &store,
            &mut saved,
            options,
            Approval {
                receipt: &p.receipt,
                without_undo,
            },
            Cancellation::default(),
            |_| Ok(()),
        )
    }
    fn unread_preview(&self) -> Result<model::UndoPreview, AcquisitionError> {
        let (id, store) = (self.run().id, self.store());
        let saved = store.load_state().unwrap();
        self.repo.backlog_read_undo_preview(
            &self.account,
            &store,
            &saved,
            &id,
            Cancellation::default(),
        )
    }
    fn unread(&self) {
        let p = self.unread_preview().unwrap();
        self.unread_until(Some(&p.receipt), Cancellation::default())
            .unwrap();
    }
    fn unread_until(
        &self,
        receipt: Option<&str>,
        cancel: Cancellation,
    ) -> Result<(), AcquisitionError> {
        let (id, store) = (self.run().id, self.store());
        let mut saved = store.load_state().unwrap();
        self.repo.backlog_read_undo(
            &self.account,
            &store,
            &mut saved,
            &id,
            receipt,
            cancel,
            |_| Ok(()),
        )
    }
    /// Starts the Undo and stops it before its first STORE.
    fn stopped_unread(&self) {
        use crate::acquisition::gmail_backlog::AT_BOUNDARY;
        let p = self.unread_preview().unwrap();
        let cancel = Cancellation::default();
        let stop = cancel.clone();
        let hook = move || stop.cancel();
        AT_BOUNDARY.set(Some(("read_undo_begun".into(), Box::new(hook))));
        assert!(self.unread_until(Some(&p.receipt), cancel).is_err());
        AT_BOUNDARY.set(None);
    }
    fn delete_folder(&self, name: &str) {
        let (id, root) = (&self.account.id, self.root.path());
        let store = self.repo.fixture_sieve_store(id, root).unwrap();
        let mut provider = store.load_state().unwrap();
        provider.census.folders.remove(name);
        let folders = provider.synthetic_folders.as_mut().unwrap();
        (folders.inventory.mailboxes).retain(|m| m.name.decoded != name);
        store.save_state(&mut provider).unwrap();
    }
    /// How many messages of `folder` belong to the list, and how many of
    /// those are read.
    fn list(&self, folder: &str) -> (usize, usize) {
        let provider = self.provider();
        let messages = provider.census.folders[folder].messages.values();
        let listed: Vec<_> = messages
            .filter(|m| [2004, 2008].contains(&m.size))
            .collect();
        let read = listed.iter().filter(|m| m.flags.contains("\\Seen"));
        (listed.len(), read.count())
    }
    fn edit(&self, folder: &str, flag: &str) {
        let (id, root) = (&self.account.id, self.root.path());
        let store = self.repo.fixture_sieve_store(id, root).unwrap();
        let mut provider = store.load_state().unwrap();
        let folder = provider.census.folders.get_mut(folder).unwrap();
        let listed = folder.messages.values_mut().find(|m| m.size == 2004);
        listed.unwrap().flags.insert(flag.into());
        store.save_state(&mut provider).unwrap();
    }
    fn stores(&self) -> Vec<String> {
        let log = std::fs::read_to_string(self.path("seen-wire.log")).unwrap_or_default();
        log.lines().map(str::to_owned).collect()
    }
    fn summary(&self) -> Summary {
        self.run().read_summary().unwrap()
    }
}

#[test]
fn marking_alone_never_moves_a_message() {
    let w = mailbox(true);
    w.approve(Placement::Keep, false).unwrap();
    assert_eq!(w.run().status, Status::Complete);
    assert_eq!(w.list("INBOX"), (2, 2));
    assert!(w.wires().is_empty());
    let stores = w.stores();
    assert_eq!(stores.len(), 1);
    assert!(stores[0].starts_with("UID STORE 4,8 (UNCHANGEDSINCE "));
    assert!(w.undo_preview().is_err(), "The run filed nothing");
    w.edit("INBOX", "\\Flagged");
    let p = w.unread_preview().unwrap();
    assert_eq!(p.skipped, [(model::Skipped::ChangedLater, 1)].into());
    w.unread();
    assert_eq!(w.list("INBOX"), (2, 1));
    w.reconcile_is_stable();
}

#[test]
fn filed_messages_are_marked_where_the_move_put_them() {
    let w = mailbox(true);
    w.approve(elsewhere(), false).unwrap();
    assert_eq!(w.run().read_progress(), Some((2, 1)));
    assert_eq!(w.run().status, Status::Complete);
    assert_eq!(w.list("Personal/Studio"), (2, 2));
    w.unread();
    assert_eq!(w.list("Personal/Studio"), (2, 0));
    w.undo(&w.undo_preview().unwrap()).unwrap();
    assert_eq!(w.list("INBOX"), (2, 0));

    let w = mailbox(true);
    w.approve(elsewhere(), false).unwrap();
    w.undo(&w.undo_preview().unwrap()).unwrap();
    assert_eq!(w.list("INBOX"), (2, 2), "They stay read");
    assert!(w.unread_preview().is_err(), "The messages have new places");
}

#[test]
fn an_undo_ends_once_the_folder_is_deleted() {
    let w = mailbox(true);
    w.approve(elsewhere(), false).unwrap();
    w.stopped_unread();
    w.delete_folder("Personal/Studio");
    w.unread_until(None, Cancellation::default()).unwrap();
    let undo = w.summary().undo.unwrap();
    assert_eq!(undo.skipped, [(model::Skipped::Moved, 2)].into());
    assert_eq!(w.stores().len(), 1);
}

/// The user edits the workspace while an Undo is stopped, before its STORE or
/// after one whose answer was lost.
#[test]
fn a_read_undo_whose_approval_changed_can_be_closed() {
    for (lost, placement) in [(false, Placement::Keep), (true, elsewhere())] {
        let w = mailbox(true);
        w.approve(placement, false).unwrap();
        w.stopped_unread();
        let edit = |edit: &dyn Fn(&mut crate::census::AccountState)| {
            let store = w.store();
            let mut saved = store.load_state().unwrap();
            edit(&mut saved);
            store.save_state(&mut saved).unwrap();
        };
        let read = |saved: &mut crate::census::AccountState| {
            let part = saved.protocol_backlog.runs[0].read.as_mut();
            part.unwrap().undo_one_by_one();
        };
        edit(&read);
        if lost {
            w.set("seen-mode", "lost");
            assert!(w.unread_until(None, Cancellation::default()).is_err());
        }
        let later = |by: i64| {
            edit(&|saved| saved.workspace.as_mut().unwrap().input.as_of += by);
        };
        later(1);
        assert!(w.unread_until(None, Cancellation::default()).is_err());
        assert_eq!(w.stores().len(), 1 + usize::from(lost));
        if lost {
            assert!(!w.run().closable(), "One answer is still unknown");
            w.reconcile().unwrap();
        } else {
            later(-1);
            assert!(w.close_preview().is_err(), "The Undo can continue");
            later(1);
        }
        let p = w.close_preview().unwrap();
        assert_eq!(
            p.reason,
            crate::backlog::protocol::CloseReason::UndoUnavailable
        );
        w.close(&p.receipt).unwrap();
        assert!(w.run().settled());
        w.preview().unwrap();
    }
}

/// The server stops keeping mod-sequences while an Undo is stopped.
#[test]
fn an_undo_that_lost_its_mod_sequences_can_be_closed_or_go_on() {
    use crate::backlog::protocol::CloseReason;
    for placement in [Placement::Keep, elsewhere()] {
        let w = mailbox(true);
        w.approve(placement, false).unwrap();
        w.stopped_unread();
        w.set("nomodseq", "");
        assert!(w.unread_until(None, Cancellation::default()).is_err());
        assert_eq!((w.run().status, w.stores().len()), (Status::Conflict, 1));
        let p = w.close_preview().unwrap();
        assert_eq!(p.reason, CloseReason::UndoUnavailable);
        std::fs::remove_file(w.path("nomodseq")).unwrap();
        w.unread_until(None, Cancellation::default()).unwrap();
        assert_eq!(w.run().status, Status::Complete);
        w.preview().unwrap();
    }
}

#[test]
fn the_summary_of_a_run_that_only_marked_counts_its_undo() {
    use crate::backlog::retention::WINDOW_SECS;
    let mut w = mailbox(true);
    w.approve(Placement::Keep, false).unwrap();
    assert_eq!(w.run().read_progress(), Some((2, 1)));
    w.unread();
    let ended = w.run().completed_at.unwrap();
    clocked(&mut w, ended + WINDOW_SECS);
    let journal = retain(&w).protocol_backlog;
    assert!(journal.runs.is_empty());
    let s = &journal.summaries[0];
    assert_eq!((s.status, s.applied, s.restored), (Status::Undone, 2, 2));
    assert!(w.store().load_state().unwrap().protocol_backlog == journal);
}

#[test]
fn a_lost_answer_is_looked_up_and_never_sent_again() {
    let w = mailbox(true);
    w.set("seen-mode", "lost");
    assert!(w.approve(elsewhere(), false).is_err());
    assert_eq!(w.run().status, Status::Uncertain);
    assert!(w.resume(false).is_err());
    assert!(w.undo_preview().is_err());
    w.reconcile().unwrap();
    assert_eq!(w.run().status, Status::Complete);
    assert_eq!((w.stores().len(), w.wires().len()), (1, 1));
    assert_eq!(w.summary().unproven, 2);
    assert!(w.unread_preview().is_err());
    w.undo(&w.undo_preview().unwrap()).unwrap();
    assert_eq!(w.list("INBOX"), (2, 2));
}

#[test]
fn the_server_refuses_a_message_that_changed_in_the_last_moment() {
    let w = mailbox(true);
    w.set("seen-race", "before");
    w.approve(elsewhere(), false).unwrap();
    assert_eq!((w.summary().marked, w.summary().changed), (1, 1));
    assert_eq!(w.list("Personal/Studio"), (2, 1));
    assert_eq!(w.run().status, Status::Complete);
}

#[test]
fn without_mod_sequences_the_user_confirms_that_undo_is_impossible() {
    let w = mailbox(false);
    assert!(w.approve(elsewhere(), false).is_err());
    assert!(w.wires().is_empty() && w.stores().is_empty());
    w.approve(elsewhere(), true).unwrap();
    assert!(w.stores()[0].ends_with(" +FLAGS (\\Seen)"));
    assert!(!w.stores()[0].contains("UNCHANGEDSINCE"));
    assert_eq!(w.list("Personal/Studio"), (2, 2));
    assert!(w.unread_preview().is_err());
    w.undo(&w.undo_preview().unwrap()).unwrap();
    assert_eq!(w.list("INBOX"), (2, 2));
}
