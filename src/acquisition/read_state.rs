//! Runs the read state part of a list cleanup, forward and as Undo, for the
//! journals of both providers.

use super::{
    AcquisitionError, Cancellation,
    folder_provisioning::transport::message_move::read_state::ReadState,
};
use crate::{
    backlog::{
        Known, Plan, gmail_journal,
        imap_move::{MailboxIdentity, Uid},
        list_cleanup,
        protocol::{self, Status},
        read_state::{
            Batch, Goal, Intent, MarksRead, Observed, Part, Reply, Skipped, Undo, UndoPreview,
            Version, is_read, keeps,
        },
    },
    census::{AccountState, EncryptedStore, folder_provisioning::Failure},
};
use std::collections::{BTreeMap, BTreeSet};

fn invalid() -> AcquisitionError {
    AcquisitionError::InvalidInput
}
fn failure<T: std::fmt::Debug>(_error: T) -> AcquisitionError {
    #[cfg(test)]
    eprintln!("read_state.failure={}", super::diagnostic_code(&_error));
    AcquisitionError::Protocol
}

/// The read state part of a new run, or None when it leaves the read state
/// alone. `conditional` asks the server only when there is something to mark.
pub(super) fn part(
    plan: &Plan,
    conditional: impl FnOnce() -> Result<bool, AcquisitionError>,
    kept: impl FnOnce(bool) -> Result<Vec<Batch>, AcquisitionError>,
) -> Result<Option<Part>, AcquisitionError> {
    if !plan.options.intent.marks_read() {
        return Ok(None);
    }
    let conditional = plan.changes.iter().all(|c| is_read(&c.flags)) || conditional()?;
    let batches = if keeps(plan) && !plan.changes.is_empty() {
        kept(conditional)?
    } else {
        vec![]
    };
    Ok(Some(Part {
        conditional,
        batches,
        undo: None,
    }))
}

/// Which run of which journal.
#[derive(Clone, Copy)]
pub(super) enum At {
    Imap(usize),
    Gmail(usize),
}
impl At {
    pub fn run(self, saved: &AccountState) -> &dyn MarksRead {
        match self {
            Self::Imap(i) => &saved.protocol_backlog.runs[i],
            Self::Gmail(i) => &saved.gmail_backlog.runs[i],
        }
    }
    fn part(self, saved: &mut AccountState) -> Option<&mut Part> {
        match self {
            Self::Imap(i) => saved.protocol_backlog.runs[i].part_mut(),
            Self::Gmail(i) => saved.gmail_backlog.runs[i].part_mut(),
        }
    }
    fn status(self, saved: &mut AccountState) -> &mut Status {
        match self {
            Self::Imap(i) => &mut saved.protocol_backlog.runs[i].status,
            Self::Gmail(i) => &mut saved.gmail_backlog.runs[i].status,
        }
    }
    fn batches(self, saved: &mut AccountState, undo: bool) -> &mut [Batch] {
        match (self.part(saved), undo) {
            (Some(part), false) => &mut part.batches,
            (Some(part), true) => part.undo.as_mut().map_or(&mut [], |u| &mut u.batches),
            (None, _) => &mut [],
        }
    }
}

/// Why the run stopped at a message whose mailbox is not the one it knows.
pub(super) enum Stop {
    Conflict,
    Error(AcquisitionError),
}
/// The result for the caller, and whether the run can never go on.
pub(super) fn ended(result: Result<(), Stop>) -> (Result<(), AcquisitionError>, bool) {
    match result {
        Ok(()) => (Ok(()), false),
        Err(Stop::Conflict) => (Err(AcquisitionError::Protocol), true),
        Err(Stop::Error(error)) => (Err(error), false),
    }
}
/// Whether the filing cannot be undone now: nothing was filed, or the read
/// state of the messages is still being changed.
pub(super) fn holds_filing(run: &dyn MarksRead) -> bool {
    keeps(run.plan())
        || run
            .part()
            .is_some_and(|p| p.uncertain() || p.undoing().is_some())
}
impl From<AcquisitionError> for Stop {
    fn from(error: AcquisitionError) -> Self {
        Self::Error(error)
    }
}
impl From<Failure> for Stop {
    fn from(error: Failure) -> Self {
        match error {
            Failure::Unstable => Self::Conflict,
            error => Self::Error(failure(error)),
        }
    }
}

