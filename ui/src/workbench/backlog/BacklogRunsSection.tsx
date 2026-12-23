import { useContext } from "react";
import { Undo2 } from "lucide-react";
import {
  cleanupOf,
  previewBacklogUndo,
  previewReadUndo,
  resumeBacklogUndo,
  sortingPost,
  stopBacklog,
  undoBacklog,
} from "../../backlog-api";
import type {
  BacklogView,
  GmailView,
  ListCleanup,
  ProtocolView,
  ReadSkip,
  ReadStates,
  RunSummary,
  UndoDeadline,
  UndoPart,
} from "../../backlog-api";
import type { Account } from "../../api";
import { formatDateTime, formatNumber, formatShortDate } from "../format";
import { localizedError, readSkipLabel } from "../status-labels";
import type { CopyFn } from "../status-labels";
import { Action, Details, LanguageContext, StatusBadge, useCopy } from "../components";
import type { PendingRunModal } from "./BacklogRunModal";
import { ReadStateLines, readUndoOpen } from "./ReadStateLines";

type SortingRun =
  | ProtocolView["journal"]["runs"][number]
  | GmailView["journal"]["runs"][number];

function cleanupLabel(cleanup: ListCleanup, t: CopyFn): string {
  const { scope, placement } = cleanup;
  const markRead = t("Mark as read", "Als gelesen markieren");
  const action =
    placement.kind === "archive"
      ? t("Archive", "Archivieren")
      : placement.kind === "trash"
        ? t("Move to Trash", "In den Papierkorb verschieben")
        : placement.kind === "file"
          ? `${t("File in", "Ablegen in")} ${placement.folder}`
          : markRead;
  const also = cleanup.mark_read && placement.kind !== "keep";
  return `${scope.list_id} · ${scope.recipient} · ${action}${also ? ` · ${markRead}` : ""}`;
}

