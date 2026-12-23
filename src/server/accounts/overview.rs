use super::*;
use crate::backlog::{
    protocol::Status as BacklogStatus,
    read_state::{MarksRead, keeps},
    retention,
};

const MAX_RECENT_ACTIONS: usize = 40;

#[derive(Serialize)]
struct AccountOverviewRow {
    id: String,
    provider: Provider,
    login: String,
    connection: String,
    scan_state: ScanState,
    saved_messages: usize,
    folders: usize,
    recovery_pending: bool,
    active_undo_windows: usize,
    nearest_undo_until: Option<u64>,
    uncertain_actions: usize,
    sieve_deployed: bool,
    pending_backlog_runs: usize,
}

/// What the workbench needs to word a subscription action.
#[derive(Serialize)]
struct SubscriptionAction {
    claim: crate::unsubscribe::Claim,
    needs_attention: bool,
    /// Whether mail still arrives after the time in which it is expected.
    late_mail: bool,
    sender: String,
    /// The receiving address, when the record names it.
    recipient: Option<String>,
    /// Every account that a shared request named, also one that is gone since.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    accounts: Vec<crate::unsubscribe::AccountName>,
}

#[derive(Serialize)]
struct RecentAction {
    id: String,
    account: String,
    account_login: String,
    kind: &'static str,
    status: String,
    summary: String,
    timestamp: Option<u64>,
    undo_open: bool,
    undo_until: Option<u64>,
    page: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    subscription: Option<SubscriptionAction>,
    #[serde(skip)]
    needs_attention: bool,
    #[serde(skip)]
    history_order: usize,
}

struct BacklogRunProjection<'a> {
    id_prefix: &'static str,
    label: &'static str,
    run_id: &'a str,
    status: BacklogStatus,
    settled: bool,
    closed: bool,
    deadline: retention::Deadline,
    /// Whether the run did something that an Undo could take back.
    undoable: bool,
    message_count: usize,
}

fn enum_label<T: Serialize>(value: &T, fallback: &str) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| fallback.into())
}

fn record_backlog_run(
    account: &Account,
    run: BacklogRunProjection<'_>,
    now: u64,
    row: &mut AccountOverviewRow,
    actions: &mut Vec<RecentAction>,
) {
    let status_str = enum_label(&run.status, "unknown");
    let undo_open = matches!(
        run.status,
        BacklogStatus::Complete | BacklogStatus::Stopped | BacklogStatus::Conflict
    ) && run.deadline.undo_open
        && run.undoable
        && !run.closed;
    let undo_until = run.deadline.undo_until.filter(|_| run.undoable);
    if undo_open {
        row.active_undo_windows += 1;
        if let Some(until) = undo_until {
            row.nearest_undo_until =
                Some(row.nearest_undo_until.map_or(until, |cur| cur.min(until)));
        }
    }
    let uncertain = matches!(run.status, BacklogStatus::Uncertain);
    if uncertain {
        row.uncertain_actions += 1;
    }
    if !run.settled {
        row.pending_backlog_runs += 1;
    }
    actions.push(RecentAction {
        id: format!("{}-{}", run.id_prefix, run.run_id),
        account: account.id.as_str().to_owned(),
        account_login: account.login.clone(),
        kind: "backlog",
        status: status_str,
        summary: format!("{} backlog · {} messages", run.label, run.message_count),
        timestamp: run.deadline.completed_at.or(Some(now)),
        undo_open,
        undo_until,
        page: "backlog",
        subscription: None,
        needs_attention: uncertain || !run.settled,
        history_order: 0,
    });
}

fn record_backlog_summary(
    account: &Account,
    id_prefix: &'static str,
    label: &'static str,
    summary_id: &str,
    status: BacklogStatus,
    applied: usize,
    messages: usize,
    completed_at: u64,
    actions: &mut Vec<RecentAction>,
) {
    actions.push(RecentAction {
        id: format!("{id_prefix}-{summary_id}"),
        account: account.id.as_str().to_owned(),
        account_login: account.login.clone(),
        kind: "backlog",
        status: enum_label(&status, "complete"),
        summary: format!("{label} backlog summary · {applied}/{messages} applied"),
        timestamp: Some(completed_at),
        undo_open: false,
        undo_until: None,
        page: "backlog",
        subscription: None,
        needs_attention: false,
        history_order: 0,
    });
}