/// The messages as they are now, or None when their mailbox is gone for good.
/// Any other failure may pass, so the caller can try again.
fn look(
    session: &mut ReadState<'_>,
    mailbox: &MailboxIdentity,
    uids: &BTreeSet<Uid>,
    conditional: bool,
) -> Result<Option<Observed>, Failure> {
    match session.observe(mailbox, uids, conditional) {
        Err(error @ (Failure::Unstable | Failure::No)) => {
            if session.gone(mailbox)? {
                Ok(None)
            } else {
                Err(error)
            }
        }
        found => found.map(Some),
    }
}
fn look_at(session: &mut ReadState<'_>, batch: &Batch) -> Result<Option<Observed>, Failure> {
    let intent = batch.intent();
    let uids = intent.messages.keys().copied().collect();
    look(session, &intent.mailbox, &uids, intent.conditional)
}
/// Saves in the batch what became of its messages after the STORE. Without
/// mod-sequences the look still shows the read state, only without proof.
fn look_after(session: &mut ReadState<'_>, batch: &mut Batch) -> Result<(), Stop> {
    let found = match look_at(session, batch) {
        Err(Failure::Unstable) if batch.intent().conditional => {
            let uids = batch.intent().messages.keys().copied().collect();
            look(session, &batch.intent().mailbox, &uids, false)
        }
        found => found,
    };
    match found? {
        Some(after) => batch.observe(after),
        None => batch.lose_mailbox(),
    }
    .map_err(|error| failure(error).into())
}

/// Marks what is left to mark, or continues the Undo. Every STORE is saved
/// before it is sent and none is repeated. `check` runs right before each.
#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    session: &mut ReadState<'_>,
    source: &str,
    store: &EncryptedStore,
    saved: &mut AccountState,
    at: At,
    undo: bool,
    cancel: &Cancellation,
    check: impl Fn(&AccountState) -> Result<(), AcquisitionError>,
) -> Result<(), Stop> {
    if !undo && at.run(saved).part().is_some_and(|p| p.batches.is_empty()) {
        let batches = at.run(saved).intents().into_iter().map(Batch::new);
        let batches = batches.collect::<Result<_, _>>().map_err(failure)?;
        if let Some(part) = at.part(saved) {
            part.batches = batches;
        }
    }
    let keep = |saved: &mut AccountState, n: usize, batch: &Batch, reached: &str| {
        at.batches(saved, undo)[n] = batch.clone();
        store.save_state(saved)?;
        super::gmail_backlog::boundary(reached);
        super::backlog::boundary(reached);
        Ok::<_, AcquisitionError>(())
    };
    for n in 0..at.batches(saved, undo).len() {
        let mut batch = at.batches(saved, undo)[n].clone();
        if batch.settled() {
            continue;
        }
        if batch.uncertain() {
            return Err(invalid().into());
        }
        if cancel.is_cancelled() {
            return Err(AcquisitionError::Cancelled.into());
        }
        check(saved)?;
        super::gmail_backlog::boundary("read_before_look");
        super::backlog::boundary("read_before_look");
        match look_at(session, &batch)? {
            Some(before) => batch.prepare(before),
            None => batch.lose_mailbox(),
        }
        .map_err(failure)?;
        keep(saved, n, &batch, "read_prepared")?;
        if batch.settled() {
            continue;
        }
        let (reply, sent) = session.store(source, &batch)?;
        batch.answer(reply).map_err(failure)?;
        keep(saved, n, &batch, "read_answered")?;
        sent.map_err(failure)?;
        look_after(session, &mut batch)?;
        keep(saved, n, &batch, "read_observed")?;
    }
    Ok(())
}

/// Looks once at the messages of every STORE whose result is unknown.
pub(super) fn reconcile(
    session: &mut ReadState<'_>,
    saved: &mut AccountState,
    at: At,
) -> Result<(), Stop> {
    for undo in [false, true] {
        for batch in at.batches(saved, undo) {
            if !batch.uncertain() {
                continue;
            }
            if !batch.answered() {
                batch.answer(Reply::Lost).map_err(failure)?;
            }
            look_after(session, batch)?;
        }
    }
    Ok(())
}

/// Leaves a run whose approval no longer holds in conflict once nothing is
/// uncertain and something is left to do, so the user can close it.
pub(super) fn expire(saved: &mut AccountState, at: At) {
    let part = at.run(saved).part();
    let undoing = part.is_some_and(|p| p.undoing().is_some());
    if part.is_some_and(Part::uncertain) {
        return;
    }
    let status = at.status(saved);
    if undoing || *status == Status::Stopped {
        *status = Status::Conflict;
    }
}

/// Ends an Undo run. One that can never go on leaves the run in conflict, and
/// one that is done takes back a conflict that only the read state had.
pub(super) fn end_undo(
    result: Result<(), Stop>,
    store: &EncryptedStore,
    saved: &mut AccountState,
    at: At,
    now: u64,
) -> Result<(), AcquisitionError> {
    let (result, changed) = ended(result);
    if changed {
        expire(saved, at);
        store.save_state(saved)?;
    } else if result.is_ok() && *at.status(saved) == Status::Conflict {
        match at {
            At::Imap(i) => {
                let run = &mut saved.protocol_backlog.runs[i];
                run.status = protocol::outcome(run, false);
                run.stamp(now);
            }
            At::Gmail(i) => {
                let run = &mut saved.gmail_backlog.runs[i];
                run.status = gmail_journal::outcome(run, false);
                run.stamp(now);
            }
        }
        store.save_state(saved)?;
    }
    result
}
/// Whether an unfinished Undo cannot go on because a mailbox it still has to
/// change no longer keeps mod-sequences.
pub(super) fn undo_stuck(
    session: &mut ReadState<'_>,
    run: &dyn MarksRead,
) -> Result<bool, AcquisitionError> {
    let Some(undo) = run.part().and_then(Part::undoing) else {
        return Ok(false);
    };
    let open = undo.batches.iter().filter(|b| !b.settled());
    let mut mailboxes: Vec<_> = open.map(|b| b.intent().mailbox.clone()).collect();
    mailboxes.dedup();
    Ok(!session.conditional(&mailboxes).map_err(failure)?)
}

