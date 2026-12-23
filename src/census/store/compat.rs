use super::{AccountState, SCHEMA, patch};
use crate::{census::CensusError, rules::config::Condition};
use std::collections::BTreeMap;

/// Validates and deserializes a stored census snapshot against its schema version
/// with at most one generic JSON tree parse.
pub(super) fn load_snapshot(version: u32, snapshot: &str) -> Result<AccountState, CensusError> {
    if !(1..=SCHEMA).contains(&version) {
        return Err(CensusError::UnsupportedVersion);
    }
    let raw = if version < 31 || version == 1 {
        let value: serde_json::Value =
            serde_json::from_str(snapshot).map_err(|_| CensusError::Storage)?;
        validate_snapshot_json(version, &value)?;
        Some(value)
    } else {
        None
    };

    let state: AccountState = if version == 1 {
        let legacy = raw.expect("version 1 parsed raw json");
        if legacy.get("folder_provisioning").is_some()
            || legacy.get("synthetic_folders").is_some()
            || legacy.get("sieve").is_some()
            || legacy.get("sieve_transactions").is_some()
            || legacy.get("synthetic_sieve").is_some()
        {
            return Err(CensusError::UnsupportedVersion);
        }
        AccountState::new(serde_json::from_value(legacy).map_err(|_| CensusError::Storage)?)
    } else if let Some(raw) = raw {
        serde_json::from_value(raw).map_err(|_| CensusError::Storage)?
    } else {
        serde_json::from_str(snapshot).map_err(|_| CensusError::Storage)?
    };

    validate_pre_frame_state(version, &state)?;
    Ok(state)
}

