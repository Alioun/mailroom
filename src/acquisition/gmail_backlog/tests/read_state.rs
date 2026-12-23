//! Mark as read and Trash against the Gmail fake.
use super::*;
use crate::backlog::{
    Intent,
    list_cleanup::Placement,
    protocol::CloseReason,
    read_state::{self as model, Approval, MarksRead, Summary, UndoSummary},
};

const UNREAD: [&str; 3] = ["1001", "1002", "1003"];

/// A mailbox whose three list messages are unread.
fn mailbox(condstore: bool) -> Fixture {
    let f = setup(|root| {
        if condstore {
            std::fs::write(root.join("gmail-condstore"), "advertised").unwrap();
        }
    });
    f.other("unread:1001");
    f.other("unread:1002");
    f.refresh();
    f
}
/// Cancels once the run gets to `boundary`.
fn stop_at(boundary: &str, cancel: &Cancellation) {
    let cancel = cancel.clone();
    AT_BOUNDARY.set(Some((boundary.into(), Box::new(move || cancel.cancel()))));
}
impl Fixture {
    fn reading(&self, ids: &[&str], placement: Placement) -> Options {
        let mut options = self.cleanup(ids, placement);
        if let Intent::CleanUpList(cleanup) = &mut options.intent {
            cleanup.mark_read = true;
        }
        options
    }
    fn approve(&self, options: Options, without_undo: bool) -> Result<(), AcquisitionError> {
        self.approve_until(options, without_undo, Cancellation::default())
    }
    fn approve_until(
        &self,
        options: Options,
        without_undo: bool,
        cancel: Cancellation,
    ) -> Result<(), AcquisitionError> {
        let p = self.preview(options.clone())?;
        let store = self.store();
        let mut saved = store.load_state().unwrap();
        let approval = Approval {
            receipt: &p.receipt,
            without_undo,
        };
        let check = |_: &AccountState| Ok(());
        self.repo.gmail_confirm(
            &self.account,
            &store,
            &mut saved,
            options,
            approval,
            cancel,
            check,
        )
    }
    fn mark(&self, ids: &[&str], placement: Placement) {
        self.approve(self.reading(ids, placement), false).unwrap();
        assert_eq!(self.run().status, Status::Complete);
    }
    fn unread_preview(&self) -> Result<model::UndoPreview, AcquisitionError> {
        self.unread_preview_of(&self.run().id)
    }
    fn unread_preview_of(&self, id: &str) -> Result<model::UndoPreview, AcquisitionError> {
        let store = self.store();
        let saved = store.load_state().unwrap();
        self.repo.gmail_read_undo_preview(
            &self.account,
            &store,
            &saved,
            id,
            Cancellation::default(),
        )
    }
    fn unread_with(&self, receipt: Option<&str>) -> Result<(), AcquisitionError> {
        self.unread_until(receipt, Cancellation::default())
    }
    fn unread_until(
        &self,
        receipt: Option<&str>,
        cancel: Cancellation,
    ) -> Result<(), AcquisitionError> {
        let (id, store) = (self.run().id, self.store());
        let mut saved = store.load_state().unwrap();
        self.repo.gmail_read_undo(
            &self.account,
            &store,
            &mut saved,
            &id,
            receipt,
            cancel,
            |_| Ok(()),
        )
    }
    fn unread(&self) {
        let p = self.unread_preview().unwrap();
        self.unread_with(Some(&p.receipt)).unwrap();
    }
    fn is_read(&self, id: &str) -> bool {
        self.labels(id).2.contains("\\Seen")
    }
    fn read(&self) -> Vec<&str> {
        UNREAD.into_iter().filter(|id| self.is_read(id)).collect()
    }
    fn summary(&self) -> Summary {
        self.run().read_summary().unwrap()
    }
    /// The read state commands that reached the server.
    fn stores(&self) -> Vec<String> {
        let log = std::fs::read_to_string(self.path().join("seen-wire.log")).unwrap_or_default();
        log.lines().map(str::to_owned).collect()
    }
    fn once(&self, name: &str, value: &str) {
        std::fs::write(self.path().join(name), value).unwrap();
    }
    fn trashed(&self) -> BTreeSet<String> {
        self.provider().census.folders[fake::TRASH]
            .messages
            .values()
            .filter_map(|m| m.gmail_message_id.clone())
            .collect()
    }
}