/// The messages whose read state only this run changed since it marked them.
pub(super) fn undo_preview(
    session: &mut ReadState<'_>,
    store: &EncryptedStore,
    saved: &AccountState,
    at: At,
    id: &str,
    now: u64,
) -> Result<UndoPreview, AcquisitionError> {
    let run = at.run(saved);
    if !run.read_undoable() {
        return Err(invalid());
    }
    let planned: BTreeMap<_, _> = run
        .plan()
        .changes
        .iter()
        .map(|c| (c.source.message_id_hash.as_str(), c))
        .collect();
    let others = list_cleanup::unfinished_besides(saved, id);
    let claimed = |mailbox: &MailboxIdentity, uid: &Uid, version: &Version| {
        let gmail_id = version.gmail.as_ref().map(|g| g.id.as_str().to_owned());
        others.contains(&list_cleanup::message_id(
            &mailbox.name.decoded,
            mailbox.uidvalidity.get(),
            uid.get(),
            &gmail_id,
        ))
    };
    let known = Known::new(&saved.census, now);
    let (mut batches, mut messages) = (vec![], vec![]);
    let mut skipped = BTreeMap::new();
    let mut skip = |reason: Skipped, count: usize| {
        if count > 0 {
            *skipped.entry(reason).or_default() += count;
        }
    };
    if let Some(s) = run.read_summary() {
        skip(Skipped::Unproven, s.marked + s.unproven - s.undoable);
    }
    for (mailbox, marked) in run.proven() {
        let uids: BTreeSet<_> = marked.keys().copied().collect();
        let now = match look(session, &mailbox, &uids, true) {
            Ok(Some(now)) => now,
            Ok(None) => {
                skip(Skipped::Moved, marked.len());
                continue;
            }
            Err(Failure::Unstable) => {
                skip(Skipped::Unproven, marked.len());
                continue;
            }
            Err(error) => return Err(failure(error)),
        };
        let mut unchanged = BTreeMap::new();
        for (uid, version) in marked {
            let hash = &version.metadata.message_id_hash;
            match now.messages.get(&uid) {
                None => skip(Skipped::Moved, 1),
                Some(found) if *found != version => skip(Skipped::ChangedLater, 1),
                Some(_) if claimed(&mailbox, &uid, &version) => skip(Skipped::Unfinished, 1),
                Some(_) => {
                    let sender = planned.get(hash.as_str()).map_or("", |c| &c.sender);
                    messages.push(known.describe(hash, &version.metadata.internal_date, sender));
                    unchanged.insert(uid, version);
                }
            }
        }
        if !unchanged.is_empty() {
            let intent = Intent {
                goal: Goal::Unread,
                conditional: true,
                mailbox,
                messages: unchanged,
            };
            batches.push(Batch::new(intent).map_err(failure)?);
        }
    }
    let receipt = store.keys().binding_for(
        b"mailroom/read-state-undo/v1",
        &crate::census::binding::bound(|| serde_json::to_vec(&(saved, id, &batches, &skipped)))
            .map_err(failure)?,
    );
    Ok(UndoPreview {
        run: id.into(),
        batches,
        messages,
        skipped,
        receipt,
    })
}

/// Saves the approved Undo. What the run had not marked yet stays as it is.
pub(super) fn begin_undo(
    store: &EncryptedStore,
    saved: &mut AccountState,
    at: At,
    preview: UndoPreview,
    receipt: &str,
    now: u64,
) -> Result<(), AcquisitionError> {
    use subtle::ConstantTimeEq;
    if preview.batches.is_empty()
        || !bool::from(preview.receipt.as_bytes().ct_eq(receipt.as_bytes()))
    {
        return Err(invalid());
    }
    at.part(saved).ok_or_else(invalid)?.undo = Some(Undo {
        receipt: preview.receipt,
        skipped: preview.skipped,
        batches: preview.batches,
    });
    match at {
        At::Imap(i) => {
            let run = &mut saved.protocol_backlog.runs[i];
            if run.status == Status::Stopped {
                run.status = Status::Complete;
                run.stop_requested = false;
            }
            run.stamp(now);
        }
        At::Gmail(i) => {
            let run = &mut saved.gmail_backlog.runs[i];
            if run.status == Status::Stopped {
                run.status = Status::Complete;
                run.stop_requested = false;
            }
            run.stamp(now);
        }
    }
    store.save_state(saved)?;
    super::gmail_backlog::boundary("read_undo_begun");
    super::backlog::boundary("read_undo_begun");
    Ok(())
}
