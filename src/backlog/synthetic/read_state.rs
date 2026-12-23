//! The read state part of a run on the invented mailbox. Only Mailroom
//! changes that mailbox, so equal flags show that nobody edited them later.

use super::super::{
    AccountState, CensusKeys, EncryptedStore, Identity, Known, Observation, Outcome, Run, Status,
    list_cleanup,
    read_state::{Skipped, Summary, UndoPreview, UndoSummary, is_read},
    retention, run_index, save,
};
use super::SyntheticMailbox;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use subtle::ConstantTimeEq;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Pending,
    AlreadyRead,
    Done,
    Changed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Taken {
    Intent,
    Restored,
    Left { reason: Skipped },
}
/// Since schema 38.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marking {
    pub undo_possible: bool,
    /// One for each change of the plan.
    pub marks: Vec<Mark>,
    /// By the index of the change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo: Option<BTreeMap<usize, Taken>>,
}
impl Marking {
    pub fn new(undo_possible: bool, count: usize) -> Self {
        Self {
            undo_possible,
            marks: vec![Mark::Pending; count],
            undo: None,
        }
    }
    pub fn undoing(&self) -> bool {
        self.undo
            .iter()
            .any(|u| u.values().any(|t| *t == Taken::Intent))
    }
}

impl SyntheticMailbox {
    /// Whether the message still had `flags` and now has the read state.
    pub fn set_read(
        &mut self,
        key: &str,
        at: &Identity,
        flags: &BTreeSet<String>,
        read: bool,
    ) -> Result<bool, String> {
        if self.state.synthetic_effects.contains_key(key) {
            return Ok(true);
        }
        self.backoff()?;
        if self.flags(at) != Some(flags) {
            return Ok(false);
        }
        let folder = self.state.census.folders.get_mut(&at.folder);
        let Some(m) = folder.and_then(|f| f.messages.get_mut(&at.uid)) else {
            return Ok(false);
        };
        m.flags = reached(flags, read);
        let sign = if read { '+' } else { '-' };
        let observation = Observation {
            destination: at.clone(),
            commands: vec![format!("UID STORE {} {sign}FLAGS (\\Seen)", at.uid)],
        };
        self.state.synthetic_effects.insert(key.into(), observation);
        self.persist()?;
        Ok(true)
    }
    fn flags(&self, at: &Identity) -> Option<&BTreeSet<String>> {
        let census = &self.state.census;
        at.matches(census)
            .then(|| &census.folders[&at.folder].messages[&at.uid].flags)
    }
}
fn reached(flags: &BTreeSet<String>, read: bool) -> BTreeSet<String> {
    let mut flags = flags.clone();
    flags.retain(|f| !f.eq_ignore_ascii_case("\\Seen"));
    if read {
        flags.insert("\\Seen".into());
    }
    flags
}

impl Run {
    /// Marks the message of change `i` where its filing left it.
    pub(crate) fn mark(
        &mut self,
        mailbox: &mut SyntheticMailbox,
        i: usize,
        at: &Identity,
    ) -> Result<(), String> {
        let Some(marking) = &mut self.read else {
            return Ok(());
        };
        let flags = &self.plan.changes[i].flags;
        marking.marks[i] = if is_read(flags) {
            Mark::AlreadyRead
        } else if mailbox.set_read(&format!("{}/{i}/read", self.id), at, flags, true)? {
            Mark::Done
        } else {
            Mark::Changed
        };
        Ok(())
    }
    pub(crate) fn read_summary(&self) -> Option<Summary> {
        let marking = self.read.as_ref()?;
        let count = |mark| marking.marks.iter().filter(|m| **m == mark).count();
        let marked = count(Mark::Done);
        let undo = marking.undo.as_ref().map(|undo| {
            let mut u = UndoSummary::default();
            for taken in undo.values() {
                match taken {
                    Taken::Intent => u.pending += 1,
                    Taken::Restored => u.restored += 1,
                    Taken::Left { reason } => *u.skipped.entry(*reason).or_default() += 1,
                }
            }
            u
        });
        Some(Summary {
            undo_possible: marking.undo_possible,
            marked,
            already_read: count(Mark::AlreadyRead),
            changed: count(Mark::Changed),
            pending: count(Mark::Pending),
            undoable: if marking.undo_possible { marked } else { 0 },
            undo,
            ..Default::default()
        })
    }
}