#[test]
fn marking_alone_changes_only_the_read_state_and_undo_takes_it_back() {
    let f = mailbox(true);
    let before: Vec<_> = UNREAD.iter().map(|id| f.labels(id).1).collect();
    f.mark(&UNREAD, Placement::Keep);
    assert_eq!(f.read(), UNREAD);
    assert!(f.wires().is_empty(), "No label changed");
    let stores = f.stores();
    assert_eq!(stores.len(), 1);
    assert!(stores[0].starts_with("UID STORE 4,8,19 (UNCHANGEDSINCE "));
    assert!(stores[0].ends_with(") +FLAGS (\\Seen)"));
    assert_eq!((f.summary().marked, f.summary().undoable), (3, 3));
    assert!(f.undo_preview().is_err(), "The run filed nothing");

    let p = f.unread_preview().unwrap();
    assert_eq!(p.messages.len(), 3);
    f.unread_with(Some(&p.receipt)).unwrap();
    assert_eq!(f.read(), [""; 0]);
    assert!(f.stores()[1].ends_with(") -FLAGS (\\Seen)"));
    let after: Vec<_> = UNREAD.iter().map(|id| f.labels(id).1).collect();
    assert_eq!(after, before);
    assert!(f.labels("1002").2.contains("$unrelated"));
    assert_eq!(f.summary().undo.unwrap().restored, 3);
    assert!(f.unread_preview().is_err(), "One Undo per run");
}

#[test]
fn archive_keeps_the_read_state_unless_the_user_chose_to_change_it() {
    let f = mailbox(true);
    f.confirm(f.cleanup(&["1001"], Placement::Archive), |_| Ok(()))
        .unwrap();
    assert!(!f.is_read("1001"));
    assert!(f.run().read_summary().is_none());
    f.mark(&["1002"], Placement::Archive);
    assert!(f.is_read("1002"));
    assert!(!f.labels("1002").1.contains("\\Inbox"));
}

#[test]
fn filing_and_read_state_are_undone_separately() {
    let f = mailbox(true);
    let folder = "Andere".to_owned();
    f.mark(&["1001", "1003"], Placement::File { folder });
    assert_eq!(f.labels("1001").1, set(&["Andere"]));
    f.unread();
    assert_eq!(f.read(), [""; 0]);
    assert_eq!(f.labels("1001").1, set(&["Andere"]), "It stays filed");
    f.undo().unwrap();
    assert_eq!(f.labels("1001").1, set(&["\\Inbox"]));

    let f = mailbox(true);
    f.mark(&["1001", "1003"], Placement::Archive);
    f.other("label:1001:Später");
    f.undo().unwrap();
    assert_eq!(f.labels("1001").1, set(&["\\Inbox", "Später"]));
    assert_eq!(f.read(), ["1001", "1003"], "They stay read");
    assert!(
        f.unread_preview().is_err(),
        "The proof was for the old place"
    );
    let mut halfway = f.run();
    halfway.status = Status::Stopped;
    assert!(!halfway.read_undoable(), "Undo of the filing began");
}

#[test]
fn undo_waits_for_messages_that_an_unfinished_run_holds() {
    let f = mailbox(true);
    f.mark(&UNREAD, Placement::Keep);
    let first = f.run().id;
    f.refresh();
    f.rescanned();
    let cancel = Cancellation::default();
    stop_at("gmail_consumed", &cancel);
    let archive = f.cleanup(&["1002"], Placement::Archive);
    assert!(f.approve_until(archive, false, cancel).is_err());
    AT_BOUNDARY.set(None);
    assert!(f.run().id != first && f.wires().is_empty());
    let p = f.unread_preview_of(&first).unwrap();
    assert_eq!(p.skipped, [(model::Skipped::Unfinished, 1)].into());
    assert_eq!(p.messages.len(), 2);
}

