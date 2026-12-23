use super::*;
use crate::backlog::{
    Change, Operation, Plan,
    imap_copy::{CopyEvidence, Readback},
    read_state::keep_batches,
};

pub(super) fn prepare(
    filing: &Plan,
    topology: &Inventory,
    observed: &Census,
    profile: Profile,
    mut persistent: impl FnMut(&MoveIntent) -> Result<Readback, AcquisitionError>,
) -> Result<Vec<model::Batch>, AcquisitionError> {
    topology.validate().map_err(failure)?;
    profile
        .validate_capabilities(&topology.capabilities)
        .map_err(failure)?;
    if filing.account != observed.account.as_str() {
        return Err(invalid());
    }
    let mut grouped: BTreeMap<(String, String), BTreeMap<Uid, Metadata>> = BTreeMap::new();
    let mut members = BTreeSet::new();
    for c in filing
        .changes
        .iter()
        .filter(|c| c.operation != Operation::Keep)
    {
        let folder = observed.folders.get(&c.source.folder).ok_or_else(invalid)?;
        let m = folder.messages.get(&c.source.uid).ok_or_else(invalid)?;
        if c.operation
            != (crate::backlog::Operation::Imap {
                method: profile.method(),
            })
            || folder.uidvalidity != c.source.uidvalidity
            || m.uid != c.source.uid
            || m.flags != c.flags
            || !members.insert((c.source.folder.clone(), c.source.uid))
        {
            return Err(invalid());
        }
        grouped
            .entry((c.source.folder.clone(), c.destination.clone()))
            .or_default()
            .insert(Uid::new(m.uid).map_err(failure)?, metadata(c, m)?);
    }
    let identity = |name: &str| identity(topology, observed, name);
    let mut batches = vec![];
    for ((src, dst), messages) in grouped {
        let entries: Vec<_> = messages.into_iter().collect();
        for chunk in entries.chunks(crate::backlog::BATCH_LIMIT) {
            let intent = MoveIntent::new(
                Purpose::Filing {
                    protect_flagged: filing.options.protect_flagged,
                },
                identity(&src)?,
                identity(&dst)?,
                chunk.iter().cloned().collect(),
            )
            .map_err(failure)?;
            batches.push(match profile {
                Profile::Move => MoveEvidence::intent(intent).into(),
                Profile::Copy => {
                    let before = persistent(&intent)?;
                    model::Batch::copy(CopyEvidence::new(intent, before).map_err(failure)?)
                }
            });
            if batches.len() > model::BATCHES {
                return Err(invalid());
            }
        }
    }
    Ok(batches)
}

fn metadata(c: &Change, m: &crate::census::MessageRecord) -> Result<Metadata, AcquisitionError> {
    Ok(Metadata {
        message_id_hash: c.source.message_id_hash.clone(),
        size: u32::try_from(m.size).map_err(failure)?,
        internal_date: m.internal_date.clone(),
        flags: m.flags.clone(),
    })
}
fn identity(
    topology: &Inventory,
    observed: &Census,
    name: &str,
) -> Result<MailboxIdentity, AcquisitionError> {
    let mailbox = topology.get(name).filter(|m| m.selectable());
    let folder = observed.folders.get(name).ok_or_else(invalid)?;
    Ok(MailboxIdentity {
        name: mailbox.ok_or_else(invalid)?.name.clone(),
        uidvalidity: UidValidity::new(folder.uidvalidity).map_err(failure)?,
    })
}

/// The read state part of the run. Its messages are marked where they end up.
pub(super) fn read_part(
    filing: &Plan,
    topology: &Inventory,
    observed: &Census,
    batches: &[model::Batch],
    conditional: impl FnOnce(&[MailboxIdentity]) -> Result<bool, AcquisitionError>,
) -> Result<Option<Part>, AcquisitionError> {
    let mut places: BTreeMap<_, _> = batches
        .iter()
        .map(|b| b.command().destination())
        .map(|m| (m.name.decoded.clone(), m.clone()))
        .collect();
    if let Some(c) = filing
        .changes
        .iter()
        .find(|c| c.operation == Operation::Keep)
    {
        let inbox = identity(topology, observed, &c.source.folder)?;
        places.insert(c.source.folder.clone(), inbox);
    }
    let places: Vec<_> = places.into_values().collect();
    read_state::part(
        filing,
        || conditional(&places),
        |conditional| {
            let messages = filing.changes.iter().map(|c| {
                let folder = observed.folders.get(&c.source.folder);
                let m = folder.and_then(|f| f.messages.get(&c.source.uid));
                let uid = Uid::new(c.source.uid).map_err(failure)?;
                Ok((uid, metadata(c, m.ok_or_else(invalid)?)?.into()))
            });
            let messages = messages.collect::<Result<_, AcquisitionError>>()?;
            keep_batches(&places[0], messages, conditional).map_err(failure)
        },
    )
}

#[cfg(test)]
mod tests;