/// What Undo would do to each message the run marked.
fn review(
    state: &AccountState,
    mailbox: &SyntheticMailbox,
    id: &str,
) -> Result<BTreeMap<usize, Taken>, String> {
    let run = &state.backlog[run_index(state, id)?];
    let marking = run.read.as_ref().ok_or("The run marked nothing as read")?;
    if !marking.undo_possible
        || marking.undo.is_some()
        || run.undo_requested
        || run.status != Status::Completed
    {
        return Err("The read state cannot be undone".into());
    }
    if !run.deadline(retention::now()).undo_open {
        return Err("undo_expired".into());
    }
    let others = list_cleanup::unfinished_besides(state, id);
    let mut found = BTreeMap::new();
    for (i, mark) in marking.marks.iter().enumerate() {
        let (Mark::Done, Outcome::Applied { observation }) = (mark, &run.outcomes[i]) else {
            continue;
        };
        let at = &observation.destination;
        let taken = match mailbox.flags(at) {
            None => Taken::Left {
                reason: Skipped::Moved,
            },
            Some(flags) if *flags != reached(&run.plan.changes[i].flags, true) => Taken::Left {
                reason: Skipped::ChangedLater,
            },
            Some(_) if others.contains(&list_cleanup::key(at)) => Taken::Left {
                reason: Skipped::Unfinished,
            },
            Some(_) => Taken::Intent,
        };
        found.insert(i, taken);
    }
    Ok(found)
}
pub(crate) fn undo_preview(
    state: &AccountState,
    mailbox: &SyntheticMailbox,
    keys: &CensusKeys,
    id: &str,
) -> Result<UndoPreview, String> {
    let found = review(state, mailbox, id)?;
    let run = &state.backlog[run_index(state, id)?];
    let known = Known::new(&mailbox.state.census, retention::now());
    let (mut messages, mut skipped) = (vec![], BTreeMap::new());
    for (i, taken) in &found {
        let c = &run.plan.changes[*i];
        match (taken, &run.outcomes[*i]) {
            (Taken::Left { reason }, _) => *skipped.entry(*reason).or_default() += 1,
            (_, Outcome::Applied { observation }) => {
                let at = &observation.destination;
                let m = &mailbox.state.census.folders[&at.folder].messages[&at.uid];
                messages.push(known.describe(&at.message_id_hash, &m.internal_date, &c.sender));
            }
            _ => {}
        }
    }
    let receipt = keys.binding_for(
        b"mailroom/backlog-read-state-undo/v1",
        &serde_json::to_vec(&(state, mailbox.snapshot(), id, &found))
            .map_err(|_| "Cannot bind undo")?,
    );
    Ok(UndoPreview {
        run: id.into(),
        batches: vec![],
        messages,
        skipped,
        receipt,
    })
}
/// Starts the Undo with the receipt of its preview, or continues one without.
pub(crate) fn undo(
    store: &EncryptedStore,
    state: &mut AccountState,
    mailbox: &mut SyntheticMailbox,
    id: &str,
    receipt: Option<&str>,
) -> Result<(), String> {
    let ri = run_index(state, id)?;
    if let Some(receipt) = receipt {
        let p = undo_preview(state, mailbox, store.keys(), id)?;
        if p.messages.is_empty() || !bool::from(p.receipt.as_bytes().ct_eq(receipt.as_bytes())) {
            return Err("Undo preview changed; confirm a fresh preview".into());
        }
        let found = review(state, mailbox, id)?;
        if let Some(marking) = &mut state.backlog[ri].read {
            marking.undo = Some(found);
        }
        save(store, state)?;
    }
    let run = &mut state.backlog[ri];
    let marking = run.read.as_mut().and_then(|m| m.undo.as_mut());
    for (i, taken) in marking.ok_or("no_confirmed_undo")? {
        let Outcome::Applied { observation } = &run.outcomes[*i] else {
            continue;
        };
        if *taken != Taken::Intent {
            continue;
        }
        let (key, flags) = (format!("{id}/{i}/unread"), &run.plan.changes[*i].flags);
        let restored =
            mailbox.set_read(&key, &observation.destination, &reached(flags, true), false)?;
        *taken = if restored {
            Taken::Restored
        } else {
            Taken::Left {
                reason: Skipped::ChangedLater,
            }
        };
    }
    save(store, state)
}