#[test]
fn undo_restores_unread_only_where_nobody_edited_the_message_later() {
    let f = mailbox(true);
    f.mark(&UNREAD, Placement::Keep);
    // The user marks one unread and read again, so its flags look untouched.
    f.other("unread:1001");
    f.refresh();
    f.other("read:1001");
    f.other("flag:1002");
    let p = f.unread_preview().unwrap();
    assert_eq!(p.skipped, [(model::Skipped::ChangedLater, 2)].into());
    assert_eq!(p.messages.len(), 1);
    f.other("flag:1003");
    let stale = f.unread_with(Some(&p.receipt));
    assert!(stale.is_err(), "The preview promised another result");
    assert_eq!(f.stores().len(), 1);
    assert_eq!(f.read(), UNREAD);
}

#[test]
fn the_server_refuses_a_message_that_changed_in_the_last_moment() {
    let f = mailbox(true);
    f.once("seen-race", "before");
    f.mark(&UNREAD, Placement::Keep);
    assert_eq!(f.read(), ["1002", "1003"]);
    assert_eq!((f.summary().marked, f.summary().changed), (2, 1));
    let p = f.unread_preview().unwrap();
    f.once("seen-race", "before");
    f.unread_with(Some(&p.receipt)).unwrap();
    let expected = UndoSummary {
        restored: 1,
        skipped: [(model::Skipped::ChangedLater, 1)].into(),
        ..Default::default()
    };
    assert_eq!(f.summary().undo.unwrap(), expected);
}

/// Another client stars the first message after the look has read it, and the
/// last message changes there and back before the look gets to it.
#[test]
fn an_edit_during_the_look_is_never_overwritten() {
    let f = mailbox(true);
    f.once("seen-race", "look");
    f.mark(&UNREAD, Placement::Keep);
    assert_eq!(f.read(), ["1002"]);
    assert!(f.labels("1001").2.contains("\\Flagged"));
    assert_eq!((f.summary().marked, f.summary().changed), (1, 2));
}

#[test]
fn an_edit_right_after_the_store_leaves_no_proof_for_undo() {
    for (name, value) in [("seen-race", "after"), ("seen-mode", "silent")] {
        let f = mailbox(true);
        f.once(name, value);
        f.mark(&["1001"], Placement::Keep);
        assert!(f.is_read("1001"));
        assert_eq!((f.summary().marked, f.summary().undoable), (1, 0));
        assert!(f.unread_preview().is_err());
    }
}

#[test]
fn a_lost_answer_is_looked_up_and_never_sent_again() {
    for (mode, read) in [("lost", true), ("lost_before", false)] {
        let f = mailbox(true);
        f.once("seen-mode", mode);
        assert!(
            f.approve(f.reading(&["1001"], Placement::Archive), false)
                .is_err()
        );
        assert_eq!(f.run().status, Status::Uncertain);
        assert!(f.resume(false).is_err());
        assert!(f.undo().is_err(), "Its read state is still unknown");
        f.reconcile().unwrap();
        assert_eq!(f.run().status, Status::Complete);
        assert_eq!(f.stores().len(), 1);
        assert_eq!(f.is_read("1001"), read);
        let s = f.summary();
        assert_eq!((s.unproven, s.unapplied), (read as usize, !read as usize));
        assert!(f.unread_preview().is_err(), "Nobody can prove who did it");
        f.undo().unwrap();
        assert!(f.labels("1001").1.contains("\\Inbox"));
        assert_eq!(f.is_read("1001"), read);
    }
}

#[test]
fn a_lost_answer_to_undo_is_looked_up_and_never_sent_again() {
    let f = mailbox(true);
    f.mark(&["1001"], Placement::Archive);
    let p = f.unread_preview().unwrap();
    f.once("seen-mode", "lost");
    assert!(f.unread_with(Some(&p.receipt)).is_err());
    assert!(f.unread_with(None).is_err());
    assert!(f.undo().is_err());
    f.reconcile().unwrap();
    assert_eq!(f.stores().len(), 2);
    let undo = f.summary().undo.unwrap();
    assert_eq!(undo.skipped, [(model::Skipped::UndoUnproven, 1)].into());
    f.undo().unwrap();
}