fn validate_snapshot_json(version: u32, raw: &serde_json::Value) -> Result<(), CensusError> {
    if version < 31
        && raw
            .get("deployment_artifacts")
            .is_some_and(crate::census::deployment::has_observation)
    {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 30 && raw.get("deployment_artifacts").is_some() {
        return Err(CensusError::UnsupportedVersion);
    }
    validate_patched_value(version, raw)?;
    if version < 15 && protocol_fields(raw) {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 18 && label_fields(raw) {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 19
        && (retained_backlog_v19(raw.get("protocol_backlog"))
            || retained_backlog_v19(raw.get("gmail_backlog")))
    {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 14 && has_delivery_semantics(raw) {
        return Err(CensusError::UnsupportedVersion);
    }
    Ok(())
}

fn validate_pre_frame_state(version: u32, state: &AccountState) -> Result<(), CensusError> {
    if version < 16
        && (state.sieve_placement.is_some()
            || state.sieve_transactions.history.iter().any(|t| {
                t.composition.is_some()
                    || t.steps
                        .iter()
                        .any(|s| s.effect == crate::census::sieve_transaction::Effect::UploadOwned)
            }))
    {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 17
        && state.sieve_transactions.history.iter().any(|t| {
            t.composition.as_ref().is_some_and(|c| {
                c.semantics != crate::rules::composition::LEGACY_SEMANTICS
                    || c.precedence.as_ref().is_some_and(|p| p.copies.is_some())
            })
        })
    {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 13 && state.exports.iter().any(|e| e.context_binding.is_some()) {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 12
        && (state.folder_provisioning != Default::default() || state.synthetic_folders.is_some())
    {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 32 && state.sieve_transactions.history.len() > 4 {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 11
        && (state.sieve_transactions != Default::default()
            || state.synthetic_sieve.is_some()
            || state.sieve.invalidated_by_write.is_some())
    {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 10 && state.sieve != Default::default() {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 9 && !state.proposals.history.is_empty() {
        return Err(CensusError::UnsupportedVersion);
    }
    Ok(())
}

/// Validates a frame's revision sequence and schema compatibility in a single JSON conversion.
pub(super) fn validate_frame(
    version: u32,
    revision: u64,
    expected_revision: Option<u64>,
    fields: &BTreeMap<String, patch::Patch>,
) -> Result<(), CensusError> {
    if version < 31 {
        if let Some(patch) = fields.get("deployment_artifacts") {
            let Ok(value) = serde_json::to_value(patch) else {
                return Err(CensusError::UnsupportedVersion);
            };
            if crate::census::deployment::has_observation(&value) || version < 30 {
                return Err(CensusError::UnsupportedVersion);
            }
        }
    }
    if Some(revision) != expected_revision {
        return Err(CensusError::Storage);
    }
    if version < 29 {
        let value = serde_json::to_value(fields).map_err(|_| CensusError::Storage)?;
        validate_patched_value(version, &value)?;
    }
    Ok(())
}

pub(super) fn validate_patched_value(
    version: u32,
    value: &serde_json::Value,
) -> Result<(), CensusError> {
    if version < 29 && dependent_approval_fields(value) {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 28 && after_clear_fields(value) {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 27 && compensation_fields(value) {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 26 && copy_fields(value) {
        return Err(CensusError::UnsupportedVersion);
    }
    Ok(())
}

pub(super) fn validate_post_frame_state(
    version: u32,
    state: &AccountState,
) -> Result<(), CensusError> {
    if version < 22 && uses_send_adapters(state) {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 23 && uses_resolutions(state) {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 24 && uses_sender_sets(state) {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 25 && uses_archive(state) {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 35 && uses_list_cleanup(state) {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 36 && uses_cleared_choices(state) {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 37 && !state.setup.is_empty() {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 38 && uses_read_state(state) {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 39 && uses_aliases(state) {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 40 && uses_filing(state) {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 34 && !(state.unsubscribe.actions.is_empty() && state.unsubscribe.later.is_empty())
    {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 33 && !state.proposals.agent_rejections.is_empty() {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 21
        && (!state.label_provisioning.is_empty()
            || state
                .protocol_backlog
                .runs
                .iter()
                .any(|r| r.closed.is_some())
            || state.gmail_backlog.runs.iter().any(|r| r.closed.is_some()))
    {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 20
        && state
            .census
            .folders
            .values()
            .any(|f| f.highestmodseq.is_some())
    {
        return Err(CensusError::UnsupportedVersion);
    }
    if version < 19
        && (!state.protocol_backlog.summaries.is_empty()
            || !state.gmail_backlog.summaries.is_empty()
            || state
                .protocol_backlog
                .runs
                .iter()
                .any(|r| r.completed_at.is_some())
            || state
                .gmail_backlog
                .runs
                .iter()
                .any(|r| r.completed_at.is_some()))
    {
        return Err(CensusError::UnsupportedVersion);
    }
    Ok(())
}

fn retained_backlog_v19(journal: Option<&serde_json::Value>) -> bool {
    journal.is_some_and(|j| {
        j.get("summaries")
            .is_some_and(|s| s.as_array().is_none_or(|a| !a.is_empty()))
            || j.get("runs")
                .and_then(|r| r.as_array())
                .is_some_and(|runs| runs.iter().any(|r| r.get("completed_at").is_some()))
    })
}

fn protocol_fields(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Object(o) => o.iter().any(|(k, v)| {
            if k == "protocol_backlog" {
                v.as_object().is_none_or(|o| o.len() != 1)
                    || v.get("runs")
                        .is_none_or(|r| r.as_array().is_none_or(|a| !a.is_empty()))
            } else {
                k == "execution_proof"
                    || k == "move_evidence"
                    || k == "semantics" && v.as_str() == Some("imap-move-mapping-readback/v1")
                    || protocol_fields(v)
            }
        }),
        serde_json::Value::Array(a) => a.iter().any(protocol_fields),
        _ => false,
    }
}

fn label_fields(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Object(o) => o.iter().any(|(k, v)| {
            k == "gmail_backlog"
                || k == "semantics" && v.as_str() == Some(crate::backlog::gmail_journal::SEMANTICS)
                || label_fields(v)
        }),
        serde_json::Value::Array(a) => a.iter().any(label_fields),
        _ => false,
    }
}

/// Whether `state` holds anything only schema 22 can express.
fn uses_send_adapters(state: &AccountState) -> bool {
    use crate::{invoice, unsubscribe};
    state.invoices.sources.values().any(|s| s.acquired)
        || state.invoices.sends.iter().any(|s| {
            s.smtp.is_some()
                || matches!(
                    s.status,
                    invoice::Status::NotSent | invoice::Status::HandedOff
                )
                || matches!(
                    s.plan.mode,
                    invoice::SendMode::Smtp | invoice::SendMode::MailAppHandoff
                )
        })
        || state.unsubscribe.history.iter().any(|e| {
            e.smtp.is_some()
                || matches!(
                    e.status,
                    unsubscribe::Status::NotSent
                        | unsubscribe::Status::Submitted
                        | unsubscribe::Status::HandedOff
                )
        })
}

/// Whether `state` holds anything only schema 23 can express.
fn uses_resolutions(state: &AccountState) -> bool {
    state.invoices.sends.iter().any(|s| s.resolved.is_some())
        || state
            .unsubscribe
            .history
            .iter()
            .any(|e| e.resolved.is_some())
}

/// Whether `state` holds a cleared **Keep** or a dismissed action, which
/// only schema 36 can express.
fn uses_cleared_choices(state: &AccountState) -> bool {
    use crate::unsubscribe::events::Step;
    let actions = state.unsubscribe.actions.iter().map(|a| &a.events);
    actions
        .chain(state.unsubscribe.later.values())
        .flatten()
        .any(|e| matches!(e.step, Step::KeepCleared { .. } | Step::Dismissed))
}

fn uses_filing(state: &AccountState) -> bool {
    use crate::{census::sieve_transaction::Purpose, unsubscribe::events::Step};
    let unsubscribe = &state.unsubscribe;
    let events = (unsubscribe.actions.iter().map(|a| &a.events)).chain(unsubscribe.later.values());
    !unsubscribe.filings.is_empty()
        || unsubscribe.actions.iter().any(|a| a.filing().is_some())
        || (events.flatten()).any(|e| matches!(e.step, Step::Filing { .. }))
        || (state.sieve_transactions.history.iter())
            .any(|t| (t.composition.as_ref()).is_some_and(|c| c.purpose == Purpose::Filing))
}

fn dependent_approval_fields(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| key == "after_clear_approvals" || dependent_approval_fields(value)),
        serde_json::Value::Array(items) => items.iter().any(dependent_approval_fields),
        _ => false,
    }
}

fn after_clear_fields(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| key == "after_clear" || after_clear_fields(value)),
        serde_json::Value::Array(items) => items.iter().any(after_clear_fields),
        _ => false,
    }
}

fn compensation_fields(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(fields) => fields.iter().any(|(key, value)| {
            key == "compensation"
                || key == "semantics" && value.as_str() == Some("imap-copy-compensation/v1")
                || key == "copies_removed" && value.as_u64() != Some(0)
                || compensation_fields(value)
        }),
        serde_json::Value::Array(items) => items.iter().any(compensation_fields),
        _ => false,
    }
}

pub(super) fn copy_fields(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(fields) => fields.iter().any(|(key, value)| {
            key == "semantics" && value.as_str() == Some(crate::backlog::protocol::COPY_SEMANTICS)
                || key == "kind" && value.as_str() == Some("copy_uid_expunge")
                || copy_fields(value)
        }),
        serde_json::Value::Array(items) => items.iter().any(copy_fields),
        _ => false,
    }
}

fn backlog_plans(state: &AccountState) -> impl Iterator<Item = &crate::backlog::Plan> {
    state
        .backlog
        .iter()
        .map(|r| &r.plan)
        .chain(state.protocol_backlog.runs.iter().map(|r| &r.plan.filing))
        .chain(state.gmail_backlog.runs.iter().map(|r| &r.plan.filing))
}

fn uses_archive(state: &AccountState) -> bool {
    backlog_plans(state).any(|p| p.options.intent == crate::backlog::Intent::ArchiveUnmatched)
}

fn uses_list_cleanup(state: &AccountState) -> bool {
    backlog_plans(state).any(|p| p.options.intent.cleanup().is_some() || !p.set_aside.is_empty())
        || state.backlog.iter().any(|r| r.completed_at.is_some())
        || (state.gmail_backlog.runs.iter()).any(|r| r.undo_started_at.is_some())
}

/// Older versions know neither the read state part nor Gmail's Trash steps.
fn uses_read_state(state: &AccountState) -> bool {
    use crate::{acquisition::Provider, backlog::list_cleanup::Placement};
    backlog_plans(state).any(|p| {
        p.options.intent.cleanup().is_some_and(|c| {
            c.mark_read
                || c.placement == Placement::Keep
                || (c.placement == Placement::Trash && p.provider == Provider::Gmail)
        })
    }) || state.backlog.iter().any(|r| r.read.is_some())
        || (state.protocol_backlog.runs.iter()).any(|r| r.read.is_some())
        || (state.gmail_backlog.runs.iter()).any(|r| r.read.is_some())
}
/// Whether an action or a filing rule names what an alias relays.
fn uses_aliases(state: &AccountState) -> bool {
    let original = |c: &Condition| {
        matches!(
            c,
            Condition::OriginalListIdExact { .. }
                | Condition::OriginalListIdAbsent
                | Condition::RelayedToAddress { .. }
        )
    };
    let mut mutes = state.unsubscribe.mutes.values();
    (state.unsubscribe.actions.iter()).any(|a| {
        a.shared.is_some()
            || a.relayed.is_some()
            || a.reaches.is_some()
            || !a.lifted_keeps.is_empty()
    }) || mutes.any(|m| m.rule.when.iter().any(original))
        || artifacts_use(state, original)
}
pub(super) fn uses_sender_sets(state: &AccountState) -> bool {
    artifacts_use(state, |c| matches!(c, Condition::SenderSet { .. }))
}
fn artifacts_use(state: &AccountState, which: impl Fn(&Condition) -> bool) -> bool {
    use crate::rules::program::EffectiveDefinition;
    state
        .exports
        .iter()
        .map(|e| &e.artifact)
        .chain(state.backlog.iter().map(|r| &r.plan.artifact))
        .chain(
            state
                .protocol_backlog
                .runs
                .iter()
                .map(|r| &r.plan.filing.artifact),
        )
        .chain(
            state
                .gmail_backlog
                .runs
                .iter()
                .map(|r| &r.plan.filing.artifact),
        )
        .any(|artifact| {
            artifact.effective().iter().any(|effective| {
                matches!(&effective.definition, EffectiveDefinition::Filing { rule }
                    if rule.when.iter().any(&which))
            })
        })
}

fn has_delivery_semantics(value: &serde_json::Value) -> bool {
    fn workspace_has_tags(value: &serde_json::Value) -> bool {
        value
            .pointer("/input/documents/override_yaml")
            .and_then(serde_json::Value::as_str)
            .and_then(|text| serde_yaml_ng::from_str::<serde_json::Value>(text).ok())
            .and_then(|doc| doc.get("delivery_tags").cloned())
            .is_some_and(|tags| tags.as_array().is_none_or(|tags| !tags.is_empty()))
    }
    fn artifact_has_delivery(value: &serde_json::Value) -> bool {
        value
            .pointer("/context/recipient_evidence/synthetic_envelope")
            .is_some()
            || value
                .get("effective")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .any(|rule| {
                    rule.pointer("/definition/kind")
                        .is_some_and(|kind| kind == "delivery_tag")
                })
    }
    let census = value.get("census").unwrap_or(value);
    let messages = census
        .get("folders")
        .and_then(serde_json::Value::as_object)
        .into_iter()
        .flat_map(|f| f.values())
        .filter_map(|f| f.get("messages").and_then(serde_json::Value::as_object))
        .flat_map(|m| m.values());
    if messages.into_iter().any(|m| m.get("delivery").is_some()) {
        return true;
    }
    if value.get("workspace").is_some_and(workspace_has_tags) {
        return true;
    }
    value
        .get("exports")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .any(|export| {
            export.get("artifact").is_some_and(artifact_has_delivery)
                || export.get("workspace").is_some_and(workspace_has_tags)
        })
        || value
            .get("backlog")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .any(|run| {
                run.pointer("/plan/artifact")
                    .is_some_and(artifact_has_delivery)
            })
}