export function BacklogRunsSection({
  account,
  backlogKind,
  runs,
  summaries,
  deadlines,
  closable,
  readStates,
  running,
  legacyView,
  busy,
  onBusy,
  onError,
  onMessage,
  onReload,
  onStopActiveRun,
  onOpenUndoModal,
  onOpenCloseModal,
  onOpenResumeModal,
  onResumeDemo,
  onLegacyView,
}: {
  account: Account;
  backlogKind: "protocol" | "gmail";
  runs: SortingRun[];
  summaries: RunSummary[];
  deadlines: Map<string, UndoDeadline>;
  closable: Set<string>;
  readStates: ReadStates;
  /** A run or an Undo is at work, which only Stop may interrupt. */
  running: boolean;
  legacyView: BacklogView | null;
  busy: boolean;
  onBusy: (value: boolean) => void;
  onError: (value: string) => void;
  onMessage: (value: string) => void;
  onReload: () => Promise<void>;
  onStopActiveRun: () => void;
  onOpenUndoModal: (runId: string, part: UndoPart) => void;
  onOpenCloseModal: (runId: string) => void;
  onOpenResumeModal: (modal: PendingRunModal) => void;
  onResumeDemo: (runId: string) => void;
  onLegacyView: (view: BacklogView) => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const legacyDeadlines = new Map(
    (legacyView?.undo_deadlines ?? []).map((d) => [d.run, d]),
  );
  const undoRead = t("Undo read state", "Lesestatus zurücknehmen");
  const undoFiling = t("Undo filing", "Ablage zurücknehmen");

  async function undoDemoRead(run: string) {
    try {
      const undo = await previewReadUndo("synthetic", account.id, run);
      if (undo.messages.length > 0) {
        onLegacyView(
          await undoBacklog(account.id, run, undo.receipt, "read_state"),
        );
        return;
      }
      const reasons = Object.keys(undo.skipped).map((reason) =>
        readSkipLabel(reason as ReadSkip, t),
      );
      onMessage(
        `${t("There is nothing to undo.", "Es gibt nichts zurückzunehmen.")} ${reasons.join(". ")}.`,
      );
    } catch (err) {
      onError(
        localizedError(err, t, t("Undo failed.", "Rücknahme fehlgeschlagen.")),
      );
    }
  }

  return (
    <>
      {runs.length > 0 && (
        <section className="panel">
          <h2>{t("Backlog runs and undo", "Bestandsläufe & Rücknahme")}</h2>
          <div className="table-scroll backlog-runs" tabIndex={0}>
            <table className="stacked">
              <thead>
                <tr>
                  <th scope="col">{t("Run scope", "Umfang")}</th>
                  <th scope="col">{t("Status", "Status")}</th>
                  <th scope="col" className="numeric">{t("Changes", "Änderungen")}</th>
                  <th scope="col">{t("Undo window", "Rücknahmefrist")}</th>
                  <th scope="col">{t("Actions", "Aktionen")}</th>
                </tr>
              </thead>
              <tbody>
                {runs.map((run) => {
                  const dl = deadlines.get(run.id);
                  const canClose = closable.has(run.id) && !run.closed;
                  const canResumeUndo =
                    run.status === "undo_running" ||
                    ((run.status === "uncertain" || run.status === "stopped") &&
                      Boolean(run.undo_receipt));
                  const cleanup = cleanupOf(run.plan.filing.options);
                  const read = readStates[run.id];
                  const readUndo = read?.undo;
                  const undoOpen =
                    !run.closed &&
                    !run.undo_receipt &&
                    dl?.undo_open !== false &&
                    ["complete", "stopped", "conflict"].includes(run.status);
                  const canUndoRead = undoOpen && readUndoOpen(read);
                  // A run that only marks has nothing else to undo.
                  const undoUntil =
                    cleanup?.placement.kind !== "keep" || readUndoOpen(read)
                      ? dl?.undo_until
                      : null;
                  // The read state goes first, because undoing the filing
                  // moves the messages away from where they were marked.
                  const canUndoFiling =
                    undoOpen &&
                    cleanup?.placement.kind !== "keep" &&
                    !read?.uncertain &&
                    !readUndo?.pending &&
                    !readUndo?.uncertain;
                  const scopeLabel = cleanup
                    ? cleanupLabel(cleanup, t)
                    : run.plan.filing.options.intent === "archive_unmatched"
                      ? t("Archive unmatched", "Nicht zugeordnete archivieren")
                      : run.plan.filing.options.scope === "every_folder"
                        ? t("Every folder", "Jeder Ordner")
                        : run.plan.filing.options.scope === "inbox"
                          ? t("Inbox only", "Nur Posteingang")
                          : t("Unfiled in Inbox", "Posteingang (unabgelegt)");
                  return (
                    <tr key={run.id}>
                      <td>
                        <span>{scopeLabel}</span>
                        {run.plan.filing.set_aside.length > 0 && (
                          <small className="muted">
                            {t("Set aside", "Zurückgestellt")}:{" "}
                            {formatNumber(
                              run.plan.filing.set_aside.length,
                              language,
                            )}
                          </small>
                        )}
                        <ReadStateLines read={read} />
                        {dl?.completed_at ? (
                          <small className="muted">
                            {t("Finished", "Beendet")}:{" "}
                            {formatDateTime(dl.completed_at, language)}
                          </small>
                        ) : null}
                      </td>
                      <td data-label={t("Status", "Status")}>
                        <StatusBadge status={run.status} />
                      </td>
                      <td
                        data-label={t("Changes", "Änderungen")}
                        className="numeric"
                      >
                        {formatNumber(run.plan.filing.changes.length, language)}
                      </td>
                      <td data-label={t("Undo window", "Rücknahmefrist")}>
                        {run.closed
                          ? t("Closed", "Abgeschlossen")
                          : undoUntil
                            ? formatShortDate(undoUntil, language)
                            : "—"}
                      </td>
                      <td>
                        <div className="cell-actions">
                          {(run.status === "running" ||
                            run.status === "undo_running") && (
                            <Action
                              size="compact"
                              disabled={busy}
                              onClick={onStopActiveRun}
                            >
                              {t("Stop", "Stoppen")}
                            </Action>
                          )}
                          {!run.closed &&
                            (run.status === "uncertain" ||
                              run.status === "stopped" ||
                              run.status === "conflict" ||
                              (!running && Boolean(readUndo?.uncertain))) && (
                            <Action
                              size="compact"
                              disabled={busy}
                              onClick={async () => {
                                onBusy(true);
                                onError("");
                                try {
                                  await sortingPost(backlogKind, account.id, {
                                    action: "reconcile",
                                    run: run.id,
                                  });
                                  onMessage(
                                    t(
                                      "Run reconciled against live server.",
                                      "Lauf mit dem Server abgeglichen.",
                                    ),
                                  );
                                  await onReload();
                                } catch (err) {
                                  onError(
                                    localizedError(
                                      err,
                                      t,
                                      t(
                                        "Reconciliation failed. Check connectivity and retry.",
                                        "Abgleich fehlgeschlagen.",
                                      ),
                                    ),
                                  );
                                } finally {
                                  onBusy(false);
                                }
                              }}
                            >
                              {t("Reconcile", "Abgleichen")}
                            </Action>
                          )}
                          {run.status === "stopped" && !run.undo_receipt && (
                            <Action
                              size="compact"
                              disabled={busy}
                              onClick={() =>
                                onOpenResumeModal({
                                  kind: "resume",
                                  runId: run.id,
                                  mode: "resume",
                                })
                              }
                            >
                              {t("Resume…", "Fortsetzen…")}
                            </Action>
                          )}
                          {canResumeUndo && (
                            <Action
                              size="compact"
                              disabled={busy}
                              onClick={() =>
                                onOpenResumeModal({
                                  kind: "resume",
                                  runId: run.id,
                                  mode: "resume_undo",
                                  part: "filing",
                                })
                              }
                            >
                              <Undo2 size={14} />
                              {t("Resume undo…", "Rücknahme fortsetzen…")}
                            </Action>
                          )}
                          {canUndoFiling && (
                            <Action
                              size="compact"
                              disabled={busy}
                              onClick={() => onOpenUndoModal(run.id, "filing")}
                            >
                              <Undo2 size={14} />
                              {cleanup?.mark_read
                                ? `${undoFiling}…`
                                : t("Preview undo", "Rücknahme prüfen")}
                            </Action>
                          )}
                          {canUndoRead && (
                            <Action
                              size="compact"
                              disabled={busy}
                              onClick={() =>
                                onOpenUndoModal(run.id, "read_state")
                              }
                            >
                              <Undo2 size={14} />
                              {undoRead}…
                            </Action>
                          )}
                          {!running &&
                            !run.closed &&
                            readUndo &&
                            readUndo.pending > 0 &&
                            readUndo.uncertain === 0 && (
                              <Action
                                size="compact"
                                disabled={busy}
                                onClick={() =>
                                  onOpenResumeModal({
                                    kind: "resume",
                                    runId: run.id,
                                    mode: "resume_undo",
                                    part: "read_state",
                                  })
                                }
                              >
                                <Undo2 size={14} />
                                {t("Resume undo…", "Rücknahme fortsetzen…")}
                              </Action>
                            )}
                          {canClose && (
                            <Action
                              size="compact"
                              disabled={busy}
                              onClick={() => onOpenCloseModal(run.id)}
                            >
                              {t("Close run…", "Abschließen…")}
                            </Action>
                          )}
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
          {summaries.length > 0 && (
            <Details
              title={t(
                "Closed & compacted run summaries",
                "Abgeschlossene Laufzusammenfassungen",
              )}
              count={formatNumber(summaries.length, language)}
            >
              <div className="table-scroll" tabIndex={0}>
                <table className="stacked">
                  <thead>
                    <tr>
                      <th scope="col">{t("Completed", "Abgeschlossen")}</th>
                      <th scope="col">{t("Status", "Status")}</th>
                      <th scope="col" className="numeric">{t("Applied", "Angewendet")}</th>
                      <th scope="col" className="numeric">{t("Restored", "Zurückgelegt")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {summaries.map((s) => (
                      <tr key={s.id}>
                        <td>
                          {formatDateTime(s.completed_at, language)}
                        </td>
                        <td data-label={t("Status", "Status")}>
                          <StatusBadge status={s.status} />
                        </td>
                        <td
                          data-label={t("Applied", "Angewendet")}
                          className="numeric"
                        >
                          {formatNumber(s.applied, language)}
                        </td>
                        <td
                          data-label={t("Restored", "Zurückgelegt")}
                          className="numeric"
                        >
                          {formatNumber(s.restored, language)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </Details>
          )}
        </section>
      )}

      {legacyView && legacyView.runs.length > 0 && (
        <Details
          title={t("Synthetic backlog runs", "Synthetische Bestandsläufe")}
          count={formatNumber(legacyView.runs.length, language)}
          defaultOpen={legacyView.runs.some((run) => cleanupOf(run.plan.options))}
        >
          <div className="table-scroll" tabIndex={0}>
            <table className="stacked">
              <thead>
                <tr>
                  <th scope="col">{t("Messages", "Nachrichten")}</th>
                  <th scope="col">{t("Status", "Status")}</th>
                  <th scope="col">{t("Actions", "Aktionen")}</th>
                </tr>
              </thead>
              <tbody>
                {legacyView.runs.map((run, idx) => {
                  const cleanup = cleanupOf(run.plan.options);
                  const deadline = legacyDeadlines.get(run.id);
                  const read = legacyView.read_state[run.id];
                  const skipped =
                    run.plan.set_aside.length +
                    run.outcomes.filter((o) => o.state === "conflict").length;
                  const kept = run.undo.filter(
                    (u) => u.state === "conflict",
                  ).length;
                  return (
                    <tr key={run.id}>
                      <td>
                        {t("Demo run", "Demolauf")} #{formatNumber(idx + 1, language)} ·{" "}
                        {formatNumber(run.plan.changes.length, language)}
                        {cleanup && <small>{cleanupLabel(cleanup, t)}</small>}
                        <ReadStateLines read={read} />
                        {skipped > 0 && (
                          <small className="muted">
                            {t("Set aside", "Zurückgestellt")}:{" "}
                            {formatNumber(skipped, language)}
                          </small>
                        )}
                        {kept > 0 && (
                          <small className="muted">
                            {t(
                              "Not undone because it changed later",
                              "Wegen späterer Änderungen nicht rückgängig gemacht",
                            )}
                            : {formatNumber(kept, language)}
                          </small>
                        )}
                        {deadline?.completed_at ? (
                          <small className="muted">
                            {t("Finished", "Beendet")}:{" "}
                            {formatDateTime(deadline.completed_at, language)}
                          </small>
                        ) : null}
                        {deadline?.undo_until &&
                        !run.undo_requested &&
                        (cleanup?.placement.kind !== "keep" ||
                          readUndoOpen(read)) ? (
                          <small className="muted">
                            {t("Undo until", "Rückgängig möglich bis")}{" "}
                            {formatShortDate(deadline.undo_until, language)}
                          </small>
                        ) : null}
                      </td>
                      <td data-label={t("Status", "Status")}>
                        <StatusBadge status={run.status} />
                      </td>
                      <td>
                        <div className="cell-actions">
                          {run.status === "running" && (
                            <Action
                              size="compact"
                              onClick={async () => {
                                try {
                                  onLegacyView(
                                    await stopBacklog(account.id, run.id),
                                  );
                                } catch (err) {
                                  onError(
                                    localizedError(
                                      err,
                                      t,
                                      t("Could not stop run.", "Stopp fehlgeschlagen."),
                                    ),
                                  );
                                }
                              }}
                            >
                              {t("Stop", "Stoppen")}
                            </Action>
                          )}
                          {(run.status === "stopped" ||
                            run.status === "prepared") &&
                            !run.undo_requested && (
                              <Action
                                size="compact"
                                disabled={busy}
                                onClick={() => onResumeDemo(run.id)}
                              >
                                {t("Resume", "Fortsetzen")}
                              </Action>
                            )}
                          {(run.status === "completed" ||
                            run.status === "stopped") &&
                            !run.undo_requested &&
                            cleanup?.placement.kind !== "keep" &&
                            deadline?.undo_open !== false && (
                            <Action
                              size="compact"
                              onClick={async () => {
                                try {
                                  const undo = await previewBacklogUndo(
                                    account.id,
                                    run.id,
                                  );
                                  onLegacyView(
                                    await undoBacklog(
                                      account.id,
                                      run.id,
                                      undo.receipt,
                                    ),
                                  );
                                } catch (err) {
                                  onError(
                                    localizedError(
                                      err,
                                      t,
                                      t("Undo failed.", "Rücknahme fehlgeschlagen."),
                                    ),
                                  );
                                }
                              }}
                            >
                              {cleanup?.mark_read
                                ? undoFiling
                                : t("Undo", "Rückgängig")}
                            </Action>
                          )}
                          {readUndoOpen(read) &&
                            run.status === "completed" &&
                            !run.undo_requested &&
                            deadline?.undo_open !== false && (
                              <Action
                                size="compact"
                                onClick={() => void undoDemoRead(run.id)}
                              >
                                {undoRead}
                              </Action>
                            )}
                          {read?.undo && read.undo.pending > 0 && (
                            <Action
                              size="compact"
                              onClick={async () => {
                                try {
                                  onLegacyView(
                                    await resumeBacklogUndo(
                                      account.id,
                                      run.id,
                                      "read_state",
                                    ),
                                  );
                                } catch (err) {
                                  onError(
                                    localizedError(
                                      err,
                                      t,
                                      t(
                                        "Could not resume undo.",
                                        "Rücknahme konnte nicht fortgesetzt werden.",
                                      ),
                                    ),
                                  );
                                }
                              }}
                            >
                              {t("Resume undo", "Rücknahme fortsetzen")}
                            </Action>
                          )}
                          {run.undo_requested &&
                            (run.status === "uncertain" ||
                              run.undo.some((u) => u.state === "intent")) && (
                            <Action
                              size="compact"
                              onClick={async () => {
                                try {
                                  onLegacyView(
                                    await resumeBacklogUndo(account.id, run.id),
                                  );
                                } catch (err) {
                                  onError(
                                    localizedError(
                                      err,
                                      t,
                                      t(
                                        "Could not resume undo.",
                                        "Rücknahme konnte nicht fortgesetzt werden.",
                                      ),
                                    ),
                                  );
                                }
                              }}
                            >
                              {t("Resume undo", "Rücknahme fortsetzen")}
                            </Action>
                          )}
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </Details>
      )}
    </>
  );
}