#[test]
fn a_crash_after_saving_the_store_never_sends_it_again() {
    let f = mailbox(true);
    f.crash("read_prepared", || {
        f.mark(&["1001"], Placement::Archive);
    });
    let sent = f.stores().len();
    assert_eq!(f.run().status, Status::Uncertain);
    assert!(f.resume(false).is_err());
    f.reconcile().unwrap();
    assert_eq!(f.stores().len(), sent);
    assert_eq!(f.summary().unapplied, 1);
}

#[test]
fn a_stop_between_filing_and_marking_can_be_continued_or_undone() {
    for resume in [true, false] {
        let f = mailbox(true);
        let cancel = Cancellation::default();
        stop_at("read_before_look", &cancel);
        let options = f.reading(&["1001", "1002"], Placement::Archive);
        assert!(f.approve_until(options, false, cancel).is_err());
        AT_BOUNDARY.set(None);
        assert_eq!(f.run().status, Status::Stopped);
        assert!(!f.labels("1001").1.contains("\\Inbox"));
        assert!(f.stores().is_empty());
        assert_eq!(f.summary().pending, 2);
        if resume {
            f.resume(false).unwrap();
            assert_eq!(f.run().status, Status::Complete);
            assert_eq!(f.read(), ["1001", "1002"]);
            assert_eq!(f.wires().len(), 1, "Nothing was filed twice");
        } else {
            f.undo().unwrap();
            assert!(f.labels("1001").1.contains("\\Inbox"));
            assert!(f.stores().is_empty());
        }
    }
}

#[test]
fn a_message_that_left_its_place_during_a_stop_is_not_marked() {
    let folder = "Andere".to_owned();
    for (placement, label) in [
        (Placement::File { folder }, "Andere"),
        (Placement::Keep, "\\Inbox"),
    ] {
        let f = mailbox(true);
        let cancel = Cancellation::default();
        stop_at("read_before_look", &cancel);
        let options = f.reading(&["1001", "1002"], placement);
        assert!(f.approve_until(options, false, cancel).is_err());
        AT_BOUNDARY.set(None);
        f.other(&format!("unlabel:1001:{label}"));
        f.resume(false).unwrap();
        assert_eq!(f.read(), ["1002"]);
        assert_eq!((f.summary().marked, f.summary().changed), (1, 1));
    }
}

#[test]
fn an_undo_of_the_read_state_ends_once_its_mailbox_is_gone() {
    let f = mailbox(true);
    f.mark(&["1001"], Placement::Archive);
    let p = f.unread_preview().unwrap();
    let cancel = Cancellation::default();
    stop_at("read_undo_begun", &cancel);
    assert!(f.unread_until(Some(&p.receipt), cancel).is_err());
    let hangup = f.path().join("gmail-hangup");
    let hang_up = move || std::fs::write(&hangup, "once").unwrap();
    AT_BOUNDARY.set(Some(("read_before_look".into(), Box::new(hang_up))));
    assert!(f.unread_with(None).is_err());
    AT_BOUNDARY.set(None);
    assert_eq!(f.summary().undo.unwrap().pending, 1, "It may continue");
    assert!(f.undo_preview().is_err());

    f.other("validity");
    f.unread_with(None).unwrap();
    let undo = f.summary().undo.unwrap();
    assert_eq!(undo.skipped, [(model::Skipped::Moved, 1)].into());
    assert_eq!(f.stores().len(), 1);
    assert!(f.undo_preview().is_ok(), "The filing Undo is free again");
}

#[test]
fn the_summary_of_a_run_that_only_marked_counts_its_undo() {
    use crate::backlog::retention::WINDOW_SECS;
    let mut f = mailbox(true);
    f.mark(&["1001", "1002"], Placement::Keep);
    assert_eq!(f.run().read_progress(), Some((2, 1)));
    f.other("flag:1001");
    f.unread();
    let later = f.run().completed_at.unwrap() + WINDOW_SECS;
    f.repo.clock = Some(std::sync::Arc::new(later.into()));
    let store = f.store();
    let mut saved = store.load_state().unwrap();
    f.repo.retain_backlog(&store, &mut saved).unwrap();
    drop(store);
    let journal = f.saved().gmail_backlog;
    assert!(journal.runs.is_empty());
    let s = &journal.summaries[0];
    assert_eq!((s.status, s.applied, s.restored), (Status::Undone, 2, 1));
}

