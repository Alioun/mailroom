import { useCallback, useEffect, useRef, useState } from "react";
import { ApiError } from "../../api";
import type { Account, AccountStatus } from "../../api";
import {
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
} from "../../backlog-api";
import type {
  BacklogOptions,
  BacklogPreview,
  BacklogView,
  GmailPreview,
  GmailView,
  ProtocolPreview,
  ProtocolView,
} from "../../backlog-api";
import { labelPreviewFor } from "../../folder-provisioning-api";
import type { LabelPreview } from "../../folder-provisioning-api";
import { localizedError } from "../status-labels";
import type { CopyFn } from "../status-labels";
import type { PendingRunModal } from "./BacklogRunModal";

export type BacklogWorkflowState =
  | { kind: "loading" }
  | { kind: "gmail"; view: GmailView; preview: GmailPreview | null }
  | { kind: "protocol"; view: ProtocolView; preview: ProtocolPreview | null }
  | { kind: "synthetic"; view: BacklogView; preview: BacklogPreview | null };

export function useBacklogWorkflow({
  account,
  active,
  refresh,
  liveWrites,
  liveJob,
  t,
}: {
  account: Account;
  active: boolean;
  refresh: number;
  liveWrites: boolean;
  liveJob: AccountStatus["job"];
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

  const [workflow, setWorkflow] = useState<BacklogWorkflowState>({
    kind: "loading",
  });
  const [labelPreview, setLabelPreview] = useState<LabelPreview | null>(null);
  const [labelConfirmed, setLabelConfirmed] = useState(false);

  const [runModal, setRunModal] = useState<PendingRunModal | null>(null);
  const [runModalConfirmed, setRunModalConfirmed] = useState(false);

  const [confirmed, setConfirmed] = useState(false);
  const [groupFilter, setGroupFilter] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const reloadTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastLoadedKey = useRef("");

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
    setWorkflow((prev) =>
      prev.kind === "loading" ? prev : { ...prev, preview: null },
    );
    setLabelPreview(null);
    setConfirmed(false);
    setLabelConfirmed(false);
  }, []);

  useEffect(() => {
    setWorkflow({ kind: "loading" });
    setLabelPreview(null);
    setRunModal(null);
    setConfirmed(false);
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
          tRef.current,
          tRef.current(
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
          tRef.current(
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
          tRef.current(
            "Backlog sorting started. Progress and undo eligibility refresh automatically.",
            "Bestandssortierung gestartet. Fortschritt und Rücknahme aktualisieren sich automatisch.",
          ),
        );
      } else {
        const view = await startBacklog(account.id, workflow.preview);
        setWorkflow({ kind: "synthetic", view, preview: null });
        setMessage(
          tRef.current(
            "Synthetic backlog run started.",
            "Synthetischer Bestandslauf gestartet.",
          ),
        );
      }
      setConfirmed(false);
      scheduleReload(1000);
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
        localizedError(
          err,
          tRef.current,
          tRef.current(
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
      if (runModal.kind === "undo") {
        await postAction(account.id, {
          action: "undo",
          run: runModal.runId,
          receipt: runModal.preview.receipt,
          confirmed: true,
        });
        setMessage(
          tRef.current(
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
    previewMissingLabels,
    confirmMissingLabels,
    openUndoModal,
    openCloseModal,
    executeRunModal,
    stopActiveRun,
  };
}
