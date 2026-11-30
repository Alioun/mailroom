import { useCallback, useContext, useEffect, useRef, useState } from "react";
import {
  Archive,
  ArrowRight,
  CheckCircle2,
  FolderSync,
  Play,
  RefreshCw,
  ShieldAlert,
  Square,
} from "lucide-react";
import {
  ApiError,
  confirmProtocolBacklog,
  gmailAction,
  openBacklog,
  openGmailBacklog,
  openProtocolBacklog,
  previewBacklog,
  previewClose,
  previewGmailBacklog,
  previewGmailUndo,
  previewProtocolBacklog,
  previewProtocolUndo,
  protocolAction,
  sortingPost,
  startBacklog,
} from "../api";
import type {
  Account,
  AccountStatus,
  BacklogOptions,
  BacklogPreview,
  BacklogView,
  GmailPreview,
  GmailView,
  ProtocolPreview,
  ProtocolView,
} from "../api";
import { labelPreviewFor } from "../folder-provisioning-api";
import type { LabelPreview } from "../folder-provisioning-api";
import { describeError, localizedError } from "./status-labels";
import { formatNumber } from "./format";
import {
  Action,
  Busy,
  CheckField,
  Choice,
  Empty,
  LanguageContext,
  Notice,
  Stat,
  useCopy,
} from "./components";
import { BacklogRunModal } from "./backlog/BacklogRunModal";
import type { PendingRunModal } from "./backlog/BacklogRunModal";
import { BacklogRunsSection } from "./backlog/BacklogRunsSection";

type BacklogWorkflow =
  | { kind: "loading" }
  | { kind: "gmail"; view: GmailView; preview: GmailPreview | null }
  | { kind: "protocol"; view: ProtocolView; preview: ProtocolPreview | null }
  | { kind: "synthetic"; view: BacklogView; preview: BacklogPreview | null };