#[test]
fn an_interrupted_undo_of_the_read_state_continues() {
    let f = mailbox(true);
    f.mark(&["1001"], Placement::Archive);
    let p = f.unread_preview().unwrap();
    let cancel = Cancellation::default();
    stop_at("read_undo_begun", &cancel);
    assert!(f.unread_until(Some(&p.receipt), cancel).is_err());
    AT_BOUNDARY.set(None);
    assert!(f.undo().is_err(), "One Undo at a time");
    assert!(!f.run().settled());
    f.unread_with(None).unwrap();
    assert!(!f.is_read("1001"));
    f.undo().unwrap();
}

/// A run whose read Undo has one batch for each message and stopped after
/// `restored` of them.
fn half_undone(restored: usize, placement: Placement) -> Fixture {
    let f = mailbox(true);
    f.mark(&["1001", "1002"], placement);
    let p = f.unread_preview().unwrap();
    let cancel = Cancellation::default();
    stop_at("read_undo_begun", &cancel);
    assert!(f.unread_until(Some(&p.receipt), cancel).is_err());
    let store = f.store();
    let mut saved = store.load_state().unwrap();
    let part = saved.gmail_backlog.runs[0].read.as_mut().unwrap();
    part.undo_one_by_one();
    store.save_state(&mut saved).unwrap();
    drop(store);
    if restored > 0 {
        let cancel = Cancellation::default();
        stop_at("read_observed", &cancel);
        assert!(f.unread_until(None, cancel).is_err());
    }
    AT_BOUNDARY.set(None);
    let undo = f.summary().undo.unwrap();
    assert_eq!((undo.restored, undo.pending), (restored, 2 - restored));
    assert_eq!(f.run().read_progress(), Some((restored, 2)));
    f
}
fn close_ended_undo(f: &Fixture) {
    assert_eq!(f.run().status, Status::Conflict);
    let sent = f.stores();
    let p = f.close_preview().unwrap();
    assert_eq!(p.reason, CloseReason::UndoUnavailable);
    f.close(&p.receipt).unwrap();
    assert!(f.unread_with(None).is_err());
    assert_eq!(f.stores(), sent);
    f.saved().gmail_backlog.validate(&f.account.id).unwrap();
    f.preview(Options::default()).unwrap();
}

#[test]
fn a_read_undo_whose_approval_changed_can_be_closed() {
    for (restored, placement) in [(0, Placement::Keep), (1, Placement::Archive)] {
        let f = half_undone(restored, placement);
        let approved = f.saved().workspace;
        fake::save_workspace(&f.repo, &f.account);
        assert!(f.preview(Options::default()).is_err(), "Sorting waits");
        assert!(f.unread_with(None).is_err());
        let edited = f.saved().workspace;
        let put = |workspace| {
            let store = f.store();
            let mut saved = store.load_state().unwrap();
            saved.workspace = workspace;
            store.save_state(&mut saved).unwrap();
        };
        put(approved);
        assert!(f.close_preview().is_err(), "The Undo can continue");
        put(edited);
        assert_eq!(f.stores().len(), 1 + restored);
        close_ended_undo(&f);
    }
}

#[test]
fn a_lost_answer_is_looked_up_before_a_changed_approval_ends_the_undo() {
    let f = half_undone(0, Placement::Archive);
    f.once("seen-mode", "lost");
    assert!(f.unread_with(None).is_err());
    fake::save_workspace(&f.repo, &f.account);
    assert!(f.unread_with(None).is_err());
    assert_ne!(f.run().status, Status::Conflict);
    assert!(!f.run().closable(), "One answer is still unknown");
    f.reconcile().unwrap();
    let undo = f.summary().undo.unwrap();
    assert_eq!((undo.uncertain, undo.pending), (0, 1));
    assert_eq!(undo.skipped, [(model::Skipped::UndoUnproven, 1)].into());
    close_ended_undo(&f);
}

