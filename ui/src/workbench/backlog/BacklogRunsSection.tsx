import { useContext } from "react";
import { Square, Undo2 } from "lucide-react";
import {
  previewBacklogUndo,
  resumeBacklog,
  resumeBacklogUndo,
  sortingPost,
  stopBacklog,
  undoBacklog,
} from "../../backlog-api";
import type {
  BacklogView,
  GmailView,
  ProtocolView,
  RunSummary,
  UndoDeadline,
} from "../../backlog-api";
import type { Account } from "../../api";
import { formatNumber, formatShortDate } from "../format";
import { localizedError } from "../status-labels";
import { Action, Details, LanguageContext, StatusBadge, useCopy } from "../components";
import type { PendingRunModal } from "./BacklogRunModal";

type SortingRun =
  | ProtocolView["journal"]["runs"][number]
  | GmailView["journal"]["runs"][number];

export function BacklogRunsSection({
  account,
  backlogKind,
  runs,
  summaries,
  deadlines,
  closable,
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
  onLegacyView,
}: {
  account: Account;
  backlogKind: "protocol" | "gmail";
  runs: SortingRun[];
  summaries: RunSummary[];
  deadlines: Map<string, UndoDeadline>;
  closable: Set<string>;
  legacyView: BacklogView | null;
  busy: boolean;
  onBusy: (value: boolean) => void;
  onError: (value: string) => void;
  onMessage: (value: string) => void;
  onReload: () => Promise<void>;
  onStopActiveRun: () => void;
  onOpenUndoModal: (runId: string) => void;
  onOpenCloseModal: (runId: string) => void;
  onOpenResumeModal: (modal: PendingRunModal) => void;
  onLegacyView: (view: BacklogView) => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);

  return (
    <>
      {runs.length > 0 && (
        <section className="panel">
          <h2>{t("Backlog runs and undo", "Bestandsläufe & Rücknahme")}</h2>
          <div className="table-scroll" tabIndex={0}>
            <table>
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
                  const scopeLabel =
                    run.plan.filing.options.intent === "archive_unmatched"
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
                        {dl?.completed_at ? (
                          <small className="muted">
                            {formatShortDate(dl.completed_at, language)}
                          </small>
                        ) : null}
                      </td>
                      <td>
                        <StatusBadge status={run.status} />
                      </td>
                      <td className="numeric">
                        {formatNumber(run.plan.filing.changes.length, language)}
                      </td>
                      <td>
                        {run.closed
                          ? t("Closed", "Abgeschlossen")
                          : dl?.undo_until
                            ? formatShortDate(dl.undo_until, language)
                            : "—"}
                      </td>
                      <td>
                        <div className="cell-actions">
                          {(run.status === "running" ||
                            run.status === "undo_running") && (
                            <Action
                              size="compact"
                              tone="warning"
                              disabled={busy}
                              onClick={onStopActiveRun}
                            >
                              <Square size={13} />
                              {t("Stop", "Stoppen")}
                            </Action>
                          )}
                          {(run.status === "uncertain" ||
                            run.status === "stopped" ||
                            run.status === "conflict") && (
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
                                })
                              }
                            >
                              <Undo2 size={13} />
                              {t("Resume undo…", "Rücknahme fortsetzen…")}
                            </Action>
                          )}
                          {(run.status === "complete" ||
                            run.status === "stopped") &&
                            !run.closed &&
                            !run.undo_receipt && (
                              <Action
                                size="compact"
                                disabled={busy}
                                onClick={() => onOpenUndoModal(run.id)}
                              >
                                <Undo2 size={13} />
                                {t("Preview undo", "Rücknahme prüfen")}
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
              title={`${t("Closed & compacted run summaries", "Abgeschlossene Laufzusammenfassungen")} · ${formatNumber(summaries.length, language)}`}
            >
              <div className="table-scroll" tabIndex={0}>
                <table>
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
                          {formatShortDate(s.completed_at, language)}
                        </td>
                        <td>
                          <StatusBadge status={s.status} />
                        </td>
                        <td className="numeric">{formatNumber(s.applied, language)}</td>
                        <td className="numeric">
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
          title={`${t("Synthetic backlog runs", "Synthetische Bestandsläufe")} · ${formatNumber(legacyView.runs.length, language)}`}
        >
          <div className="table-scroll" tabIndex={0}>
            <table>
              <thead>
                <tr>
                  <th scope="col">{t("Messages", "Nachrichten")}</th>
                  <th scope="col">{t("Status", "Status")}</th>
                  <th scope="col">{t("Actions", "Aktionen")}</th>
                </tr>
              </thead>
              <tbody>
                {legacyView.runs.map((run, idx) => (
                  <tr key={run.id}>
                    <td>
                      {t("Demo run", "Demolauf")} #{formatNumber(idx + 1, language)} ·{" "}
                      {formatNumber(run.plan.changes.length, language)}
                    </td>
                    <td>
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
                        {run.status === "stopped" && (
                          <Action
                            size="compact"
                            onClick={async () => {
                              try {
                                onLegacyView(
                                  await resumeBacklog(account.id, run.id),
                                );
                              } catch (err) {
                                onError(
                                  localizedError(
                                    err,
                                    t,
                                    t("Could not resume run.", "Fortsetzen fehlgeschlagen."),
                                  ),
                                );
                              }
                            }}
                          >
                            {t("Resume", "Fortsetzen")}
                          </Action>
                        )}
                        {(run.status === "completed" ||
                          run.status === "stopped") && (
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
                            {t("Undo", "Rückgängig")}
                          </Action>
                        )}
                        {run.undo_requested && run.status === "uncertain" && (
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
                ))}
              </tbody>
            </table>
          </div>
        </Details>
      )}
    </>
  );
}
