import { useContext } from "react";
import { ShieldAlert } from "lucide-react";
import type {
  ClosePreview,
  GmailUndo,
  ProtocolUndo,
  ReadSkip,
  ReadUndo,
  UndoPart,
  UndoSkip,
} from "../../backlog-api";
import { formatNumber } from "../format";
import { readSkipLabel, undoSkipLabel } from "../status-labels";
import {
  Action,
  Busy,
  CheckField,
  LanguageContext,
  Modal,
  Notice,
  Stat,
  StatusBadge,
  useCopy,
} from "../components";
import { MessageTable, deliveredOf, subjectOf } from "./MessageTable";

/** Rows the dialog can show without slowing down. */
const LISTED = 2_000;

export type PendingRunModal =
  | {
      kind: "undo";
      runId: string;
      preview: ProtocolUndo | GmailUndo;
      /** Afterwards the read state can no longer be undone. */
      endsReadUndo: boolean;
    }
  | { kind: "undo_read"; runId: string; preview: ReadUndo }
  | { kind: "resume"; runId: string; mode: "resume" }
  | { kind: "resume"; runId: string; mode: "resume_undo"; part: UndoPart }
  | { kind: "close"; runId: string; preview: ClosePreview };

export function BacklogRunModal({
  runModal,
  confirmed,
  busy,
  liveWrites,
  syntheticOnly,
  onConfirmedChange,
  onClose,
  onOpenWriteMode,
  onExecute,
}: {
  runModal: PendingRunModal | null;
  confirmed: boolean;
  busy: boolean;
  liveWrites: boolean;
  syntheticOnly: boolean;
  onConfirmedChange: (value: boolean) => void;
  onClose: () => void;
  onOpenWriteMode: () => void;
  onExecute: () => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const undo =
    runModal?.kind === "undo" || runModal?.kind === "undo_read"
      ? runModal
      : null;
  const reasons =
    undo && "skipped" in undo.preview
      ? Object.entries(undo.preview.skipped)
      : [];
  const skipped = reasons.map(([reason, count]): [string, number] => [
    undo?.kind === "undo_read"
      ? readSkipLabel(reason as ReadSkip, t)
      : undoSkipLabel(reason as UndoSkip, t),
    count,
  ]);
  const affected = undo?.preview.messages ?? [];
  const heldByOtherRun = reasons.some(
    ([reason]) => reason === "unfinished" || reason === "changed_again",
  );
  const conflicts =
    undo?.kind === "undo"
      ? undo.preview.conflicts
      : skipped.reduce((sum, [, count]) => sum + count, 0);
  const nothingToUndo =
    undo !== null &&
    (undo.kind === "undo" ? undo.preview.reverse : undo.preview.messages)
      .length === 0;

  return (
    <Modal
      open={runModal !== null}
      onOpenChange={(open) => {
        if (!busy && !open) onClose();
      }}
      title={
        runModal?.kind === "undo"
          ? t("Confirm conditional undo", "Bedingte Rücknahme bestätigen")
          : runModal?.kind === "undo_read"
            ? t("Undo read state", "Lesestatus zurücknehmen")
            : runModal?.kind === "close"
              ? t("Close and compact backlog run", "Bestandslauf abschließen")
              : runModal?.mode === "resume_undo"
                ? t("Resume interrupted undo", "Unterbrochene Rücknahme fortsetzen")
                : t("Resume stopped backlog run", "Angehaltenen Lauf fortsetzen")
      }
    >
      {runModal && (
        <div className="page-stack">
          {undo && (
            <>
              {undo.kind === "undo" && (
                <div className="stats compact">
                  <Stat
                    label={t("Reverse batches", "Rücknahme-Stapel")}
                    value={formatNumber(undo.preview.reverse.length, language)}
                  />
                  <Stat
                    label={t("Conflicts skipped", "Übersprungene Konflikte")}
                    value={formatNumber(conflicts, language)}
                  />
                </div>
              )}
              {skipped.length > 0 && (
                <ul className="evidence-list">
                  {skipped.map(([reason, count]) => (
                    <li key={reason}>
                      {reason}: {formatNumber(count, language)}
                    </li>
                  ))}
                </ul>
              )}
              {nothingToUndo ? (
                <p>
                  {undo.kind === "undo"
                    ? t(
                        "There is nothing to undo. All messages of this run stay where they are.",
                        "Es gibt nichts zurückzunehmen. Alle Nachrichten dieses Laufs bleiben, wo sie sind.",
                      )
                    : t(
                        "There is nothing to undo. The read state of all messages of this run stays as it is.",
                        "Es gibt nichts zurückzunehmen. Der Lesestatus aller Nachrichten dieses Laufs bleibt, wie er ist.",
                      )}
                </p>
              ) : (
                <>
                  {undo.kind === "undo" && undo.endsReadUndo && (
                    <Notice tone="warning">
                      <span>
                        {t(
                          "After this you can no longer undo the read state. If you want to undo both, start with the read state.",
                          "Danach kannst du den Lesestatus nicht mehr zurücknehmen. Willst du beides zurücknehmen, beginne mit dem Lesestatus.",
                        )}
                      </span>
                    </Notice>
                  )}
                  {conflicts > 0 && (
                    <Notice tone="warning">
                      <span>
                        {t(
                          "You can undo this run only once. The skipped messages then stay as they are.",
                          "Du kannst diesen Lauf nur einmal zurücknehmen. Die übersprungenen Nachrichten bleiben dann, wie sie sind.",
                        )}
                        {heldByOtherRun &&
                          ` ${t(
                            "To include those another run holds, finish or undo that run first.",
                            "Sollen auch die Nachrichten aus dem anderen Lauf dabei sein, schließe ihn zuerst ab oder nimm ihn zurück.",
                          )}`}
                      </span>
                    </Notice>
                  )}
                  <section className="page-section">
                    <h3>
                      {t("Messages to undo", "Betroffene Nachrichten")}{" "}
                      <span className="count">
                        {formatNumber(affected.length, language)}
                      </span>
                    </h3>
                    <MessageTable
                      column={t("Delivered", "Zugestellt")}
                      rows={affected.slice(0, LISTED).map((m, key) => ({
                        key,
                        subject:
                          m.subject === null
                            ? t("Unknown subject", "Unbekannter Betreff")
                            : subjectOf({ subject: m.subject }, t),
                        detail: m.sender,
                        value: deliveredOf(m, language, t),
                      }))}
                    />
                    {affected.length > LISTED && (
                      <p className="help">
                        {t(
                          `Only the first ${formatNumber(LISTED, language)} messages are listed. Undo covers all of them.`,
                          `Die Liste zeigt nur die ersten ${formatNumber(LISTED, language)} Nachrichten. Die Rücknahme umfasst alle.`,
                        )}
                      </p>
                    )}
                  </section>
                  {undo.kind === "undo" && (
                    <p className="help">{undo.preview.limitations}</p>
                  )}
                  <CheckField checked={confirmed} onChange={onConfirmedChange}>
                    {undo.kind === "undo"
                      ? t(
                          "Move unchanged messages from this run back to their recorded source folders/labels.",
                          "Unveränderte Nachrichten dieses Laufs in ihre ursprünglichen Ordner/Labels zurückbewegen.",
                        )
                      : t(
                          "Mark unchanged messages from this run as unread again.",
                          "Unveränderte Nachrichten dieses Laufs wieder als ungelesen markieren.",
                        )}
                  </CheckField>
                </>
              )}
            </>
          )}
          {runModal.kind === "resume" && (
            <>
              <p className="muted">
                {runModal.mode === "resume_undo"
                  ? t(
                      `Continue undoing remaining batches for run ${runModal.runId.slice(0, 8)}.`,
                      `Verbleibende Rücknahme-Stapel für Lauf ${runModal.runId.slice(0, 8)} fortsetzen.`,
                    )
                  : t(
                      `Continue sorting remaining batches for run ${runModal.runId.slice(0, 8)}.`,
                      `Verbleibende Sortier-Stapel für Lauf ${runModal.runId.slice(0, 8)} fortsetzen.`,
                    )}
              </p>
              <CheckField checked={confirmed} onChange={onConfirmedChange}>
                {t(
                  "I want to continue executing this journaled run on my mail account.",
                  "Ich möchte diesen protokollierten Lauf auf meinem Mailkonto fortsetzen.",
                )}
              </CheckField>
            </>
          )}
          {runModal.kind === "close" && (
            <>
              <p className="muted">
                {t(
                  "Closing compacts this run into a summary and ends its local undo journal.",
                  "Abschließen verdichtet diesen Lauf zu einer Zusammenfassung und beendet das lokale Rücknahmeprotokoll.",
                )}
              </p>
              <p className="help">
                {t("Reason", "Grund")}:{" "}
                <StatusBadge status={runModal.preview.reason} />
              </p>
              <CheckField checked={confirmed} onChange={onConfirmedChange}>
                {t(
                  "Close this run and remove its detailed undo journal.",
                  "Diesen Lauf abschließen und das detaillierte Rücknahmeprotokoll entfernen.",
                )}
              </CheckField>
            </>
          )}
          <div className="dialog-actions">
            <Action onClick={onClose} disabled={busy}>
              {nothingToUndo
                ? t("Close", "Schließen")
                : t("Cancel", "Abbrechen")}
            </Action>
            {nothingToUndo ? null : !liveWrites &&
              !syntheticOnly &&
              runModal.kind !== "close" ? (
              <Action tone="warning" onClick={onOpenWriteMode}>
                <ShieldAlert size={15} />
                {t("Enable live writes", "Live-Schreibzugriff aktivieren")}
              </Action>
            ) : (
              <Action
                tone={runModal.kind === "close" ? "warning" : "primary"}
                disabled={!confirmed || busy}
                onClick={onExecute}
              >
                {busy ? (
                  <Busy>{t("Working…", "Wird ausgeführt…")}</Busy>
                ) : undo ? (
                  t("Start undo", "Rücknahme starten")
                ) : runModal.kind === "close" ? (
                  t("Close run", "Lauf abschließen")
                ) : (
                  t("Continue", "Fortsetzen")
                )}
              </Action>
            )}
          </div>
        </div>
      )}
    </Modal>
  );
}