#[test]
fn an_undo_that_went_on_after_all_leaves_no_conflict() {
    for placement in [Placement::Keep, Placement::Archive] {
        let f = half_undone(1, placement);
        f.once("nomodseq", "");
        assert!(f.unread_with(None).is_err());
        assert_eq!(f.run().status, Status::Conflict);
        std::fs::remove_file(f.path().join("nomodseq")).unwrap();
        f.unread_with(None).unwrap();
        assert_eq!(f.summary().undo.unwrap().restored, 2);
        assert_eq!(f.run().status, Status::Complete);
        assert!(f.run().settled());
    }
}

/// The server stops keeping mod-sequences while an Undo is stopped, or
/// between a STORE of it and the look after that.
#[test]
fn an_undo_that_lost_its_mod_sequences_can_be_closed() {
    for lost in [false, true] {
        let f = half_undone(usize::from(!lost), Placement::Keep);
        if lost {
            f.once("seen-mode", "lost");
            assert!(f.unread_with(None).is_err());
        }
        f.once("nomodseq", "");
        if lost {
            f.reconcile().unwrap();
            let undo = f.summary().undo.unwrap();
            assert_eq!(undo.skipped, [(model::Skipped::UndoUnproven, 1)].into());
        }
        assert!(f.unread_with(None).is_err());
        assert_eq!(f.run().status, Status::Conflict);
        std::fs::remove_file(f.path().join("nomodseq")).unwrap();
        assert!(f.close_preview().is_err(), "The Undo can continue");
        f.once("nomodseq", "");
        close_ended_undo(&f);
    }
}

#[test]
fn a_run_that_lost_its_mod_sequences_ends_in_a_conflict() {
    for placement in [Placement::Keep, Placement::Archive] {
        let f = mailbox(true);
        let cancel = Cancellation::default();
        stop_at("read_before_look", &cancel);
        let options = f.reading(&["1001"], placement.clone());
        assert!(f.approve_until(options, false, cancel).is_err());
        AT_BOUNDARY.set(None);
        f.once("nomodseq", "");
        assert!(f.resume(false).is_err());
        assert_eq!(f.run().status, Status::Conflict);
        assert!(f.stores().is_empty());
        if placement == Placement::Keep {
            let p = f.close_preview().unwrap();
            assert_eq!(p.reason, CloseReason::NothingToUndo);
            f.close(&p.receipt).unwrap();
        } else {
            f.undo().unwrap();
        }
    }
}

#[test]
fn marks_without_mod_sequences_after_the_store_have_no_proof_for_undo() {
    let f = mailbox(true);
    let file = f.path().join("nomodseq");
    let hook = move || std::fs::write(&file, "").unwrap();
    AT_BOUNDARY.set(Some(("read_answered".into(), Box::new(hook))));
    f.mark(&["1001"], Placement::Keep);
    AT_BOUNDARY.set(None);
    assert!(f.is_read("1001"));
    assert_eq!((f.summary().marked, f.summary().undoable), (1, 0));

    let f = mailbox(true);
    f.mark(&["1001"], Placement::Keep);
    f.once("nomodseq", "");
    let p = f.unread_preview().unwrap();
    assert!(p.batches.is_empty());
    assert_eq!(p.skipped, [(model::Skipped::Unproven, 1)].into());
}

/// The same for the answer to a move and to the marks themselves.
#[test]
fn a_changed_approval_never_keeps_a_lost_answer_from_being_looked_up() {
    for (file, placement) in [
        ("gmail-mode", Placement::Trash),
        ("seen-mode", Placement::Keep),
    ] {
        let f = mailbox(true);
        let marks = placement == Placement::Keep;
        let mut options = f.cleanup(&["1001"], placement);
        if let Intent::CleanUpList(cleanup) = &mut options.intent {
            cleanup.mark_read = marks;
        }
        f.once(file, "lost");
        assert!(f.approve(options, false).is_err());
        f.mode("");
        assert_eq!(f.run().status, Status::Uncertain);
        fake::save_workspace(&f.repo, &f.account);
        f.reconcile().unwrap();
        if f.run().status == Status::Conflict {
            close_ended_undo(&f);
        }
        assert!(f.run().settled());
        assert_eq!(f.stores().len() + f.wires().len(), 1);
    }
}

