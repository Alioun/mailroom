import { useCallback, useContext, useEffect, useRef, useState } from "react";
import {
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  Download,
  FileText,
  RefreshCw,
  Send,
  ShieldAlert,
} from "lucide-react";
import {
  acquireInvoice,
  openInvoices,
  previewInvoice,
  recoverInvoice,
  resolveInvoice,
  sendInvoice,
} from "../invoices-api";
import type { InvoicePreview, InvoiceView } from "../invoices-api";
import type { Account } from "../api";
import { invoiceRoleText, localizedError } from "./status-labels";
import { formatNumber, pluralCount } from "./format";
import {
  Action,
  Busy,
  CheckField,
  Choice,
  Details,
  Empty,
  LanguageContext,
  Modal,
  Notice,
  RequiresLocalRules,
  Stat,
  StatusBadge,
  useCopy,
} from "./components";

export function Invoices({
  account,
  active = true,
  refresh = 0,
  synthetic = false,
  liveWrites,
  onOpenWriteMode,
  hasLocalRules,
  onGoRules,
}: {
  account: Account;
  active?: boolean;
  refresh?: number;
  synthetic?: boolean;
  liveWrites: boolean;
  onOpenWriteMode: () => void;
  hasLocalRules?: boolean;
  onGoRules?: () => void;
}) {
  const t = useCopy();
  const tRef = useRef(t);
  tRef.current = t;
  const language = useContext(LanguageContext);
  const [view, setView] = useState<InvoiceView | null>(null);
  const [target, setTarget] = useState("");
  const [preview, setPreview] = useState<InvoicePreview | null>(null);
  const [previewRow, setPreviewRow] = useState<
    InvoiceView["report"]["rows"][number] | null
  >(null);
  const [confirmed, setConfirmed] = useState(false);
  const [page, setPage] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const lastLoadedKey = useRef("");

  useEffect(() => {
    setTarget("");
    setPreview(null);
    setPreviewRow(null);
    setConfirmed(false);
    setPage(0);
    setError("");
    setMessage("");
    lastLoadedKey.current = "";
  }, [account.id]);

  const load = useCallback(async () => {
    setError("");
    if (hasLocalRules === false) {
      setView(null);
      return;
    }
    try {
      const next = await openInvoices(account.id);
      setView(next);
      setTarget((cur) =>
        next.targets.includes(cur) ? cur : (next.targets[0] ?? ""),
      );
    } catch (err) {
      setError(
        localizedError(
          err,
          tRef.current,
          tRef.current(
            "Could not load invoice report. Scan your mailbox and save local rules first.",
            "Rechnungsbericht konnte nicht geladen werden. Erfasse zuerst das Postfach und speichere lokale Regeln.",
          ),
        ),
      );
    }
  }, [account.id, hasLocalRules]);

  const loadKey = `${account.id}:${refresh}:${String(hasLocalRules)}`;
  useEffect(() => {
    if (!active) return;
    if (lastLoadedKey.current === loadKey) return;
    lastLoadedKey.current = loadKey;
    void load();
  }, [active, loadKey, load]);

  async function acquire(selection: string) {
    setBusy(true);
    setError("");
    setMessage("");
    try {
      setView(await acquireInvoice(account.id, selection));
      setMessage(
        t(
          "Original message fetched read-only. Attachments updated.",
          "Originalnachricht schreibgeschützt abgerufen. Anhänge wurden aktualisiert.",
        ),
      );
    } catch (err) {
      setError(
        localizedError(
          err,
          t,
          t(
            "Could not read original message from your mail server.",
            "Originalnachricht konnte nicht vom Mailserver gelesen werden.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  async function openPreview(row: InvoiceView["report"]["rows"][number]) {
    if (!target) {
      setError(
        t(
          "Define an accounting target (e.g. Qonto) in Rules & deploy before sending invoices.",
          "Definiere zuerst ein Buchhaltungsziel (z. B. Qonto) unter Regeln & Bereitstellung.",
        ),
      );
      return;
    }
    setBusy(true);
    setError("");
    setConfirmed(false);
    try {
      const mode = view?.synthetic ? undefined : "smtp";
      const nextPreview = await previewInvoice(
        account.id,
        row.id,
        target,
        mode,
      );
      setPreview(nextPreview);
      setPreviewRow(row);
    } catch (err) {
      setError(
        localizedError(
          err,
          t,
          t(
            "Could not preview invoice send-on. Fetch the original message first.",
            "Versandvorschau fehlgeschlagen. Rufe zuerst das Original ab.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  async function confirmSend() {
    if (!preview || !confirmed) return;
    setBusy(true);
    setError("");
    setMessage("");
    try {
      const next = await sendInvoice(account.id, preview);
      setView(next);
      const latest = next.sends[next.sends.length - 1];
      setPreview(null);
      setPreviewRow(null);
      setConfirmed(false);
      if (latest?.status === "completed") {
        setMessage(
          t(
            "Invoice accepted by outgoing mail server. Accounting-tool processing remains separate from email delivery.",
            "Rechnung vom Postausgangsserver angenommen. Die Verarbeitung im Buchhaltungstool erfolgt getrennt.",
          ),
        );
      } else if (latest?.status === "not_sent") {
        setError(
          t(
            "The outgoing mail server rejected the message before delivery. Nothing was sent.",
            "Der Postausgangsserver hat die Nachricht vor dem Versand abgelehnt. Nichts wurde gesendet.",
          ),
        );
      } else if (latest?.status === "uncertain") {
        setError(
          t(
            "Email delivery outcome is uncertain. Check your Sent folder or accounting inbox, then resolve the entry below without retrying blindly.",
            "Das Versandergebnis ist unklar. Prüfe deinen Gesendet-Ordner oder die Buchhaltung und kläre den Eintrag unten ohne blinden Neuversuch.",
          ),
        );
      } else {
        setMessage(
          t(
            "Invoice send recorded. Check the send history below for current status.",
            "Rechnungsversand erfasst. Prüfe den Versandverlauf unten.",
          ),
        );
      }
    } catch (err) {
      setError(
        localizedError(
          err,
          t,
          t(
            "Invoice send-on failed or was refused. Check the send history before retrying.",
            "Rechnungsversand fehlgeschlagen oder abgelehnt. Prüfe den Verlauf vor einem neuen Versuch.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  const perPage = 25;
  const rows = view?.report.rows ?? [];
  const pages = Math.max(1, Math.ceil(rows.length / perPage));
  const currentPage = Math.min(page, pages - 1);
  const visibleRows = rows.slice(
    currentPage * perPage,
    (currentPage + 1) * perPage,
  );

  return (
    <div className="page-stack">
      {!liveWrites && !synthetic && !view?.synthetic && hasLocalRules !== false && (
        <Notice tone="info">
          <ShieldAlert size={16} />
          <span>
            {t(
              "Read-only mode is active. Inspecting candidates, fetching originals, previewing sends, and resolving uncertain entries work now; sending invoices requires Live writes.",
              "Der Nur-Lese-Modus ist aktiv. Prüfen, Originale laden, Versandvorschau und Klärung unklarer Einträge funktionieren sofort; der Versand erfordert Live-Schreibzugriff.",
            )}
          </span>
          <Action size="compact" tone="warning" onClick={onOpenWriteMode}>
            {t("Enable live writes", "Live-Schreibzugriff aktivieren")}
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
      {hasLocalRules === false ? (
        <RequiresLocalRules onGoRules={onGoRules} />
      ) : (
      <section className="panel">
        <div className="section-heading">
          <div>
            <h2>
              {t(
                "Missed-invoice review & send-on",
                "Rechnungsprüfung & Weiterleitung",
              )}
            </h2>
            <p className="muted">
              {t(
                "Inspect business invoice candidates, verify attachments read-only, and send approved originals to your accounting target (such as Qonto) without duplicate copies.",
                "Prüfe geschäftliche Rechnungskandidaten, verifiziere Anhänge nur lesend und leite freigegebene Originale ohne Duplikate an dein Buchhaltungsziel (z. B. Qonto) weiter.",
              )}
            </p>
          </div>
          <Action
            onClick={() => {
              lastLoadedKey.current = loadKey;
              void load();
            }}
            disabled={busy}
          >
            <RefreshCw size={15} />
            {t("Refresh", "Aktualisieren")}
          </Action>
        </div>
        {view ? (
          <>
            <div className="stats compact">
              <Stat
                label={t("Candidates", "Kandidaten")}
                value={formatNumber(view.report.count, language)}
              />
              <Stat
                label={t("Eligible business", "Geschäftlich geeignet")}
                value={formatNumber(view.report.eligible_business, language)}
              />
              <Stat
                label={t("Unresolved", "Ungeklärt")}
                value={formatNumber(view.report.unresolved, language)}
              />
              <Stat
                label={t("Recorded sends", "Erfasste Sendungen")}
                value={formatNumber(view.sends.length, language)}
              />
            </div>
            {view.targets.length > 0 ? (
              <div className="toolbar">
                <Choice
                  fieldLabel={t("Accounting target", "Buchhaltungsziel")}
                  label={t("Accounting target", "Buchhaltungsziel")}
                  value={target}
                  onChange={setTarget}
                  options={view.targets.map((name) => ({
                    value: name,
                    label: name,
                  }))}
                />
              </div>
            ) : (
              <Notice tone="warning">
                <span>
                  {t(
                    "No accounting targets are configured in your local rules yet. Add a target (e.g. Qonto) in Rules & deploy to enable send-on.",
                    "In deinen lokalen Regeln ist noch kein Buchhaltungsziel konfiguriert. Füge ein Ziel (z. B. Qonto) unter Regeln & Bereitstellung hinzu.",
                  )}
                </span>
                {onGoRules && (
                  <Action size="compact" onClick={onGoRules}>
                    {t("Open Rules & deploy", "Regeln & Bereitstellung öffnen")}
                  </Action>
                )}
              </Notice>
            )}
            {rows.length === 0 ? (
              <Empty
                headingLevel={3}
                title={t(
                  "No missed invoices found",
                  "Keine fehlenden Rechnungen gefunden",
                )}
              >
                {t(
                  "Messages matching your business invoice criteria will appear here after scanning.",
                  "Nachrichten, die deinen Kriterien für Geschäftsrechnungen entsprechen, erscheinen hier nach der Erfassung.",
                )}
              </Empty>
            ) : (
              <>
                <div className="table-scroll" tabIndex={0}>
                  <table>
                    <thead>
                      <tr>
                        <th scope="col">{t("Sender", "Absender")}</th>
                        <th scope="col">{t("Subject & evidence", "Betreff & Nachweis")}</th>
                        <th scope="col">{t("Role", "Rolle")}</th>
                        <th scope="col">{t("Actions", "Aktionen")}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {visibleRows.map((row) => {
                        const roleMeta = invoiceRoleText(row.role, t);
                        const evidenceSummary =
                          row.evidence.kind === "known"
                            ? `${pluralCount(row.evidence.attachments.length, language, "attachment", "attachments", "Anhang", "Anhänge")} (${row.evidence.attachments.map((a) => `${a.name} · ${a.media_type}`).join(", ") || row.evidence.body})`
                            : row.evidence.kind === "filename_hint"
                              ? `${t("Filename hints", "Dateinamen-Hinweise")}: ${row.evidence.names.join(", ")}`
                              : t(
                                  "Header only — fetch original to inspect attachments",
                                  "Nur Kopfzeilen — Original laden, um Anhänge zu prüfen",
                                );
                        return (
                          <tr key={row.id}>
                            <td>
                              <strong>{row.sender}</strong>
                            </td>
                            <td>
                              <div>{row.subject}</div>
                              <small className="muted">{evidenceSummary}</small>
                            </td>
                            <td>
                              <StatusBadge
                                status={row.role}
                                label={roleMeta.label}
                                tone={roleMeta.tone}
                              />
                            </td>
                            <td>
                              <div className="cell-actions">
                                {row.evidence.kind !== "known" && (
                                  <Action
                                    size="compact"
                                    disabled={busy}
                                    onClick={() => void acquire(row.id)}
                                  >
                                    <Download size={14} />
                                    {t("Fetch original", "Original laden")}
                                  </Action>
                                )}
                                <Action
                                  size="compact"
                                  primary
                                  disabled={
                                    busy || !row.send_available || !target
                                  }
                                  onClick={() => void openPreview(row)}
                                >
                                  <Send size={14} />
                                  {t("Preview send", "Versand prüfen")}
                                </Action>
                              </div>
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>
                {rows.length > perPage && (
                  <div className="pagination">
                    <span className="muted">
                      {formatNumber(currentPage * perPage + 1, language)}–
                      {formatNumber(
                        Math.min((currentPage + 1) * perPage, rows.length),
                        language,
                      )}{" "}
                      / {formatNumber(rows.length, language)}
                    </span>
                    <div>
                      <Action
                        size="compact"
                        aria-label={t("Previous page", "Vorherige Seite")}
                        disabled={currentPage === 0}
                        onClick={() => setPage(currentPage - 1)}
                      >
                        <ChevronLeft size={16} />
                      </Action>
                      <span>
                        {formatNumber(currentPage + 1, language)} /{" "}
                        {formatNumber(pages, language)}
                      </span>
                      <Action
                        size="compact"
                        aria-label={t("Next page", "Nächste Seite")}
                        disabled={currentPage + 1 >= pages}
                        onClick={() => setPage(currentPage + 1)}
                      >
                        <ChevronRight size={16} />
                      </Action>
                    </div>
                  </div>
                )}
              </>
            )}
          </>
        ) : (
          <Empty
            headingLevel={3}
            title={t(
              "Loading invoice report…",
              "Rechnungsbericht wird geladen…",
            )}
          />
        )}
      </section>
      )}

      {view && view.sends.length > 0 && (
        <section className="panel">
          <h2>{t("Invoice send history", "Versandverlauf")}</h2>
          <div className="table-scroll" tabIndex={0}>
            <table>
              <thead>
                <tr>
                  <th scope="col">{t("Target", "Ziel")}</th>
                  <th scope="col">{t("Status", "Status")}</th>
                  <th scope="col">{t("Digest", "Prüfsumme")}</th>
                  <th scope="col">{t("Resolution", "Klärung")}</th>
                </tr>
              </thead>
              <tbody>
                {view.sends.map((send) => (
                  <tr key={send.id}>
                    <td>
                      <strong>{send.plan.target_name}</strong> ({send.plan.target}
                      )
                    </td>
                    <td>
                      <StatusBadge status={send.status} />
                    </td>
                    <td>
                      <code>{send.plan.content_digest.slice(0, 12)}</code>
                    </td>
                    <td>
                      <div className="cell-actions">
                        {send.status === "uncertain" && (
                          <>
                            {view.synthetic ? (
                              <Action
                                size="compact"
                                disabled={busy}
                                onClick={async () => {
                                  setBusy(true);
                                  setError("");
                                  try {
                                    setView(
                                      await recoverInvoice(account.id, send.id),
                                    );
                                  } catch (err) {
                                    setError(
                                      localizedError(
                                        err,
                                        t,
                                        t(
                                          "Could not recover send status.",
                                          "Versandstatus konnte nicht geprüft werden.",
                                        ),
                                      ),
                                    );
                                  } finally {
                                    setBusy(false);
                                  }
                                }}
                              >
                                {t("Recover", "Prüfen")}
                              </Action>
                            ) : (
                              <>
                                <Action
                                  size="compact"
                                  disabled={busy}
                                  onClick={async () => {
                                    setBusy(true);
                                    setError("");
                                    try {
                                      setView(
                                        await resolveInvoice(
                                          account.id,
                                          send.id,
                                          "sent",
                                        ),
                                      );
                                      setMessage(
                                        t(
                                          "Recorded as sent.",
                                          "Als gesendet vermerkt.",
                                        ),
                                      );
                                    } catch (err) {
                                      setError(
                                        localizedError(
                                          err,
                                          t,
                                          t(
                                            "Could not record resolution.",
                                            "Klärung konnte nicht gespeichert werden.",
                                          ),
                                        ),
                                      );
                                    } finally {
                                      setBusy(false);
                                    }
                                  }}
                                >
                                  {t("Mark sent", "Als gesendet markieren")}
                                </Action>
                                <Action
                                  size="compact"
                                  disabled={busy}
                                  onClick={async () => {
                                    setBusy(true);
                                    setError("");
                                    try {
                                      setView(
                                        await resolveInvoice(
                                          account.id,
                                          send.id,
                                          "not_sent",
                                        ),
                                      );
                                      setMessage(
                                        t(
                                          "Recorded as not sent.",
                                          "Als nicht gesendet vermerkt.",
                                        ),
                                      );
                                    } catch (err) {
                                      setError(
                                        localizedError(
                                          err,
                                          t,
                                          t(
                                            "Could not record resolution.",
                                            "Klärung konnte nicht gespeichert werden.",
                                          ),
                                        ),
                                      );
                                    } finally {
                                      setBusy(false);
                                    }
                                  }}
                                >
                                  {t("Mark not sent", "Als nicht gesendet")}
                                </Action>
                              </>
                            )}
                          </>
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

      <Modal
        open={preview !== null}
        onOpenChange={(open) => {
          if (!busy && !open) {
            setPreview(null);
            setPreviewRow(null);
          }
        }}
        title={t("Confirm invoice send-on", "Rechnungsversand bestätigen")}
        wide
      >
        {preview && (
          <div className="page-stack">
            <p className="muted">
              <FileText size={15} /> <strong>{preview.plan.target_name}</strong>{" "}
              &lt;{preview.plan.target}&gt; · {t("From", "Von")}{" "}
              {preview.plan.sending_address} ·{" "}
              {t("Email delivery (exact original bytes)", "E-Mail-Versand (Originalnachricht)")}
            </p>
            {previewRow && (
              <div className="subpanel">
                <div>
                  <strong>{previewRow.subject}</strong>
                  <p className="help">
                    {t("Original sender", "Ursprünglicher Absender")}:{" "}
                    {previewRow.sender} · {t("Digest", "Prüfsumme")}:{" "}
                    <code>{preview.plan.content_digest.slice(0, 16)}</code>
                  </p>
                </div>
                {preview.plan.source.evidence.kind === "known" && (
                  <ul className="evidence-list list-flush">
                    {preview.plan.source.evidence.attachments.map((att, i) => (
                      <li key={i}>
                        <code>{att.name}</code> ({att.media_type})
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )}
            {preview.confirmation && (
              <Details
                title={t(
                  "Exact confirmation details",
                  "Genaue Bestätigungsdetails",
                )}
              >
                <p>{preview.confirmation.display}</p>
              </Details>
            )}
            <CheckField checked={confirmed} onChange={setConfirmed}>
              {t(
                "I verified the invoice original, attachments, and accounting target. Sent mail cannot be undone.",
                "Ich habe das Rechnungsoriginal, die Anhänge und das Buchhaltungsziel geprüft. Gesendete E-Mails lassen sich nicht zurücknehmen.",
              )}
            </CheckField>
            <div className="dialog-actions">
              <Action
                onClick={() => {
                  setPreview(null);
                  setPreviewRow(null);
                }}
                disabled={busy}
              >
                {t("Cancel", "Abbrechen")}
              </Action>
              {!liveWrites && !view?.synthetic ? (
                <Action tone="warning" onClick={onOpenWriteMode}>
                  <ShieldAlert size={15} />
                  {t(
                    "Enable live writes to send",
                    "Live-Schreibzugriff zum Senden aktivieren",
                  )}
                </Action>
              ) : (
                <Action
                  tone="warning"
                  disabled={!confirmed || busy}
                  onClick={() => void confirmSend()}
                >
                  {busy ? (
                    <Busy>{t("Sending…", "Wird gesendet…")}</Busy>
                  ) : (
                    <>
                      <Send size={15} />
                      {t("Send invoice", "Rechnung senden")}
                    </>
                  )}
                </Action>
              )}
            </div>
          </div>
        )}
      </Modal>
    </div>
  );
}