/// Orders actions so open undo windows and items needing attention always surface first,
/// and undated history (Sieve, folders, invoices) is never starved out by >40 older dated rows.
fn sort_and_cap_actions(actions: Vec<RecentAction>) -> Vec<RecentAction> {
    let mut priority = Vec::new();
    let mut dated = Vec::new();
    let mut undated = Vec::new();
    for action in actions {
        if action.undo_open || action.needs_attention {
            priority.push(action);
        } else if action.timestamp.is_some() {
            dated.push(action);
        } else {
            undated.push(action);
        }
    }
    priority.sort_by(|a, b| {
        b.undo_open
            .cmp(&a.undo_open)
            .then_with(|| b.timestamp.cmp(&a.timestamp))
            .then_with(|| b.history_order.cmp(&a.history_order))
            .then_with(|| a.id.cmp(&b.id))
    });
    dated.sort_by(|a, b| b.timestamp.cmp(&a.timestamp).then_with(|| a.id.cmp(&b.id)));
    undated.sort_by(|a, b| {
        b.history_order
            .cmp(&a.history_order)
            .then_with(|| a.id.cmp(&b.id))
    });

    if priority.len() >= MAX_RECENT_ACTIONS {
        priority.truncate(MAX_RECENT_ACTIONS);
        return priority;
    }
    let remaining = MAX_RECENT_ACTIONS - priority.len();
    // Reserve up to a third of remaining slots for recent undated actions when both pools overflow.
    let undated_budget = if dated.len() + undated.len() > remaining {
        undated.len().min((remaining / 3).max(1))
    } else {
        undated.len()
    };
    let dated_budget = remaining.saturating_sub(undated_budget);
    dated.truncate(dated_budget);
    undated.truncate(remaining.saturating_sub(dated.len()));

    let mut result = priority;
    result.extend(dated);
    result.extend(undated);
    result
}