export function Backlog({
  account,
  liveWrites,
  liveJob,
  hasLocalRules = true,
  synthetic = false,
  onOpenWriteMode,
  onGoRules,
}: {
  account: Account;
  liveWrites: boolean;
  liveJob: AccountStatus["job"];
  hasLocalRules?: boolean;
  synthetic?: boolean;
  onOpenWriteMode: () => void;
  onGoRules?: () => void;
}) {
  const t = useCopy();
  const tRef = useRef(t);
  tRef.current = t;
  const language = useContext(LanguageContext);
  const isGmail = account.provider === "gmail";
  const [scope, setScope] =
    useState<BacklogOptions["scope"]>("inbox_unfiled");
  const [protectFlagged, setProtectFlagged] = useState(true);
  const [archiveUnmatched, setArchiveUnmatched] = useState(false);

  const [workflow, setWorkflow] = useState<BacklogWorkflow>({ kind: "loading" });
  const [labelPreview, setLabelPreview] = useState<LabelPreview | null>(null);
  const [labelConfirmed, setLabelConfirmed] = useState(false);

  const [runModal, setRunModal] = useState<PendingRunModal | null>(null);
  const [runModalConfirmed, setRunModalConfirmed] = useState(false);

  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");

  const options: BacklogOptions = {
    scope,
    protect_flagged: protectFlagged,
    selected: null,
    intent: archiveUnmatched ? "archive_unmatched" : "sort",
  };

  const jobRunning = liveJob?.progress.state === "running";

  const clearPreviews = () => {
    setWorkflow((prev) =>
      prev.kind === "loading" ? prev : { ...prev, preview: null },
    );
    setLabelPreview(null);
    setConfirmed(false);
    setLabelConfirmed(false);
  };

  useEffect(() => {
    setWorkflow({ kind: "loading" });
    setLabelPreview(null);
    setRunModal(null);
    setConfirmed(false);
    setLabelConfirmed(false);
    setRunModalConfirmed(false);
    setError("");
    setMessage("");
  }, [account.id]);

  const load = useCallback(async () => {
    try {
      if (isGmail) {
        try {
          const view = await openGmailBacklog(account.id);
          if (view.installed) {
            setWorkflow((prev) => ({
              kind: "gmail",
              view,
              preview: prev.kind === "gmail" ? prev.preview : null,
            }));
            return;
          }
        } catch (err) {
          if (!(err instanceof ApiError && err.status === 403)) throw err;
        }
      } else {
        try {
          const view = await openProtocolBacklog(account.id);
          if (view.installed) {
            setWorkflow((prev) => ({
              kind: "protocol",
              view,
              preview: prev.kind === "protocol" ? prev.preview : null,
            }));
            return;
          }
        } catch (err) {
          if (!(err instanceof ApiError && err.status === 403)) throw err;
        }
      }
      const view = await openBacklog(account.id);
      setWorkflow((prev) => ({
        kind: "synthetic",
        view,
        preview: prev.kind === "synthetic" ? prev.preview : null,
      }));
    } catch (err) {
      if (!jobRunning) {
        setError(
          describeError(
            err,
            tRef.current(
              "Could not load backlog status.",
              "Bestandsstatus konnte nicht geladen werden.",
            ),
          ),
        );
      }
    }
  }, [account.id, isGmail, jobRunning]);

  useEffect(() => {
    void load();
  }, [load]);

  const activeView =
    workflow.kind === "gmail" || workflow.kind === "protocol"
      ? workflow.view
      : null;
  const runs = activeView?.journal.runs ?? [];
  const summaries = activeView?.journal.summaries ?? [];
  const closable = new Set(activeView?.closable ?? []);
  const deadlines = new Map(
    (activeView?.undo_deadlines ?? []).map((d) => [d.run, d]),
  );
  const hasRunningRun =
    jobRunning ||
    runs.some((r) => r.status === "running" || r.status === "undo_running");

  useEffect(() => {
    if (!jobRunning) return;
    const timer = setInterval(() => void load(), 1800);
    return () => clearInterval(timer);
  }, [jobRunning, load]);

  const protocolReady =
    workflow.kind === "gmail" || workflow.kind === "protocol";
  const syntheticOnly =
    workflow.kind === "synthetic"
      ? Boolean(workflow.view.synthetic) || synthetic
      : synthetic;
  const gmailPreview = workflow.kind === "gmail" ? workflow.preview : null;
  const legacyView = workflow.kind === "synthetic" ? workflow.view : null;
  const needsRulesFirst = !hasLocalRules && !archiveUnmatched;
  const backlogKind = isGmail ? "gmail" : "protocol";

  async function runPreview() {
    if (workflow.kind === "loading") return;
    setBusy(true);
    setError("");
    setMessage("");
    clearPreviews();
    try {
      if (workflow.kind === "gmail") {
        const preview = await previewGmailBacklog(account.id, options);
        setWorkflow((prev) =>
          prev.kind === "gmail" ? { ...prev, preview } : prev,
        );
      } else if (workflow.kind === "protocol") {
        const preview = await previewProtocolBacklog(account.id, options);
        setWorkflow((prev) =>
          prev.kind === "protocol" ? { ...prev, preview } : prev,
        );
      } else {
        const preview = await previewBacklog(account.id, options);
        setWorkflow((prev) =>
          prev.kind === "synthetic" ? { ...prev, preview } : prev,
        );
      }
    } catch (err) {
      setError(
        localizedError(
          err,
          t,
          t(
            "Could not preview backlog sorting. Ensure local rules are saved and valid, and the mailbox is reachable.",
            "Bestandsvorschau fehlgeschlagen. Prüfe, ob lokale Regeln gespeichert und gültig sind und das Postfach erreichbar ist.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  async function runConfirm() {
    if (!confirmed || workflow.kind === "loading" || !workflow.preview) return;
    setBusy(true);
    setError("");
    setMessage("");
    try {
      if (workflow.kind === "gmail") {
        await gmailAction(account.id, {
          action: "confirm",
          options: workflow.preview.operation.plan.filing.options,
          receipt: workflow.preview.receipt,
          confirmed: true,
        });
        setWorkflow((prev) =>
          prev.kind === "gmail" ? { ...prev, preview: null } : prev,
        );
        setMessage(
          t(
            "Gmail label sorting started. Progress and readback refresh automatically.",
            "Gmail-Label-Sortierung gestartet. Fortschritt und Rücklesung aktualisieren sich automatisch.",
          ),
        );
      } else if (workflow.kind === "protocol") {
        await confirmProtocolBacklog(account.id, workflow.preview);
        setWorkflow((prev) =>
          prev.kind === "protocol" ? { ...prev, preview: null } : prev,
        );
        setMessage(
          t(
            "IMAP MOVE backlog sorting started. Progress and undo eligibility refresh automatically.",
            "IMAP-MOVE-Bestandssortierung gestartet. Fortschritt und Rücknahme aktualisieren sich automatisch.",
          ),
        );
      } else {
        const view = await startBacklog(account.id, workflow.preview);
        setWorkflow({ kind: "synthetic", view, preview: null });
        setMessage(
          t(
            "Synthetic backlog run started.",
            "Synthetischer Bestandslauf gestartet.",
          ),
        );
      }
      setConfirmed(false);
      setTimeout(() => void load(), 1000);
    } catch (err) {
      setError(
        describeError(
          err,
          liveWrites
            ? t(
                "Backlog execution could not start. Refresh and try again.",
                "Bestandssortierung konnte nicht starten. Aktualisiere den Stand und versuche es erneut.",
              )
            : t(
                "Live provider writes are locked in Read-only mode. Enable Live writes first.",
                "Änderungen beim Anbieter sind im Nur-Lese-Modus gesperrt. Aktiviere zuerst Live-Schreibzugriff.",
              ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  async function previewMissingLabels() {
    setBusy(true);
    setError("");
    setLabelConfirmed(false);
    try {
      setLabelPreview(await labelPreviewFor(account.id, options));
    } catch (err) {
      setError(
        describeError(
          err,
          t(
            "Could not preview missing Gmail labels.",
            "Fehlende Gmail-Labels konnten nicht geprüft werden.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  async function confirmMissingLabels() {
    if (!labelPreview || !labelConfirmed) return;
    setBusy(true);
    setError("");
    try {
      await gmailAction(account.id, {
        action: "label_confirm",
        options,
        receipt: labelPreview.receipt,
        confirmed: true,
      });
      setLabelPreview(null);
      setLabelConfirmed(false);
      setMessage(
        t(
          "Gmail label creation started. Refresh and re-run backlog preview once complete.",
          "Erstellung der Gmail-Labels gestartet. Aktualisiere und prüfe den Bestand danach erneut.",
        ),
      );
      setTimeout(() => void load(), 1200);
    } catch (err) {
      setError(
        describeError(
          err,
          t(
            "Could not create missing labels. Ensure Live writes are enabled.",
            "Fehlende Labels konnten nicht angelegt werden. Prüfe, ob Live-Schreibzugriff aktiviert ist.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  async function openUndoModal(runId: string) {
    setBusy(true);
    setError("");
    setRunModalConfirmed(false);
    try {
      const undo = isGmail
        ? await previewGmailUndo(account.id, runId)
        : await previewProtocolUndo(account.id, runId);
      setRunModal({ kind: "undo", runId, preview: undo });
    } catch (err) {
      setError(
        describeError(
          err,
          t(
            "Could not preview undo. Reconcile the run or check conflicts first.",
            "Rücknahmevorschau fehlgeschlagen. Gleiche den Lauf zuerst ab.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  async function openCloseModal(runId: string) {
    setBusy(true);
    setError("");
    setRunModalConfirmed(false);
    try {
      const close = await previewClose(backlogKind, account.id, runId);
      setRunModal({ kind: "close", runId, preview: close });
    } catch (err) {
      setError(
        describeError(
          err,
          t(
            "Run cannot be closed yet.",
            "Lauf kann noch nicht abgeschlossen werden.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  async function executeRunModal() {
    if (!runModal || !runModalConfirmed) return;
    setBusy(true);
    setError("");
    setMessage("");
    try {
      if (runModal.kind === "undo") {
        if (isGmail) {
          await gmailAction(account.id, {
            action: "undo",
            run: runModal.runId,
            receipt: runModal.preview.receipt,
            confirmed: true,
          });
        } else {
          await protocolAction(account.id, {
            action: "undo",
            run: runModal.runId,
            receipt: runModal.preview.receipt,
            confirmed: true,
          });
        }
        setMessage(
          t(
            "Conditional undo started. Progress updates automatically.",
            "Bedingte Rücknahme gestartet. Fortschritt aktualisiert sich automatisch.",
          ),
        );
      } else if (runModal.kind === "resume") {
        await sortingPost(backlogKind, account.id, {
          action: runModal.mode,
          run: runModal.runId,
        });
        setMessage(
          runModal.mode === "resume_undo"
            ? t("Undo resumed.", "Rücknahme fortgesetzt.")
            : t("Backlog run resumed.", "Bestandslauf fortgesetzt."),
        );
      } else if (runModal.kind === "close") {
        await sortingPost(backlogKind, account.id, {
          action: "close",
          run: runModal.runId,
          receipt: runModal.preview.receipt,
          confirmed: true,
        });
        setMessage(
          t(
            "Run closed and compacted into summary history.",
            "Lauf abgeschlossen und im Verlauf verdichtet.",
          ),
        );
      }
      setRunModal(null);
      setRunModalConfirmed(false);
      setTimeout(() => void load(), 1000);
    } catch (err) {
      setError(
        describeError(
          err,
          t(
            "Action could not execute. Refresh status and try again.",
            "Aktion konnte nicht ausgeführt werden. Aktualisiere den Stand.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  async function stopActiveRun() {
    setBusy(true);
    setError("");
    try {
      await sortingPost(backlogKind, account.id, { action: "cancel" });
      setMessage(
        t(
          "Stop requested. The current batch will halt cleanly.",
          "Stopp angefordert. Der aktuelle Stapel wird sauber angehalten.",
        ),
      );
      setTimeout(() => void load(), 1000);
    } catch (err) {
      setError(
        describeError(
          err,
          t("Could not stop the active run.", "Lauf konnte nicht gestoppt werden."),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  const activePlan =
    workflow.kind === "gmail"
      ? (workflow.preview?.operation.plan.filing ?? null)
      : workflow.kind === "protocol"
        ? (workflow.preview?.operation.plan.filing ?? null)
        : workflow.kind === "synthetic"
          ? (workflow.preview?.plan ?? null)
          : null;

  const excludedEntries = activePlan
    ? Object.entries(activePlan.excluded).filter(([, n]) => n > 0)
    : [];

  return (
    <div className="page-stack">
      {!liveWrites && !syntheticOnly && (
        <Notice tone="info">
          <ShieldAlert size={16} />
          <span>
            {t(
              "Read-only mode is active. Previewing your backlog is always safe; executing moves, labels, resume, or undo requires enabling Live writes.",
              "Der Nur-Lese-Modus ist aktiv. Die Vorschau ist immer sicher; zum Verschieben, Labeln, Fortsetzen oder Rückgängigmachen aktiviere Live-Schreibzugriff.",
            )}
          </span>
          <Action size="compact" tone="warning" onClick={onOpenWriteMode}>
            {t("Enable live writes", "Live-Schreibzugriff aktivieren")}
          </Action>
        </Notice>
      )}
      {hasRunningRun && (
        <Notice tone="info">
          <Busy>
            {t(
              "A backlog operation is currently running. Progress refreshes automatically.",
              "Eine Bestandssortierung läuft derzeit. Der Fortschritt wird automatisch aktualisiert.",
            )}
          </Busy>
          <Action
            size="compact"
            tone="warning"
            disabled={busy}
            onClick={() => void stopActiveRun()}
          >
            <Square size={14} />
            {t("Stop", "Stoppen")}
          </Action>
        </Notice>
      )}
      {error && <Notice error>{error}</Notice>}
      {message && (
        <Notice>
          <CheckCircle2 size={16} />
          <span>{message}</span>
        </Notice>
      )}
      <section className="panel">
        <div className="section-heading">
          <div>
            <h2>
              {isGmail
                ? t("Sort existing Gmail backlog", "Gmail-Bestand sortieren")
                : t(
                    "Sort existing mailbox.org backlog",
                    "mailbox.org-Bestand sortieren",
                  )}
            </h2>
            <p className="muted">
              {t(
                "Preview every planned move before anything changes. Flagged mail stays protected, every run is reversible, and Sent, Drafts, Spam, and Trash are never touched.",
                "Prüfe jede geplante Änderung vorab. Markierte Nachrichten bleiben geschützt, jeder Lauf ist umkehrbar, und Gesendet, Entwürfe, Spam sowie Papierkorb bleiben unberührt.",
              )}
            </p>
          </div>
          <Action onClick={() => void load()} disabled={busy}>
            <RefreshCw size={15} />
            {t("Refresh", "Aktualisieren")}
          </Action>
        </div>
        {needsRulesFirst && (
          <Notice tone="info">
            <span>
              {t(
                "Create local rules first to sort existing mail by rules, or switch Mode to archive unmatched mail.",
                "Erstelle zuerst lokale Regeln, um vorhandene Mails nach Regeln zu sortieren, oder wechsle den Modus auf Archivieren.",
              )}
            </span>
            {onGoRules && (
              <Action size="compact" onClick={onGoRules}>
                {t("Create local rules", "Lokale Regeln anlegen")}
                <ArrowRight size={13} />
              </Action>
            )}
          </Notice>
        )}
        <div className="toolbar">
          <Choice
            label={t("Mode", "Modus")}
            fieldLabel={t("Mode", "Modus")}
            value={archiveUnmatched ? "archive_unmatched" : "sort"}
            onChange={(value) => {
              setArchiveUnmatched(value === "archive_unmatched");
              clearPreviews();
            }}
            options={[
              {
                value: "sort",
                label: t(
                  "Sort matched mail by rules",
                  "Zugeordnete Mails nach Regeln sortieren",
                ),
              },
              {
                value: "archive_unmatched",
                label: t(
                  "Archive unmatched mail (>12 months) into Archive/<year>",
                  "Nicht zugeordnete Mails (>12 Monate) in Archive/<Jahr>",
                ),
              },
            ]}
          />
          <Choice
            label={t("Scope", "Bereich")}
            fieldLabel={t("Scope", "Bereich")}
            value={scope}
            onChange={(value) => {
              if (
                value === "inbox_unfiled" ||
                value === "inbox" ||
                value === "every_folder"
              ) {
                setScope(value);
                clearPreviews();
              }
            }}
            options={[
              {
                value: "inbox_unfiled",
                label: t("Inbox + unfiled mail", "Posteingang + unsortiert"),
              },
              {
                value: "inbox",
                label: t("Inbox only", "Nur Posteingang"),
              },
              {
                value: "every_folder",
                label: t(
                  "Every folder (advanced)",
                  "Alle Ordner (erweitert)",
                ),
              },
            ]}
          />
          <CheckField
            checked={protectFlagged}
            onChange={(next) => {
              setProtectFlagged(next);
              clearPreviews();
            }}
          >
            {t(
              "Keep flagged/starred messages",
              "Markierte Nachrichten schützen",
            )}
          </CheckField>
          <Action
            primary
            onClick={() => void runPreview()}
            disabled={
              busy ||
              hasRunningRun ||
              needsRulesFirst ||
              workflow.kind === "loading"
            }
          >
            {busy ? (
              <Busy>{t("Computing preview…", "Vorschau wird berechnet…")}</Busy>
            ) : (
              <>
                {archiveUnmatched ? (
                  <Archive size={15} />
                ) : (
                  <FolderSync size={15} />
                )}
                {archiveUnmatched
                  ? t("Preview archive", "Archivierung prüfen")
                  : t("Preview backlog sort", "Bestandssortierung prüfen")}
              </>
            )}
          </Action>
        </div>

        {gmailPreview && gmailPreview.missing_labels.length > 0 && (
          <Notice tone="warning">
            <div>
              <strong>
                {t(
                  "Some target Gmail labels do not exist yet:",
                  "Einige Ziel-Labels existieren in Gmail noch nicht:",
                )}
              </strong>
              <ul className="evidence-list list-compact">
                {gmailPreview.missing_labels.map((m) => (
                  <li key={m.name}>
                    <code>{m.name}</code> ({formatNumber(m.messages, language)}{" "}
                    {t("messages", "Nachrichten")})
                    {m.blocked ? `: ${m.blocked}` : ""}
                  </li>
                ))}
              </ul>
            </div>
            <Action
              size="compact"
              onClick={() => void previewMissingLabels()}
              disabled={busy}
            >
              {t("Preview missing labels", "Fehlende Labels prüfen")}
            </Action>
          </Notice>
        )}

        {labelPreview && (
          <div className="subpanel">
            <h3>
              {t(
                "Create missing Gmail labels",
                "Fehlende Gmail-Labels anlegen",
              )}
            </h3>
            <ul className="evidence-list">
              {labelPreview.operation.plan.entries.map((entry) => (
                <li key={entry.name.wire}>
                  <code>{entry.name.decoded}</code>
                </li>
              ))}
            </ul>
            <CheckField checked={labelConfirmed} onChange={setLabelConfirmed}>
              {t(
                "Create these exact Gmail labels on my account.",
                "Diese genauen Gmail-Labels in meinem Konto anlegen.",
              )}
            </CheckField>
            <div className="actions">
              <Action onClick={() => setLabelPreview(null)} disabled={busy}>
                {t("Cancel", "Abbrechen")}
              </Action>
              {!liveWrites ? (
                <Action tone="warning" onClick={onOpenWriteMode}>
                  <ShieldAlert size={15} />
                  {t(
                    "Enable live writes to create",
                    "Live-Schreibzugriff aktivieren",
                  )}
                </Action>
              ) : (
                <Action
                  primary
                  disabled={!labelConfirmed || busy}
                  onClick={() => void confirmMissingLabels()}
                >
                  {t("Create labels", "Labels anlegen")}
                </Action>
              )}
            </div>
          </div>
        )}

        {activePlan && (
          <div className="subpanel">
            <h3>
              {t("Backlog sort preview", "Vorschau der Bestandssortierung")}
            </h3>
            <div className="stats compact">
              <Stat
                label={t("Planned moves/labels", "Geplante Änderungen")}
                value={formatNumber(activePlan.changes.length, language)}
              />
              <Stat
                label={t("Unmatched (stay)", "Nicht zugeordnet")}
                value={formatNumber(activePlan.unmatched, language)}
              />
              <Stat
                label={t("Held for review", "Zur Prüfung behalten")}
                value={formatNumber(activePlan.review, language)}
              />
              <Stat
                label={t("Destinations", "Zielordner")}
                value={formatNumber(Object.keys(activePlan.groups).length, language)}
              />
            </div>
            {(excludedEntries.length > 0 ||
              activePlan.stopped_folders.length > 0) && (
              <p className="help">
                {excludedEntries.length > 0 && (
                  <>
                    {t("Held back / excluded", "Ausgenommen")}:{" "}
                    {excludedEntries
                      .map(([k, v]) => `${k.replace(/_/g, " ")} (${v})`)
                      .join(", ")}
                    .{" "}
                  </>
                )}
                {activePlan.stopped_folders.length > 0 && (
                  <>
                    {t("Stopped folders skipped", "Übersprungene Ordner")}:{" "}
                    {activePlan.stopped_folders.join(", ")}.
                  </>
                )}
              </p>
            )}
            {Object.keys(activePlan.groups).length > 0 && (
              <div className="table-scroll">
                <table>
                  <thead>
                    <tr>
                      <th>{t("Destination", "Ziel")}</th>
                      <th className="numeric">{t("Messages", "Nachrichten")}</th>
                      <th>{t("Top senders", "Häufigste Absender")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {Object.entries(activePlan.groups).map(([dest, group]) => (
                      <tr key={dest}>
                        <th>{dest}</th>
                        <td className="numeric">
                          {formatNumber(group.count, language)}
                        </td>
                        <td>
                          {group.top_senders
                            .slice(0, 3)
                            .map(([s, n]) => `${s} (${n})`)
                            .join(", ")}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
            {activePlan.changes.length > 0 ? (
              <>
                <CheckField checked={confirmed} onChange={setConfirmed}>
                  {t(
                    "I reviewed the planned destinations and counts above and want to run this journaled backlog sort.",
                    "Ich habe die geplanten Ziele und Zahlen oben geprüft und möchte diese protokollierte Bestandssortierung starten.",
                  )}
                </CheckField>
                <div className="actions">
                  <Action onClick={clearPreviews} disabled={busy}>
                    {t("Cancel", "Abbrechen")}
                  </Action>
                  {!liveWrites && !syntheticOnly ? (
                    <Action tone="warning" onClick={onOpenWriteMode}>
                      <ShieldAlert size={15} />
                      {t(
                        "Enable live writes to start",
                        "Live-Schreibzugriff aktivieren",
                      )}
                    </Action>
                  ) : (
                    <Action
                      primary
                      disabled={!confirmed || busy}
                      onClick={() => void runConfirm()}
                    >
                      <Play size={15} />
                      {t("Start backlog sort", "Sortierung starten")}
                    </Action>
                  )}
                </div>
              </>
            ) : (
              <p className="muted">
                {t(
                  "No messages need moving under the selected scope and saved rules.",
                  "Unter dem gewählten Bereich und den gespeicherten Regeln müssen keine Nachrichten verschoben werden.",
                )}
              </p>
            )}
          </div>
        )}
      </section>

      <BacklogRunsSection
        account={account}
        backlogKind={backlogKind}
        runs={runs}
        summaries={summaries}
        deadlines={deadlines}
        closable={closable}
        legacyView={legacyView}
        busy={busy}
        onBusy={setBusy}
        onError={setError}
        onMessage={setMessage}
        onReload={load}
        onStopActiveRun={() => void stopActiveRun()}
        onOpenUndoModal={(runId) => void openUndoModal(runId)}
        onOpenCloseModal={(runId) => void openCloseModal(runId)}
        onOpenResumeModal={(modal) => {
          setRunModalConfirmed(false);
          setRunModal(modal);
        }}
        onLegacyView={(next) =>
          setWorkflow((prev) => ({
            kind: "synthetic",
            view: next,
            preview: prev.kind === "synthetic" ? prev.preview : null,
          }))
        }
      />

      {workflow.kind !== "loading" &&
        !protocolReady &&
        !syntheticOnly &&
        !hasRunningRun && (
        <Empty
          title={t(
            "No backlog sorting source active",
            "Keine Bestandssortierung aktiv",
          )}
        >
          {t(
            "Save local rules and scan your mailbox to preview and run backlog sorting.",
            "Speichere lokale Regeln und erfasse dein Postfach, um die Bestandssortierung zu nutzen.",
          )}
        </Empty>
      )}

      <BacklogRunModal
        runModal={runModal}
        confirmed={runModalConfirmed}
        busy={busy}
        liveWrites={liveWrites}
        syntheticOnly={syntheticOnly}
        onConfirmedChange={setRunModalConfirmed}
        onClose={() => {
          setRunModal(null);
          setRunModalConfirmed(false);
        }}
        onOpenWriteMode={onOpenWriteMode}
        onExecute={() => void executeRunModal()}
      />
    </div>
  );
}
