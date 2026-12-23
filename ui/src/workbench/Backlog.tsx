import { useEffect } from "react";
import { CheckCircle2, ShieldAlert, Square } from "lucide-react";
import type { Account, AccountStatus } from "../api";
import type { ListScope } from "../backlog-api";
import { Action, Busy, Empty, Notice, useCopy } from "./components";
import { BacklogPreviewPanel } from "./backlog/BacklogPreviewPanel";
import { BacklogRunModal } from "./backlog/BacklogRunModal";
import { BacklogRunsSection } from "./backlog/BacklogRunsSection";
import { ListCleanupPanel } from "./backlog/ListCleanupPanel";
import { planOf, useBacklogWorkflow } from "./backlog/useBacklogWorkflow";

export function Backlog({
  account,
  active = true,
  refresh = 0,
  liveWrites,
  liveJob,
  hasLocalRules = true,
  synthetic = false,
  listScope = null,
  listOpened = 0,
  onLeaveListScope,
  onOpenWriteMode,
  onGoRules,
}: {
  account: Account;
  active?: boolean;
  refresh?: number;
  liveWrites: boolean;
  liveJob: AccountStatus["job"];
  hasLocalRules?: boolean;
  synthetic?: boolean;
  /** One list at one address, or none for the whole backlog. */
  listScope?: ListScope | null;
  /** Changes each time the user opens or leaves a cleanup. */
  listOpened?: number;
  onLeaveListScope: () => void;
  onOpenWriteMode: () => void;
  onGoRules?: () => void;
}) {
  const t = useCopy();
  const state = useBacklogWorkflow({
    account,
    active,
    refresh,
    liveWrites,
    liveJob,
    cleaning: listScope !== null,
    t,
  });

  const activeView =
    state.workflow.kind === "gmail" || state.workflow.kind === "protocol"
      ? state.workflow.view
      : null;
  const runs = activeView?.journal.runs ?? [];
  const summaries = activeView?.journal.summaries ?? [];
  const closable = new Set(activeView?.closable ?? []);
  const deadlines = new Map(
    (activeView?.undo_deadlines ?? []).map((d) => [d.run, d]),
  );
  const hasRunningRun =
    state.jobRunning ||
    runs.some((r) => r.status === "running" || r.status === "undo_running");

  const protocolReady =
    state.workflow.kind === "gmail" || state.workflow.kind === "protocol";
  const syntheticOnly =
    state.workflow.kind === "synthetic"
      ? Boolean(state.workflow.view.synthetic) || synthetic
      : synthetic;
  const gmailPreview =
    state.workflow.kind === "gmail" ? state.workflow.preview : null;
  const legacyView =
    state.workflow.kind === "synthetic" ? state.workflow.view : null;
  const needsRulesFirst = !hasLocalRules && !state.archiveUnmatched;

  const activePlan = planOf(state.workflow);

  const runVersion = [
    ...runs.map((r) => `${r.id}${r.status}`),
    JSON.stringify([activeView?.read_state, legacyView?.read_state]),
    ...(legacyView?.runs ?? []).map(
      (r) => `${r.id}${r.status}${r.batches}${r.undo_requested}`,
    ),
  ].join();
  const { clearPreviews } = state;
  useEffect(clearPreviews, [clearPreviews, listOpened]);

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
            disabled={state.busy}
            onClick={() => void state.stopActiveRun()}
          >
            <Square size={14} />
            {t("Stop", "Stoppen")}
          </Action>
        </Notice>
      )}
      {state.error && <Notice error>{state.error}</Notice>}
      {state.message && (
        <Notice>
          <CheckCircle2 size={16} />
          <span>{state.message}</span>
        </Notice>
      )}

      {listScope ? (
        <ListCleanupPanel
          key={listOpened}
          account={account}
          scope={listScope}
          version={`${refresh} ${runVersion}`}
          plan={activePlan}
          needsRulesFirst={!hasLocalRules}
          blocked={hasRunningRun || state.workflow.kind === "loading"}
          busy={state.busy}
          confirmed={state.confirmed}
          readUndo={state.readUndo}
          withoutUndo={state.withoutUndo}
          liveWrites={liveWrites}
          syntheticOnly={syntheticOnly}
          onLeave={() => {
            state.clearPreviews();
            onLeaveListScope();
          }}
          onPreview={(options) => void state.runPreview(options)}
          onConfirm={state.runConfirm}
          onConfirmedChange={state.setConfirmed}
          onWithoutUndoChange={state.setWithoutUndo}
          onClearPreview={state.clearPreviews}
          onGoRules={onGoRules}
          onOpenWriteMode={onOpenWriteMode}
        />
      ) : (
        <BacklogPreviewPanel
          isGmail={state.isGmail}
          workflow={state.workflow}
          activePlan={activePlan}
          gmailPreview={gmailPreview}
          scope={state.scope}
          protectFlagged={state.protectFlagged}
          archiveUnmatched={state.archiveUnmatched}
          needsRulesFirst={needsRulesFirst}
          hasRunningRun={hasRunningRun}
          busy={state.busy}
          liveWrites={liveWrites}
          syntheticOnly={syntheticOnly}
          groupFilter={state.groupFilter}
          confirmed={state.confirmed}
          labelPreview={state.labelPreview}
          labelConfirmed={state.labelConfirmed}
          onScopeChange={state.setScope}
          onProtectFlaggedChange={state.setProtectFlagged}
          onArchiveUnmatchedChange={state.setArchiveUnmatched}
          onGroupFilterChange={state.setGroupFilter}
          onConfirmedChange={state.setConfirmed}
          onLabelConfirmedChange={state.setLabelConfirmed}
          onCancelLabelPreview={() => state.setLabelPreview(null)}
          onGoRules={onGoRules}
          onRefresh={state.refreshNow}
          onPreview={() => void state.runPreview()}
          onConfirm={() => void state.runConfirm()}
          onClearPreviews={state.clearPreviews}
          onPreviewMissingLabels={() => void state.previewMissingLabels()}
          onConfirmMissingLabels={() => void state.confirmMissingLabels()}
          onOpenWriteMode={onOpenWriteMode}
        />
      )}

      <BacklogRunsSection
        account={account}
        backlogKind={state.backlogKind}
        runs={runs}
        summaries={summaries}
        deadlines={deadlines}
        closable={closable}
        readStates={activeView?.read_state ?? {}}
        running={hasRunningRun}
        legacyView={legacyView}
        busy={state.busy}
        onBusy={state.setBusy}
        onError={state.setError}
        onMessage={state.setMessage}
        onReload={state.load}
        onStopActiveRun={() => void state.stopActiveRun()}
        onOpenUndoModal={(runId, part) =>
          void state.openUndoModal(runId, part)
        }
        onOpenCloseModal={(runId) => void state.openCloseModal(runId)}
        onResumeDemo={(runId) => void state.resumeDemo(runId)}
        onOpenResumeModal={(modal) => {
          state.setRunModalConfirmed(false);
          state.setRunModal(modal);
        }}
        onLegacyView={(next) =>
          state.setWorkflow((prev) => ({
            kind: "synthetic",
            view: next,
            preview: prev.kind === "synthetic" ? prev.preview : null,
          }))
        }
      />

      {state.workflow.kind !== "loading" &&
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
        runModal={state.runModal}
        confirmed={state.runModalConfirmed}
        busy={state.busy}
        liveWrites={liveWrites}
        syntheticOnly={syntheticOnly}
        onConfirmedChange={state.setRunModalConfirmed}
        onClose={() => {
          state.setRunModal(null);
          state.setRunModalConfirmed(false);
        }}
        onOpenWriteMode={onOpenWriteMode}
        onExecute={() => void state.executeRunModal()}
      />
    </div>
  );
}