pub(in crate::server) async fn handle(
    State(state): State<Arc<AppState>>,
    body: Result<Json<EmptyRequest>, JsonRejection>,
) -> Response {
    if let Err(error) = input(body) {
        return error;
    }
    match tokio::task::spawn_blocking(move || {
        let _operation = state.accounts.operation.lock().expect("account operation");
        let repo = state.accounts.repository()?;
        let accounts = repo.list()?;
        let now = retention::now();
        let journal = super::subscription_run::Journal::read(&repo);
        let mut rows = Vec::with_capacity(accounts.len());
        let mut actions: Vec<RecentAction> = Vec::new();
        // Old accepted requests, as positions in `actions` and `rows`.
        let mut past_grace = Vec::new();
        // The shared requests that need attention, and how many of their copies
        // the accounts count besides the first one.
        let mut shared_open = std::collections::BTreeSet::new();
        let mut repeated = 0;

        for account in accounts {
            let connection = serde_json::to_value(&account)
                .ok()
                .and_then(|v| {
                    v.get("connection")
                        .and_then(|c| c.as_str())
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| "unverified".into());
            let mut row = AccountOverviewRow {
                id: account.id.as_str().to_owned(),
                provider: account.provider,
                login: account.login.clone(),
                connection,
                scan_state: ScanState::Idle,
                saved_messages: 0,
                folders: 0,
                recovery_pending: false,
                active_undo_windows: 0,
                nearest_undo_until: None,
                uncertain_actions: 0,
                sieve_deployed: false,
                pending_backlog_runs: 0,
            };

            if let Ok(store) = repo.store(&account) {
                row.recovery_pending = store.recovery_pending();
                if let Ok(mut saved) = store.load_state() {
                    journal.complete(&account.id, &mut saved);
                    let census = &*saved.census;
                    row.scan_state = census.acquisition_state;
                    row.folders = census.folders.len();
                    row.saved_messages = census.folders.values().map(|f| f.messages.len()).sum();

                    for run in &saved.protocol_backlog.runs {
                        record_backlog_run(
                            &account,
                            BacklogRunProjection {
                                id_prefix: "imap-run",
                                label: "IMAP",
                                run_id: &run.id,
                                status: run.status,
                                settled: run.settled(),
                                closed: run.closed.is_some(),
                                deadline: run.deadline(now),
                                undoable: !keeps(&run.plan.filing) || run.read_undoable(),
                                message_count: run.plan.filing.changes.len(),
                            },
                            now,
                            &mut row,
                            &mut actions,
                        );
                    }
                    for summary in &saved.protocol_backlog.summaries {
                        record_backlog_summary(
                            &account,
                            "imap-sum",
                            "IMAP",
                            &summary.id,
                            summary.status,
                            summary.applied,
                            summary.messages,
                            summary.completed_at,
                            &mut actions,
                        );
                    }

                    for run in &saved.gmail_backlog.runs {
                        record_backlog_run(
                            &account,
                            BacklogRunProjection {
                                id_prefix: "gmail-run",
                                label: "Gmail",
                                run_id: &run.id,
                                status: run.status,
                                settled: run.settled(),
                                closed: run.closed.is_some(),
                                deadline: run.deadline(now),
                                undoable: !keeps(&run.plan.filing) || run.read_undoable(),
                                message_count: run.plan.filing.changes.len(),
                            },
                            now,
                            &mut row,
                            &mut actions,
                        );
                    }
                    for summary in &saved.gmail_backlog.summaries {
                        record_backlog_summary(
                            &account,
                            "gmail-sum",
                            "Gmail",
                            &summary.id,
                            summary.status,
                            summary.applied,
                            summary.messages,
                            summary.completed_at,
                            &mut actions,
                        );
                    }

                    // Sieve transactions (undated domain records — preserve insertion order)
                    for (idx, tx) in saved.sieve_transactions.history.iter().enumerate() {
                        let status_str = enum_label(&tx.status, "unknown");
                        if status_str == "complete" || status_str == "completed" {
                            row.sieve_deployed = true;
                        }
                        let uncertain = status_str == "uncertain";
                        if uncertain {
                            row.uncertain_actions += 1;
                        }
                        actions.push(RecentAction {
                            id: format!("sieve-{}", tx.id),
                            account: account.id.as_str().to_owned(),
                            account_login: account.login.clone(),
                            kind: "sieve",
                            status: status_str,
                            summary: format!(
                                "Sieve {} · {}",
                                if tx.compensates.is_some() {
                                    "rollback"
                                } else {
                                    "deploy"
                                },
                                tx.target
                            ),
                            timestamp: None,
                            undo_open: false,
                            undo_until: None,
                            page: "rules",
                            subscription: None,
                            needs_attention: uncertain,
                            history_order: idx,
                        });
                    }

                    // Folder / label provisioning (undated domain records)
                    for (idx, op) in saved.folder_provisioning.history.iter().enumerate() {
                        let status_str = enum_label(&op.status, "unknown");
                        let uncertain = status_str == "uncertain";
                        if uncertain {
                            row.uncertain_actions += 1;
                        }
                        actions.push(RecentAction {
                            id: format!("folder-{}", op.id),
                            account: account.id.as_str().to_owned(),
                            account_login: account.login.clone(),
                            kind: "folders",
                            status: status_str,
                            summary: format!("Folder provisioning · {} steps", op.steps.len()),
                            timestamp: None,
                            undo_open: false,
                            undo_until: None,
                            page: "rules",
                            subscription: None,
                            needs_attention: uncertain,
                            history_order: idx,
                        });
                    }

                    // Invoice sends (undated domain records)
                    for (idx, send) in saved.invoices.sends.iter().enumerate() {
                        let status_str = enum_label(&send.status, "unknown");
                        let unsettled = !send.status.settled();
                        if unsettled {
                            row.uncertain_actions += 1;
                        }
                        actions.push(RecentAction {
                            id: format!("invoice-{}", send.id),
                            account: account.id.as_str().to_owned(),
                            account_login: account.login.clone(),
                            kind: "invoice",
                            status: status_str,
                            summary: format!(
                                "Invoice to {} ({})",
                                send.plan.target_name, send.plan.target
                            ),
                            timestamp: None,
                            undo_open: false,
                            undo_until: None,
                            page: "invoices",
                            subscription: None,
                            needs_attention: unsettled,
                            history_order: idx,
                        });
                    }

                    // Unsubscribe history (dated)
                    for record in saved.unsubscribe.records() {
                        let entry = &record.entry;
                        let status_str = enum_label(&entry.status, "unknown");
                        let method_str = enum_label(&entry.method, "action");
                        if record.needs_attention {
                            row.uncertain_actions += 1;
                        }
                        let id = format!("unsub-{}", entry.id);
                        if record.needs_attention
                            && record.shared.is_some()
                            && !shared_open.insert(id.clone())
                        {
                            repeated += 1;
                        }
                        // The accounts of a shared request hold the same record.
                        let copy_of = (record.shared.as_ref())
                            .and_then(|_| actions.iter().position(|a| a.id == id));
                        if crate::unsubscribe::past_grace(&record, now as i64) {
                            past_grace.push((copy_of.unwrap_or(actions.len()), rows.len()));
                        }
                        if copy_of.is_some() {
                            continue;
                        }
                        actions.push(RecentAction {
                            id,
                            account: account.id.as_str().to_owned(),
                            account_login: account.login.clone(),
                            kind: "unsubscribe",
                            status: status_str,
                            summary: format!("{} · {}", method_str, entry.sender_key),
                            timestamp: (entry.time > 0).then_some(entry.time as u64),
                            undo_open: false,
                            undo_until: None,
                            page: "subscriptions",
                            subscription: Some(SubscriptionAction {
                                claim: record.claim,
                                needs_attention: record.needs_attention,
                                late_mail: false,
                                sender: entry.sender_key.clone(),
                                // The address as the sender knows it, so the alias of relayed mail.
                                recipient: (record.list)
                                    .map(|l| l.relayed.map_or(l.recipient, |from| from.alias)),
                                accounts: record.shared.map(|s| s.accounts).unwrap_or_default(),
                            }),
                            needs_attention: record.needs_attention,
                            history_order: 0,
                        });
                    }
                }
            }
            rows.push(row);
        }
        // Reading every account takes a while, so only for old requests. The loop
        // above has closed the accounts by now.
        if !past_grace.is_empty() {
            let late = subscription_review::late_requests(&state, &repo);
            for (action, row) in past_grace {
                let action = &mut actions[action];
                let request = action.id.strip_prefix("unsub-");
                if let Some(about) = &mut action.subscription
                    && request.is_some_and(|id| late.contains(id))
                {
                    about.late_mail = true;
                    about.needs_attention = true;
                    action.needs_attention = true;
                    rows[row].uncertain_actions += 1;
                    if !about.accounts.is_empty() && !shared_open.insert(action.id.clone()) {
                        repeated += 1;
                    }
                }
            }
        }

        for ev in state.accounts.safety_audit_events() {
            actions.push(RecentAction {
                id: ev.id,
                account: String::new(),
                account_login: "Workspace".into(),
                kind: "safety",
                status: ev.status.into(),
                summary: ev.summary,
                timestamp: Some(ev.timestamp),
                undo_open: false,
                undo_until: None,
                page: "settings",
                subscription: None,
                needs_attention: false,
                history_order: 0,
            });
        }

        let actions = sort_and_cap_actions(actions);
        let uncertain: usize = rows.iter().map(|r| r.uncertain_actions).sum();

        Ok::<_, AcquisitionError>(json!({
            "accounts": rows,
            "uncertain_actions": uncertain - repeated,
            "recent_actions": actions,
        }))
    })
    .await
    {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(e)) => failure(e),
        Err(_) => failure(AcquisitionError::Storage),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(
        id: &str,
        kind: &'static str,
        timestamp: Option<u64>,
        needs_attention: bool,
        history_order: usize,
    ) -> RecentAction {
        RecentAction {
            id: id.into(),
            account: "acc".into(),
            account_login: "owner@example.test".into(),
            kind,
            status: "complete".into(),
            summary: id.into(),
            timestamp,
            undo_open: false,
            undo_until: None,
            page: "rules",
            subscription: None,
            needs_attention,
            history_order,
        }
    }

    #[test]
    fn sort_and_cap_preserves_undated_and_attention_actions_past_forty_dated_entries() {
        let mut items: Vec<RecentAction> = (0..50)
            .map(|i| {
                action(
                    &format!("dated-{i}"),
                    "backlog",
                    Some(1_700_000_000 + i),
                    false,
                    0,
                )
            })
            .collect();
        items.push(action("sieve-new", "sieve", None, false, 5));
        items.push(action("invoice-unsettled", "invoice", None, true, 1));

        let result = sort_and_cap_actions(items);
        assert_eq!(result.len(), MAX_RECENT_ACTIONS);
        assert_eq!(result[0].id, "invoice-unsettled");
        assert!(result[0].timestamp.is_none());
        assert!(
            result
                .iter()
                .any(|item| item.id == "sieve-new" && item.timestamp.is_none()),
            "recent undated sieve action must not be evicted by >40 dated items"
        );
    }
}