#[test]
fn without_mod_sequences_the_user_confirms_that_undo_is_impossible() {
    let f = mailbox(false);
    let options = f.reading(&["1001"], Placement::Archive);
    let p = f.preview(options.clone()).unwrap();
    assert!(!p.operation.read.unwrap().conditional);
    assert!(f.approve(options.clone(), false).is_err());
    assert!(f.wires().is_empty() && f.stores().is_empty());
    f.approve(options, true).unwrap();
    assert_eq!(f.stores(), ["UID STORE 4 +FLAGS (\\Seen)"]);
    assert!(f.is_read("1001"));
    assert!(!f.summary().undo_possible);
    assert!(f.unread_preview().is_err());
    f.undo().unwrap();
    assert!(f.labels("1001").1.contains("\\Inbox"));

    let f = mailbox(true);
    let options = f.reading(&["1001"], Placement::Archive);
    assert!(f.approve(options, true).is_err(), "Undo is possible here");
}

#[test]
fn trash_and_its_undo_move_only_the_run_s_own_messages() {
    let f = mailbox(true);
    f.other("label:1002:Später");
    f.refresh();
    let before = f.labels("1002");
    f.confirm(f.cleanup(&UNREAD, Placement::Trash), |_| Ok(()))
        .unwrap();
    assert_eq!(f.run().status, Status::Complete);
    assert_eq!(f.wires(), ["UID MOVE 4,8,19 \"[Gmail]/Trash\""]);
    assert_eq!(f.trashed(), set(&["1001", "1002", "1003", "2002"]));
    assert!(f.stores().is_empty(), "Trash keeps the read state");

    f.other("restore:1001");
    f.other("delete:1003");
    let p = f.undo_preview().unwrap();
    assert_eq!(p.skipped, [(Skipped::LeftTrash, 2)].into());
    assert_eq!(p.messages.len(), 1);
    f.undo().unwrap();
    assert_eq!(f.run().status, Status::Undone);
    assert_eq!(f.wires()[1], "UID MOVE 3 \"INBOX\"");
    let after = f.labels("1002");
    assert_eq!((after.1, after.2), (before.1, before.2));
    assert_eq!(f.trashed(), set(&["2002"]));
}

/// The user takes a label off while the message is in Trash.
#[test]
fn undo_of_trash_reports_a_label_that_did_not_come_back() {
    for removed in [false, true] {
        let f = mailbox(true);
        f.other("label:1002:Später");
        f.refresh();
        f.confirm(f.cleanup(&["1002"], Placement::Trash), |_| Ok(()))
            .unwrap();
        if removed {
            f.other("unlabel:1002:Später");
        }
        let undone = f.undo().is_ok();
        let expected = if removed {
            (false, Status::Conflict)
        } else {
            (true, Status::Undone)
        };
        assert_eq!((undone, f.run().status), expected);
        assert!(f.labels("1002").1.contains("\\Inbox"));
        assert_eq!(f.labels("1002").1.contains("Später"), !removed);
    }
}

#[test]
fn undo_of_trash_restores_the_labels_the_user_saw() {
    let trashed = || {
        let f = mailbox(true);
        f.confirm(f.cleanup(&["1002"], Placement::Trash), |_| Ok(()))
            .unwrap();
        f.other("label:1002:Später");
        f
    };
    // The server loses the label that was added in Trash.
    let f = trashed();
    f.once("gmail-race", "moved:unlabel");
    assert!(f.undo().is_err());
    assert_eq!(f.run().status, Status::Conflict);

    // Another client adds a label after the preview.
    let f = trashed();
    let p = f.undo_preview().unwrap();
    let store = f.store();
    let mut saved = store.load_state().unwrap();
    let late = |_: &AccountState| {
        fake::other_client(&f.repo, &f.account.id, f.path(), "label:1002:Neu");
        Ok(())
    };
    let cancel = Cancellation::default();
    let undone = (f.repo).gmail_undo(
        &f.account, &store, &mut saved, &p.run, &p.receipt, cancel, late,
    );
    drop(store);
    assert!(undone.is_err());
    assert_eq!(f.wires().len(), 1);
    assert!(f.trashed().contains("1002"));
    assert!(f.run().closable());
}

