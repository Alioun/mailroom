import { useCallback, useEffect, useRef, useState } from "react";
import { ApiError } from "../../api";
import type { Account, AccountStatus } from "../../api";
import {
  advanceBacklog,
  cleanupOf,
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
  previewReadUndo,
  protocolAction,
  resumeBacklog,
  sortingPost,
  startBacklog,
} from "../../backlog-api";
import type {
  BacklogOptions,
  BacklogPreview,
  BacklogView,
  GmailPreview,
  GmailView,
  ProtocolPreview,
  ProtocolView,
  UndoPart,
} from "../../backlog-api";
import { labelPreviewFor } from "../../folder-provisioning-api";
import type { LabelPreview } from "../../folder-provisioning-api";
import { localizedError } from "../status-labels";
import type { CopyFn } from "../status-labels";
import type { PendingRunModal } from "./BacklogRunModal";
import { readUndoOpen } from "./ReadStateLines";

export type BacklogWorkflowState =
  | { kind: "loading" }
  | { kind: "gmail"; view: GmailView; preview: GmailPreview | null }
  | { kind: "protocol"; view: ProtocolView; preview: ProtocolPreview | null }
  | { kind: "synthetic"; view: BacklogView; preview: BacklogPreview | null };

/** The filing plan of the current preview. */
export function planOf(
  workflow: BacklogWorkflowState,
): BacklogPreview["plan"] | null {
  if (workflow.kind === "loading") return null;
  if (workflow.kind === "synthetic") return workflow.preview?.plan ?? null;
  return workflow.preview?.operation.plan.filing ?? null;
}

/**
 * Whether Undo can restore the unread state after the current preview, or
 * null when it leaves the read state alone.
 */
function readUndoOf(workflow: BacklogWorkflowState): boolean | null {
  if (workflow.kind === "loading") return null;
  if (workflow.kind === "synthetic") return workflow.preview?.read_undo ?? null;
  return workflow.preview?.operation.read?.conditional ?? null;
}

