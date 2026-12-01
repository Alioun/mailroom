import { useCallback, useContext, useEffect, useRef, useState } from "react";
import { CheckCircle2, FolderPlus, RefreshCw, ShieldAlert } from "lucide-react";
import { ApiError } from "../../api";
import type { Account, AccountStatus } from "../../api";
import {
  folderCommand,
  folderPreview,
  folderReconcile,
  folderStatus,
} from "../../folder-provisioning-api";
import type { FolderPreview, FolderView } from "../../folder-provisioning-api";
import { formatNumber } from "../format";
import { localizedError } from "../status-labels";
import {
  Action,
  Busy,
  CheckField,
  Choice,
  Empty,
  LanguageContext,
  Notice,
  StatusBadge,
  useCopy,
} from "../components";

export function FoldersPanel({
  account,
  liveWrites,
  liveJob,
  synthetic = false,
  onOpenWriteMode,
}: {
  account: Account;
  liveWrites: boolean;
  liveJob: AccountStatus["job"];
  synthetic?: boolean;
  onOpenWriteMode: () => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const [view, setView] = useState<FolderView | null>(null);
  const [preview, setPreview] = useState<FolderPreview | null>(null);
  const [intent, setIntent] = useState<"sort" | "archive_unmatched">("sort");
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [unavailable, setUnavailable] = useState(synthetic);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const jobRunning = liveJob?.progress.state === "running";
  const reloadTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    return () => {
      if (reloadTimer.current !== null) clearTimeout(reloadTimer.current);
    };
  }, []);

  const load = useCallback(async () => {
    if (synthetic) {
      setUnavailable(true);
      return;
    }
    setError("");
    try {
      const next = await folderStatus(account.id);
      setView(next);
      setUnavailable(false);
    } catch (err) {
      if (!jobRunning && err instanceof ApiError && err.status === 403) {
        setUnavailable((prev) => (view ? prev : true));
      } else if (!jobRunning) {
        setError(
          localizedError(
            err,
            t,
            t(
              "Could not inspect folder setup status.",
              "Status der Ordneranlage konnte nicht geladen werden.",
            ),
          ),
        );
      }
    }
  }, [account.id, jobRunning, synthetic, t]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    if (!jobRunning || synthetic) return;
    const timer = setInterval(() => void load(), 2000);
    return () => clearInterval(timer);
  }, [jobRunning, synthetic, load]);

  async function runPreview() {
    setBusy(true);
    setError("");
    setMessage("");
    setConfirmed(false);
    try {
      setPreview(await folderPreview(account.id, intent));
    } catch (err) {
      setError(
        localizedError(
          err,
          t,
          t(
            "Could not preview folders. Make sure local rules are saved and pass validation, and the server is reachable.",
            "Ordnervorschau fehlgeschlagen. Prüfe, ob lokale Regeln gespeichert und gültig sind und der Server erreichbar ist.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  async function confirmCreate() {
    if (!preview || !confirmed) return;
    setBusy(true);
    setError("");
    setMessage("");
    try {
      await folderCommand(account.id, {
        action: "confirm",
        receipt: preview.receipt,
        confirmed: true,
        intent,
      });
      setPreview(null);
      setConfirmed(false);
      setMessage(
        t(
          "Folder creation started. Status refreshes automatically as folders are verified.",
          "Ordnererstellung gestartet. Der Status aktualisiert sich automatisch nach der Prüfung.",
        ),
      );
      if (reloadTimer.current !== null) clearTimeout(reloadTimer.current);
      reloadTimer.current = setTimeout(() => void load(), 1200);
    } catch (err) {
      setError(
        liveWrites
          ? localizedError(
              err,
              t,
              t(
                "Folder creation was refused or interrupted. Refresh status before retrying.",
                "Ordnererstellung wurde abgelehnt oder unterbrochen. Aktualisiere den Stand vor einem neuen Versuch.",
              ),
            )
          : t(
              "Live writes are locked in Read-only mode. Enable Live writes first.",
              "Änderungen beim Anbieter sind im Nur-Lese-Modus gesperrt. Aktiviere zuerst Live-Schreibzugriff.",
            ),
      );
    } finally {
      setBusy(false);
    }
  }

  if (synthetic || (unavailable && !view)) {
    return (
      <Empty
        title={t(
          "Live folder creation unavailable",
          "Live-Ordneranlage nicht verfügbar",
        )}
      >
        {synthetic
          ? t(
              "Demo accounts use invented local data and cannot create folders on a live mail server. Edit rules, simulate sorting, or test backlog moves locally instead.",
              "Demo-Konten nutzen fiktive lokale Daten und können keine Ordner auf einem Live-Mailserver anlegen. Prüfe Regeln oder teste Bestandssortierungen stattdessen lokal.",
            )
          : t(
              "Connect a mailbox.org vault account to check missing folders and create them.",
              "Verbinde ein mailbox.org-Tresorkonto, um fehlende Zielordner zu prüfen und anzulegen.",
            )}
      </Empty>
    );
  }

  const missingEntries =
    preview?.operation.plan.entries.filter((e) => e.existing === null) ?? [];

  return (
    <div className="page-stack">
      {!liveWrites && (
        <Notice tone="info">
          <ShieldAlert size={16} />
          <span>
            {t(
              "Read-only mode is active. You can preview missing folders now; creating them requires enabling Live writes.",
              "Der Nur-Lese-Modus ist aktiv. Du kannst fehlende Ordner sofort prüfen; zum Anlegen aktiviere Live-Schreibzugriff.",
            )}
          </span>
          <Action size="compact" tone="warning" onClick={onOpenWriteMode}>
            {t("Enable live writes", "Live-Schreibzugriff aktivieren")}
          </Action>
        </Notice>
      )}
      {error && <Notice error>{error}</Notice>}
      {message && (
        <Notice live>
          <CheckCircle2 size={16} />
          <span>{message}</span>
        </Notice>
      )}
      <section className="panel">
        <div className="section-heading">
          <div>
            <h2>{t("Create missing rule folders", "Fehlende Zielordner anlegen")}</h2>
            <p className="muted">
              {t(
                "Compare folders required by your saved rules against your live mailbox and create only what is missing.",
                "Vergleiche die Zielordner deiner gespeicherten Regeln mit dem Postfach und lege nur fehlende Ordner an.",
              )}
            </p>
          </div>
          <Action onClick={() => void load()} disabled={busy}>
            <RefreshCw size={15} />
            {t("Refresh", "Aktualisieren")}
          </Action>
        </div>
        <div className="toolbar">
          <Choice
            label={t("Folder intent", "Ordnerzweck")}
            value={intent}
            onChange={(value) => {
              if (value === "sort" || value === "archive_unmatched") {
                setIntent(value);
                setPreview(null);
              }
            }}
            options={[
              {
                value: "sort",
                label: t("Rule target folders", "Zielordner der Regeln"),
              },
              {
                value: "archive_unmatched",
                label: t(
                  "Archive/<year> unmatched folders",
                  "Archive/<Jahr> für nicht zugeordnete Mail",
                ),
              },
            ]}
          />
          <Action
            primary
            onClick={() => void runPreview()}
            disabled={busy || jobRunning}
          >
            {busy ? (
              <Busy>{t("Checking folders…", "Ordner werden geprüft…")}</Busy>
            ) : (
              <>
                <FolderPlus size={15} />
                {t("Preview missing folders", "Fehlende Ordner prüfen")}
              </>
            )}
          </Action>
        </div>
        {preview && (
          <div className="subpanel">
            <h3>
              {t("Folder creation plan", "Plan zur Ordnererstellung")} ·{" "}
              {formatNumber(missingEntries.length, language)}{" "}
              {t("missing", "fehlend")}
            </h3>
            {missingEntries.length === 0 ? (
              <p className="muted">
                {t(
                  "All target folders already exist on the server.",
                  "Alle Zielordner existieren bereits auf dem Server.",
                )}
              </p>
            ) : (
              <>
                <ul className="evidence-list">
                  {preview.operation.plan.entries.map((entry) => (
                    <li key={entry.name.wire}>
                      <code>{entry.name.decoded}</code> ·{" "}
                      {entry.existing
                        ? t("Already exists", "Bereits vorhanden")
                        : entry.role === "ancestor"
                          ? t("Will create parent", "Überordner wird angelegt")
                          : t("Will create target", "Zielordner wird angelegt")}
                    </li>
                  ))}
                </ul>
                <CheckField checked={confirmed} onChange={setConfirmed}>
                  {t(
                    "I reviewed the exact folder list above and want to create these folders on the mail server.",
                    "Ich habe die genaue Ordnerliste oben geprüft und möchte diese Ordner auf dem Mailserver anlegen.",
                  )}
                </CheckField>
                <div className="actions">
                  <Action onClick={() => setPreview(null)} disabled={busy}>
                    {t("Cancel", "Abbrechen")}
                  </Action>
                  {!liveWrites ? (
                    <Action tone="warning" onClick={onOpenWriteMode}>
                      <ShieldAlert size={15} />
                      {t("Enable live writes to create", "Live-Schreibzugriff aktivieren")}
                    </Action>
                  ) : (
                    <Action
                      primary
                      disabled={!confirmed || busy}
                      onClick={() => void confirmCreate()}
                    >
                      <FolderPlus size={15} />
                      {t("Create folders", "Ordner anlegen")}
                    </Action>
                  )}
                </div>
              </>
            )}
          </div>
        )}
      </section>
      {view && view.journal.history.length > 0 && (
        <section className="panel">
          <h2>{t("Folder operation history", "Verlauf der Ordneranlage")}</h2>
          <div className="table-scroll" tabIndex={0}>
            <table>
              <thead>
                <tr>
                  <th scope="col">{t("Targets", "Zielordner")}</th>
                  <th scope="col">{t("Status", "Status")}</th>
                  <th scope="col" className="numeric">{t("Folders", "Ordner")}</th>
                  <th scope="col">{t("Action", "Aktion")}</th>
                </tr>
              </thead>
              <tbody>
                {view.journal.history.map((op) => (
                  <tr key={op.id}>
                    <td>
                      {op.plan.logical_leaves.slice(0, 2).join(", ") ||
                        t("Folder batch", "Ordnerpaket")}
                      {op.plan.logical_leaves.length > 2
                        ? ` (+${formatNumber(op.plan.logical_leaves.length - 2, language)})`
                        : ""}
                    </td>
                    <td>
                      <StatusBadge status={op.status} />
                    </td>
                    <td className="numeric">
                      {formatNumber(op.plan.entries.length, language)}
                    </td>
                    <td>
                      <div className="cell-actions">
                        {(op.status === "uncertain" ||
                          op.status === "stopped") && (
                          <Action
                            size="compact"
                            disabled={busy}
                            onClick={async () => {
                              setBusy(true);
                              setError("");
                              try {
                                setView(
                                  await folderReconcile(account.id, op.id),
                                );
                                setMessage(
                                  t(
                                    "Folder operation reconciled against live server.",
                                    "Ordnervorgang mit dem Server abgeglichen.",
                                  ),
                                );
                              } catch (err) {
                                setError(
                                  localizedError(
                                    err,
                                    t,
                                    t(
                                      "Reconciliation failed. Check connectivity and try again.",
                                      "Abgleich fehlgeschlagen. Prüfe die Verbindung und versuche es erneut.",
                                    ),
                                  ),
                                );
                              } finally {
                                setBusy(false);
                              }
                            }}
                          >
                            {t("Reconcile", "Abgleichen")}
                          </Action>
                        )}
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      )}
    </div>
  );
}