/// Another client trashes a message right before the MOVE reaches it.
#[test]
fn undo_of_trash_leaves_a_message_that_someone_else_trashed() {
    use crate::backlog::retention::WINDOW_SECS;
    let mut f = mailbox(true);
    f.once("gmail-race", "move:trash");
    assert!(
        f.confirm(f.cleanup(&["1001", "1002"], Placement::Trash), |_| Ok(()))
            .is_err()
    );
    assert_eq!(f.run().status, Status::Conflict);
    assert_eq!(f.trashed(), set(&["1001", "1002", "2002"]));
    let p = f.undo_preview().unwrap();
    assert_eq!(p.skipped, [(Skipped::Unproven, 1)].into());
    assert_eq!(p.messages.len(), 1);
    f.undo().unwrap();
    assert_eq!(f.trashed(), set(&["1001", "2002"]));

    // The summary after the Undo window counts the one message, not batches.
    let ended = f.run().completed_at.unwrap();
    let later = std::sync::atomic::AtomicU64::new(ended + WINDOW_SECS);
    f.repo.clock = Some(std::sync::Arc::new(later));
    let store = f.store();
    let mut saved = store.load_state().unwrap();
    f.repo.retain_backlog(&store, &mut saved).unwrap();
    drop(store);
    let journal = f.saved().gmail_backlog;
    assert!(journal.runs.is_empty());
    let summary = &journal.summaries[0];
    assert_eq!((summary.applied, summary.restored), (1, 1));
    f.refresh();
    f.confirm(f.cleanup(&["1002"], Placement::Archive), |_| Ok(()))
        .unwrap();
    assert_eq!(f.run().status, Status::Complete);
}

#[test]
fn a_lost_answer_to_trash_is_never_sent_again() {
    let f = mailbox(true);
    f.mode("lost");
    let trash = f.cleanup(&["1001"], Placement::Trash);
    assert!(f.confirm(trash, |_| Ok(())).is_err());
    f.mode("");
    assert_eq!(f.run().status, Status::Uncertain);
    assert!(f.resume(false).is_err());
    let _ = f.reconcile();
    assert!(f.resume(false).is_err());
    assert_eq!(f.run().status, Status::Conflict);
    assert!(f.run().closable());
    let p = f.undo_preview().unwrap();
    assert_eq!(p.skipped, [(Skipped::Unproven, 1)].into());
    assert!(f.undo().is_err(), "Undo needs proof of its own move");
    assert_eq!(f.wires().len(), 1);
    assert!(f.trashed().contains("1001"));
}

/// Gmail counts from the move, however long the run paused afterwards.
#[test]
fn undo_of_trash_closes_thirty_days_after_the_move() {
    const DAY: u64 = 24 * 60 * 60;
    let mut f = mailbox(true);
    let clock = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(1_000 * DAY));
    f.repo.clock = Some(clock.clone());
    f.confirm(f.cleanup(&["1001"], Placement::Trash), |_| Ok(()))
        .unwrap();
    let mut saved = f.saved();
    saved.gmail_backlog.runs[0].completed_at = Some(1_007 * DAY);
    f.store().save_state(&mut saved).unwrap();
    for (day, open) in [(1_029, true), (1_030, false)] {
        clock.store(day * DAY, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(f.undo_preview().is_ok(), open, "day {day}");
        let mut stopped = f.run();
        stopped.completed_at = None;
        assert_eq!(stopped.deadline(day * DAY).undo_open, open, "day {day}");
    }
}

#[test]
fn trash_is_refused_with_another_action_or_without_move() {
    let f = mailbox(true);
    assert!(f.preview(f.reading(&["1001"], Placement::Trash)).is_err());
    let trash = f.cleanup(&["1001"], Placement::Trash);
    f.other("no_move");
    assert!(f.preview(trash).is_err());
    assert!(f.wires().is_empty());
}