export function useBacklogWorkflow({
  account,
  active,
  refresh,
  liveWrites,
  liveJob,
  cleaning,
  t,
}: {
  account: Account;
  active: boolean;
  refresh: number;
  liveWrites: boolean;
  liveJob: AccountStatus["job"];
  /** Whether the view cleans up one mailing list instead of sorting. */
  cleaning: boolean;
  t: CopyFn;
}) {
  const tRef = useRef(t);
  tRef.current = t;
  const isGmail = account.provider === "gmail";
  const backlogKind = isGmail ? ("gmail" as const) : ("protocol" as const);
  const jobRunning = liveJob?.progress.state === "running";

  const [scope, setScope] =
    useState<BacklogOptions["scope"]>("inbox_unfiled");
  const [protectFlagged, setProtectFlagged] = useState(true);
  const [archiveUnmatched, setArchiveUnmatched] = useState(false);

  const [loaded, setWorkflow] = useState<BacklogWorkflowState>({
    kind: "loading",
  });
  const plan = planOf(loaded);
  // A cleanup and a sort never show or confirm each other's preview.
  const workflow: BacklogWorkflowState =
    loaded.kind !== "loading" &&
    plan &&
    (cleanupOf(plan.options) !== null) !== cleaning
      ? { ...loaded, preview: null }
      : loaded;
  const readUndo = readUndoOf(workflow);
  const [labelPreview, setLabelPreview] = useState<LabelPreview | null>(null);
  const [labelConfirmed, setLabelConfirmed] = useState(false);

  const [runModal, setRunModal] = useState<PendingRunModal | null>(null);
  const [runModalConfirmed, setRunModalConfirmed] = useState(false);

  const [confirmed, setConfirmed] = useState(false);
  const [withoutUndo, setWithoutUndo] = useState(false);
  const [groupFilter, setGroupFilter] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const reloadTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastLoadedKey = useRef("");
  /** What the current preview was asked for. A plan drops a cleanup's selection. */
  const requested = useRef<BacklogOptions | null>(null);
  /** The newest preview request, and whether it is still unanswered. */
  const latest = useRef(0);
  const waiting = useRef(false);

  useEffect(() => {
    return () => {
      if (reloadTimer.current !== null) clearTimeout(reloadTimer.current);
    };
  }, []);

  const options: BacklogOptions = {
    scope,
    protect_flagged: protectFlagged,
    selected: null,
    intent: archiveUnmatched ? "archive_unmatched" : "sort",
  };

  const clearPreviews = useCallback(() => {
    latest.current += 1;
    if (waiting.current) {
      waiting.current = false;
      setBusy(false);
    }
    setWorkflow((prev) =>
      prev.kind === "loading" ? prev : { ...prev, preview: null },
    );
    setLabelPreview(null);
    setConfirmed(false);
    setWithoutUndo(false);
    setLabelConfirmed(false);
  }, []);

  useEffect(() => {
    setWorkflow({ kind: "loading" });
    setLabelPreview(null);
    setRunModal(null);
    setConfirmed(false);
    setWithoutUndo(false);
    setLabelConfirmed(false);
    setRunModalConfirmed(false);
    setError("");
    setMessage("");
    lastLoadedKey.current = "";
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
          localizedError(
            err,
            tRef.current,
            tRef.current(
              "Could not load backlog status.",
              "Bestandsstatus konnte nicht geladen werden.",
            ),
          ),
        );
      }
    }
  }, [account.id, isGmail, jobRunning]);

  const scheduleReload = useCallback(
    (ms: number) => {
      if (reloadTimer.current !== null) clearTimeout(reloadTimer.current);
      reloadTimer.current = setTimeout(() => void load(), ms);
    },
    [load],
  );

  const loadKey = `${account.id}:${refresh}`;
  useEffect(() => {
    if (!active) return;
    if (lastLoadedKey.current === loadKey) return;
    lastLoadedKey.current = loadKey;
    void load();
  }, [active, loadKey, load]);

  useEffect(() => {
    if (!active || !jobRunning) return;
    const timer = setInterval(() => void load(), 1800);
    return () => clearInterval(timer);
  }, [active, jobRunning, load]);

  /** Applies a preview, unless the view, the selection or a newer preview has replaced it by the time it answers. */
  async function latestPreview(
    ask: () => Promise<() => void>,
    failed: () => string,
  ) {
    const request = ++latest.current;
    waiting.current = true;
    setBusy(true);
    setError("");
    try {
      const apply = await ask();
      if (request === latest.current) apply();
    } catch (err) {
      if (request === latest.current)
        setError(localizedError(err, tRef.current, failed()));
    } finally {
      if (request === latest.current) {
        waiting.current = false;
        setBusy(false);
      }
    }
  }

  async function runPreview(chosen: BacklogOptions = options) {
    const { kind } = workflow;
    if (kind === "loading") return;
    clearPreviews();
    setMessage("");
    requested.current = chosen;
    await latestPreview(
      async () => {
        if (kind === "gmail") {
          const preview = await previewGmailBacklog(account.id, chosen);
          return () =>
            setWorkflow((prev) =>
              prev.kind === "gmail" ? { ...prev, preview } : prev,
            );
        }
        if (kind === "protocol") {
          const preview = await previewProtocolBacklog(account.id, chosen);
          return () =>
            setWorkflow((prev) =>
              prev.kind === "protocol" ? { ...prev, preview } : prev,
            );
        }
        const preview = await previewBacklog(account.id, chosen);
        return () =>
          setWorkflow((prev) =>
            prev.kind === "synthetic" ? { ...prev, preview } : prev,
          );
      },
      () =>
        tRef.current(
          "Could not preview backlog sorting. Ensure local rules are saved and valid, and the mailbox is reachable.",
          "Bestandsvorschau fehlgeschlagen. Prüfe, ob lokale Regeln gespeichert und gültig sind und das Postfach erreichbar ist.",
        ),
    );
  }

  /** Carries a demo run on until it ends or stops, and reports how it ended. */
  async function runDemo(first: Promise<BacklogView>, id: string) {
    let view = await first;
    let run = view.runs.find((r) => r.id === id);
    for (let batches = -1; ; ) {
      setWorkflow({ kind: "synthetic", view, preview: null });
      if (
        !run ||
        !["prepared", "running"].includes(run.status) ||
        run.batches === batches
      )
        break;
      batches = run.batches;
      view = await advanceBacklog(account.id, id);
      run = view.runs.find((r) => r.id === id);
    }
    if (run?.status === "completed")
      setMessage(
        cleanupOf(run.plan.options)
          ? tRef.current("Cleanup finished.", "Aufräumen abgeschlossen.")
          : tRef.current("Demo run finished.", "Demolauf abgeschlossen."),
      );
    else if (run?.status === "stopped")
      setMessage(
        tRef.current(
          "Run stopped. You can resume it below.",
          "Lauf gestoppt. Du kannst ihn unten fortsetzen.",
        ),
      );
    else
      setError(
        tRef.current(
          "The run is not finished. Check its status below.",
          "Der Lauf ist nicht abgeschlossen. Prüfe unten seinen Status.",
        ),
      );
  }

  async function resumeDemo(id: string) {
    setBusy(true);
    setError("");
    setMessage("");
    try {
      await runDemo(resumeBacklog(account.id, id), id);
    } catch (err) {
      setError(
        localizedError(
          err,
          tRef.current,
          tRef.current("Could not resume run.", "Fortsetzen fehlgeschlagen."),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  /** Whether the run has started. */
  async function runConfirm(): Promise<boolean> {
    const chosen = requested.current;
    if (
      !confirmed ||
      (readUndo === false && !withoutUndo) ||
      !chosen ||
      workflow.kind === "loading" ||
      !workflow.preview
    )
      return false;
    const cleanup = cleanupOf(chosen) !== null;
    const cleanupStarted = tRef.current(
      "Cleanup started. Progress updates automatically.",
      "Aufräumen gestartet. Der Fortschritt aktualisiert sich automatisch.",
    );
    setBusy(true);
    setError("");
    setMessage("");
    try {
      if (workflow.kind === "gmail") {
        await gmailAction(account.id, {
          action: "confirm",
          options: chosen,
          receipt: workflow.preview.receipt,
          confirmed: true,
          without_undo: withoutUndo,
        });
        setWorkflow((prev) =>
          prev.kind === "gmail" ? { ...prev, preview: null } : prev,
        );
        setMessage(
          cleanup
            ? cleanupStarted
            : tRef.current(
                "Gmail label sorting started. Progress and readback refresh automatically.",
                "Gmail-Label-Sortierung gestartet. Fortschritt und Rücklesung aktualisieren sich automatisch.",
              ),
        );
      } else if (workflow.kind === "protocol") {
        await confirmProtocolBacklog(
          account.id,
          chosen,
          workflow.preview,
          withoutUndo,
        );
        setWorkflow((prev) =>
          prev.kind === "protocol" ? { ...prev, preview: null } : prev,
        );
        setMessage(
          cleanup
            ? cleanupStarted
            : tRef.current(
                "Backlog sorting started. Progress and undo eligibility refresh automatically.",
                "Bestandssortierung gestartet. Fortschritt und Rücknahme aktualisieren sich automatisch.",
              ),
        );
      } else {
        const run = workflow.preview.receipt;
        await runDemo(
          startBacklog(account.id, chosen, run, withoutUndo),
          run,
        );
      }
      setConfirmed(false);
      setWithoutUndo(false);
      scheduleReload(1000);
      return true;
    } catch (err) {
      setError(
        liveWrites
          ? localizedError(
              err,
              tRef.current,
              tRef.current(
                "Backlog execution could not start. Refresh and try again.",
                "Bestandssortierung konnte nicht starten. Aktualisiere den Stand und versuche es erneut.",
              ),
            )
          : tRef.current(
              "Live provider writes are locked in Read-only mode. Enable Live writes first.",
              "Änderungen beim Anbieter sind im Nur-Lese-Modus gesperrt. Aktiviere zuerst Live-Schreibzugriff.",
            ),
      );
      return false;
    } finally {
      setBusy(false);
    }
  }

  async function previewMissingLabels() {
    setLabelConfirmed(false);
    await latestPreview(
      async () => {
        const preview = await labelPreviewFor(account.id, options);
        return () => setLabelPreview(preview);
      },
      () =>
        tRef.current(
          "Could not preview missing Gmail labels.",
          "Fehlende Gmail-Labels konnten nicht geprüft werden.",
        ),
    );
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
        tRef.current(
          "Gmail label creation started. Refresh and re-run backlog preview once complete.",
          "Erstellung der Gmail-Labels gestartet. Aktualisiere und prüfe den Bestand danach erneut.",
        ),
      );
      scheduleReload(1200);
    } catch (err) {
      setError(
        localizedError(
          err,
          tRef.current,
          tRef.current(
            "Could not create missing labels. Ensure Live writes are enabled.",
            "Fehlende Labels konnten nicht angelegt werden. Prüfe, ob Live-Schreibzugriff aktiviert ist.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  async function openUndoModal(runId: string, part: UndoPart) {
    setBusy(true);
    setError("");
    setRunModalConfirmed(false);
    try {
      if (part === "read_state") {
        const preview = await previewReadUndo(backlogKind, account.id, runId);
        setRunModal({ kind: "undo_read", runId, preview });
        return;
      }
      const undo = isGmail
        ? await previewGmailUndo(account.id, runId)
        : await previewProtocolUndo(account.id, runId);
      const read =
        workflow.kind === "gmail" || workflow.kind === "protocol"
          ? workflow.view.read_state[runId]
          : undefined;
      setRunModal({
        kind: "undo",
        runId,
        preview: undo,
        endsReadUndo: readUndoOpen(read),
      });
    } catch (err) {
      setError(
        localizedError(
          err,
          tRef.current,
          tRef.current(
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
        localizedError(
          err,
          tRef.current,
          tRef.current(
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
    const postAction = isGmail ? gmailAction : protocolAction;
    try {
      if (runModal.kind === "undo" || runModal.kind === "undo_read") {
        await postAction(account.id, {
          action: "undo",
          run: runModal.runId,
          receipt: runModal.preview.receipt,
          confirmed: true,
          part: runModal.kind === "undo" ? "filing" : "read_state",
        });
        setMessage(
          tRef.current(
            "Conditional undo started. Progress updates automatically.",
            "Bedingte Rücknahme gestartet. Fortschritt aktualisiert sich automatisch.",
          ),
        );
      } else if (runModal.kind === "resume") {
        await sortingPost(
          backlogKind,
          account.id,
          runModal.mode === "resume"
            ? { action: "resume", run: runModal.runId }
            : {
                action: "resume_undo",
                run: runModal.runId,
                part: runModal.part,
              },
        );
        setMessage(
          runModal.mode === "resume_undo"
            ? tRef.current("Undo resumed.", "Rücknahme fortgesetzt.")
            : tRef.current("Backlog run resumed.", "Bestandslauf fortgesetzt."),
        );
      } else if (runModal.kind === "close") {
        await sortingPost(backlogKind, account.id, {
          action: "close",
          run: runModal.runId,
          receipt: runModal.preview.receipt,
          confirmed: true,
        });
        setMessage(
          tRef.current(
            "Run closed and compacted into summary history.",
            "Lauf abgeschlossen und im Verlauf verdichtet.",
          ),
        );
      }
      setRunModal(null);
      setRunModalConfirmed(false);
      scheduleReload(1000);
    } catch (err) {
      setError(
        localizedError(
          err,
          tRef.current,
          tRef.current(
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
        tRef.current(
          "Stop requested. The current batch will halt cleanly.",
          "Stopp angefordert. Der aktuelle Stapel wird sauber angehalten.",
        ),
      );
      scheduleReload(1000);
    } catch (err) {
      setError(
        localizedError(
          err,
          tRef.current,
          tRef.current(
            "Could not stop the active run.",
            "Lauf konnte nicht gestoppt werden.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  function refreshNow() {
    lastLoadedKey.current = loadKey;
    void load();
  }

  return {
    isGmail,
    backlogKind,
    jobRunning,
    scope,
    setScope,
    protectFlagged,
    setProtectFlagged,
    archiveUnmatched,
    setArchiveUnmatched,
    workflow,
    setWorkflow,
    labelPreview,
    setLabelPreview,
    labelConfirmed,
    setLabelConfirmed,
    runModal,
    setRunModal,
    runModalConfirmed,
    setRunModalConfirmed,
    confirmed,
    setConfirmed,
    readUndo,
    withoutUndo,
    setWithoutUndo,
    groupFilter,
    setGroupFilter,
    busy,
    setBusy,
    error,
    setError,
    message,
    setMessage,
    load,
    refreshNow,
    clearPreviews,
    runPreview,
    runConfirm,
    resumeDemo,
    previewMissingLabels,
    confirmMissingLabels,
    openUndoModal,
    openCloseModal,
    executeRunModal,
    stopActiveRun,
  };
}
