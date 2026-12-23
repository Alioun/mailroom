import { useCallback, useContext, useEffect, useId, useState } from "react";
import { CheckCircle2, FolderOpen, RotateCcw, Trash2 } from "lucide-react";
import {
  confirmAccount,
  importTakeout,
  pickTakeoutFile,
  reconnectAccount,
} from "../../api";
import type {
  Account,
  AccountStatus,
  AccountView,
  TakeoutSummary,
} from "../../api";
import {
  forgetAccount,
  previewForget,
  readLifecycle,
  recoverAccount,
  rotateAccount,
} from "../../lifecycle-api";
import type { ForgetPreview, LifecycleStatus } from "../../lifecycle-api";
import { localizedError } from "../status-labels";
import { formatNumber, pluralCount } from "../format";
import {
  Action,
  Busy,
  CheckField,
  Details,
  LanguageContext,
  Modal,
  Notice,
  StatusBadge,
  useCopy,
} from "../components";
import type { SetupVisit } from "../SubscriptionSetup";
import { SubscriptionNeeds } from "./SubscriptionNeeds";
import { WorkspaceSettings } from "./WorkspaceSettings";

export function AccountSettings({
  account,
  accounts,
  status,
  view,
  liveWritesDeadline,
  liveWritesFrozenSecs,
  onView,
  onStatus,
  onRefresh,
  onOpenWriteMode,
  shortcutsEnabled,
  onShortcutsEnabled,
  active,
  refresh,
  running,
  visit,
  onReturn,
  onScan,
  onGoRules,
}: {
  account: Account;
  accounts: Account[];
  status: AccountStatus;
  view: AccountView | null;
  liveWritesDeadline: number | null;
  liveWritesFrozenSecs: number | null;
  onView: (value: AccountView) => void;
  onStatus: (value: AccountStatus) => void;
  onRefresh: () => void;
  onOpenWriteMode: () => void;
  shortcutsEnabled?: boolean;
  onShortcutsEnabled?: (next: boolean) => void;
  active: boolean;
  refresh: number;
  running: boolean;
  visit: SetupVisit | null;
  onReturn: () => void;
  onScan: () => void;
  onGoRules: () => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const idPrefix = useId();
  const connErrorId = useId();
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [connError, setConnError] = useState("");
  const [connNotice, setConnNotice] = useState("");

  // Lifecycle recovery status
  const [lifecycle, setLifecycle] = useState<LifecycleStatus | null>(null);
  const [rotateModal, setRotateModal] = useState(false);

  // Forget account flow
  const [forgetPreview, setForgetPreview] = useState<ForgetPreview | null>(
    null,
  );
  const [forgetChecked, setForgetChecked] = useState(false);
  const [forgetError, setForgetError] = useState("");

  // Addresses
  const [addrError, setAddrError] = useState("");

  // Google Takeout import
  const [mboxPath, setMboxPath] = useState("");
  const [picking, setPicking] = useState(false);
  const [takeoutResult, setTakeoutResult] = useState<TakeoutSummary | null>(
    null,
  );
  const [takeoutError, setTakeoutError] = useState("");
  const [takeoutNotice, setTakeoutNotice] = useState("");

  const loadLifecycle = useCallback(async () => {
    if (status.source === "vault" || status.synthetic) {
      try {
        setLifecycle(await readLifecycle());
      } catch (err) {
        setConnError(
          localizedError(
            err,
            t,
            t(
              "Could not read account lifecycle status.",
              "Konto-Lebenszyklusstatus konnte nicht gelesen werden.",
            ),
          ),
        );
      }
    }
  }, [status.source, status.synthetic, t]);

  useEffect(() => {
    void loadLifecycle();
  }, [loadLifecycle]);

  async function reconnect() {
    if (status.synthetic) return;
    setBusy(true);
    setConnError("");
    setConnNotice("");
    const entered = password;
    setPassword("");
    try {
      onStatus(await reconnectAccount(account.id, entered || undefined));
      setConnNotice(
        t("Reconnection check started.", "Verbindungsprüfung gestartet."),
      );
    } catch (err) {
      setConnError(
        localizedError(
          err,
          t,
          t(
            "Connection could not start. Check the app password and retry.",
            "Die Verbindung konnte nicht starten. Prüfe das App-Passwort und versuche es erneut.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  async function browseTakeout() {
    setPicking(true);
    setTakeoutError("");
    try {
      const picked = await pickTakeoutFile();
      if (picked.path) setMboxPath(picked.path);
      else if (!picked.supported) {
        setTakeoutError(
          t(
            "Native file picker is unavailable here. Paste the .mbox path manually.",
            "Nativer Dateiauswahldialog ist hier nicht verfügbar. Füge den .mbox-Pfad manuell ein.",
          ),
        );
      }
    } catch (err) {
      setTakeoutError(
        localizedError(
          err,
          t,
          t(
            "Could not open file picker.",
            "Dateiauswahl konnte nicht geöffnet werden.",
          ),
        ),
      );
    } finally {
      setPicking(false);
    }
  }

  async function runTakeoutImport() {
    if (!mboxPath.trim()) return;
    setBusy(true);
    setTakeoutError("");
    setTakeoutNotice("");
    setTakeoutResult(null);
    try {
      const summary = await importTakeout(account.id, mboxPath.trim());
      setTakeoutResult(summary);
      setTakeoutNotice(
        t(
          `Imported ${formatNumber(summary.imported, language)} headers from Google Takeout into ${summary.folder} (bodies skipped).${summary.truncated ? " Import reached the 500,000-message cap." : ""}`,
          `${formatNumber(summary.imported, language)} Kopfzeilen aus Google Takeout in ${summary.folder} importiert (Nachrichtentexte übersprungen).${summary.truncated ? " Importlimit von 500.000 Nachrichten erreicht." : ""}`,
        ),
      );
      onRefresh();
    } catch (err) {
      setTakeoutError(
        localizedError(
          err,
          t,
          t(
            "Could not import .mbox file. Verify it is an existing, extracted .mbox file on this Mac.",
            ".mbox-Datei konnte nicht importiert werden. Prüfe, ob es eine entpackte .mbox-Datei auf diesem Mac ist.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  const pendingLifecycle = (lifecycle?.recovery ?? []).filter(
    (r) => r.state !== "forgotten",
  );

  return (
    <div className="page-stack">
      <nav
        className="settings-jump-nav"
        aria-label={t("Settings sections", "Einstellungsbereiche")}
      >
        <a href={`#${idPrefix}-connection`}>{t("Connection", "Verbindung")}</a>
        <a href={`#${idPrefix}-subscriptions`}>
          {t("Subscriptions", "Abonnements")}
        </a>
        <a href={`#${idPrefix}-addresses`}>{t("Addresses", "Adressen")}</a>
        <a href={`#${idPrefix}-takeout`}>{t("Takeout", "Takeout")}</a>
        <a href={`#${idPrefix}-safety`}>{t("Safety", "Sicherheit")}</a>
        <a href={`#${idPrefix}-t3`}>{t("T3 assistant", "T3-Assistent")}</a>
        {status.source === "vault" && (
          <a href={`#${idPrefix}-vault`}>
            {t("Vault security", "Tresorsicherheit")}
          </a>
        )}
        {(status.source === "vault" || status.synthetic) && (
          <a href={`#${idPrefix}-recovery`}>{t("Backup & restore", "Sicherung")}</a>
        )}
        {(status.source === "vault" || status.synthetic) && (
          <a href={`#${idPrefix}-danger`}>
            {t("Account key & removal", "Kontoschlüssel & Entfernen")}
          </a>
        )}
      </nav>
      <section id={`${idPrefix}-connection`} className="panel">
        <div className="section-heading">
          <div>
            <h2>
              {t(
                "Account connection & lifecycle",
                "Kontoverbindung & Lebenszyklus",
              )}
            </h2>
            <p className="muted">
              {account.login} ·{" "}
              {account.provider === "gmail" ? "Gmail" : "mailbox.org"}
            </p>
          </div>
          <StatusBadge
            status={
              account.connection === "observed"
                ? "observed"
                : account.connection === "failed"
                  ? "failed"
                  : "unverified"
            }
            label={
              account.connection === "observed"
                ? t("Connection verified", "Verbindung geprüft")
                : account.connection === "failed"
                  ? t("Reconnect needed", "Erneute Verbindung nötig")
                  : t("Not yet verified", "Noch nicht geprüft")
            }
          />
        </div>
        {connError && (
          <div id={connErrorId}>
            <Notice error>{connError}</Notice>
          </div>
        )}
        {connNotice && (
          <Notice>
            <span>{connNotice}</span>
          </Notice>
        )}
        {pendingLifecycle.length > 0 && (
          <Notice tone="warning">
            <span>
              {t(
                "An account lifecycle step was interrupted and needs recovery:",
                "Ein Konto-Lebenszyklusschritt wurde unterbrochen und muss abgeschlossen werden:",
              )}
            </span>
            <div className="actions">
              {pendingLifecycle.map((rec) => (
                <Action
                  key={rec.account}
                  size="compact"
                  disabled={busy}
                  onClick={async () => {
                    setBusy(true);
                    setConnError("");
                    try {
                      await recoverAccount(rec.account);
                      setConnNotice(
                        t(
                          `Recovered pending state for ${rec.account.slice(0, 8)}.`,
                          `Ausstehender Zustand für ${rec.account.slice(0, 8)} abgeschlossen.`,
                        ),
                      );
                      await loadLifecycle();
                      onRefresh();
                    } catch (err) {
                      setConnError(
                        localizedError(
                          err,
                          t,
                          t(
                            "Could not recover lifecycle state.",
                            "Wiederherstellung fehlgeschlagen.",
                          ),
                        ),
                      );
                    } finally {
                      setBusy(false);
                    }
                  }}
                >
                  {t(
                    `Recover (${rec.state})`,
                    `Wiederherstellen (${rec.state})`,
                  )}
                </Action>
              ))}
            </div>
          </Notice>
        )}
        {status.synthetic && (
          <Notice tone="info">
            {t(
              "Demo accounts run in a synthetic sandbox and do not connect to a real mail provider.",
              "Demo-Konten laufen in einer synthetischen Sandbox ohne echte Anbieterverbindung.",
            )}
          </Notice>
        )}
        <form
          className="settings-form"
          onSubmit={(e) => {
            e.preventDefault();
            void reconnect();
          }}
        >
          <label className="field">
            {t("Replacement app password", "Neues App-Passwort")}
            <input
              type="password"
              autoComplete="off"
              value={password}
              disabled={busy || status.synthetic}
              onChange={(e) => setPassword(e.target.value)}
              aria-invalid={Boolean(connError)}
              aria-describedby={connError ? connErrorId : undefined}
              placeholder={t(
                "Leave blank to reuse saved password",
                "Leer lassen für gespeichertes Passwort",
              )}
            />
          </label>
          <Action primary type="submit" disabled={busy || status.synthetic}>
            {t("Reconnect", "Erneut verbinden")}
          </Action>
        </form>
      </section>

      <SubscriptionNeeds
        id={`${idPrefix}-subscriptions`}
        connectionId={`${idPrefix}-connection`}
        account={account}
        status={status}
        active={active}
        refresh={refresh}
        running={running}
        visit={visit}
        onReturn={onReturn}
        onScan={onScan}
        onGoRules={onGoRules}
        onOpenWriteMode={onOpenWriteMode}
      />

      <section id={`${idPrefix}-addresses`} className="panel">
        <div className="section-heading">
          <div>
            <h2>{t("Your addresses", "Deine Adressen")}</h2>
            <p className="muted">
              {t(
                "Confirm only addresses you own. Recipient observations can include other people.",
                "Bestätige nur Adressen, die dir gehören. Empfängerbeobachtungen können andere Personen enthalten.",
              )}
            </p>
          </div>
        </div>
        {addrError && <Notice error>{addrError}</Notice>}
        <Details
          title={t("Review address candidates", "Adresskandidaten prüfen")}
          count={formatNumber(view?.addresses.length ?? 0, language)}
        >
          <div className="row-list">
            {view?.addresses.map((address) => (
              <div className="address-row" key={address.address}>
                <span>{address.address}</span>
                <Action
                  size="compact"
                  disabled={busy}
                  onClick={() => {
                    setBusy(true);
                    setAddrError("");
                    void confirmAccount(
                      account.id,
                      address.address,
                      !address.confirmed,
                    )
                      .then(onView)
                      .catch(() =>
                        setAddrError(
                          t(
                            "Address confirmation failed. Try again.",
                            "Adressbestätigung fehlgeschlagen. Versuche es erneut.",
                          ),
                        ),
                      )
                      .finally(() => setBusy(false));
                  }}
                >
                  {address.confirmed ? (
                    <>
                      <CheckCircle2 size={15} />
                      {t("Confirmed · undo", "Bestätigt · zurücknehmen")}
                    </>
                  ) : (
                    t("Confirm ownership", "Eigentum bestätigen")
                  )}
                </Action>
              </div>
            ))}
          </div>
        </Details>
      </section>

      <section id={`${idPrefix}-takeout`} className="panel">
        <div className="section-heading">
          <div>
            <h2>
              {t(
                "Google Takeout (.mbox) local import",
                "Google Takeout (.mbox) lokal importieren",
              )}
            </h2>
            <p className="muted">
              {status.synthetic
                ? t(
                    "Import headers and X-Gmail-Labels from an extracted local Takeout .mbox file into this demo account's sandbox census (not vault-encrypted in demo mode). Message bodies are skipped and never stored.",
                    "Importiere Kopfzeilen und X-Gmail-Labels aus einer entpackten lokalen Takeout-.mbox-Datei in den Sandbox-Bestand dieses Demo-Kontos (im Demo-Modus ohne Tresorverschlüsselung). Nachrichtentexte werden nie gespeichert.",
                  )
                : t(
                    "Import headers and X-Gmail-Labels from an extracted local Takeout .mbox file into this account's encrypted census. Message bodies are skipped and never stored.",
                    "Importiere Kopfzeilen und X-Gmail-Labels aus einer entpackten lokalen Takeout-.mbox-Datei in die verschlüsselte Erfassung. Nachrichtentexte werden nie gespeichert.",
                  )}
            </p>
          </div>
        </div>
        {takeoutError && <Notice error>{takeoutError}</Notice>}
        {takeoutNotice && (
          <Notice>
            <span>{takeoutNotice}</span>
          </Notice>
        )}
        <div className="settings-form">
          <label className="field">
            {t("Local .mbox file path", "Lokaler Pfad zur .mbox-Datei")}
            <input
              value={mboxPath}
              onChange={(e) => setMboxPath(e.target.value)}
              placeholder="~/Downloads/Takeout/Mail/All mail Including Spam and Trash.mbox"
            />
          </label>
          <p className="help">
            {t(
              "Choose the extracted .mbox file with Browse, or paste its local path. Re-importing replaces this account's Takeout snapshot.",
              "Wähle die entpackte .mbox-Datei über Durchsuchen aus oder füge den lokalen Pfad ein. Ein erneuter Import ersetzt den Takeout-Stand dieses Kontos.",
            )}
          </p>
          <div className="actions">
            {(status.source === "vault" || status.synthetic) && (
              <Action
                disabled={busy || picking}
                onClick={() => void browseTakeout()}
              >
                <FolderOpen size={15} />
                {picking
                  ? t("Opening Finder…", "Finder wird geöffnet…")
                  : t("Browse (.mbox)…", "Durchsuchen (.mbox)…")}
              </Action>
            )}
            <Action
              primary
              disabled={busy || !mboxPath.trim()}
              onClick={() => void runTakeoutImport()}
            >
              {busy ? (
                <Busy>
                  {t("Importing headers…", "Kopfzeilen werden importiert…")}
                </Busy>
              ) : (
                t("Import .mbox headers", ".mbox-Kopfzeilen importieren")
              )}
            </Action>
          </div>
        </div>
        {takeoutResult && (
          <p className="help">
            {t("Last import", "Letzter Import")}:{" "}
            {formatNumber(takeoutResult.imported, language)}{" "}
            {t("imported", "importiert")},{" "}
            {formatNumber(takeoutResult.skipped, language)}{" "}
            {t("skipped", "übersprungen")},{" "}
            {formatNumber(takeoutResult.labels, language)}{" "}
            {t("labels", "Labels")}.
          </p>
        )}
      </section>

      <WorkspaceSettings
        accounts={accounts}
        status={status}
        idPrefix={idPrefix}
        liveWritesDeadline={liveWritesDeadline}
        liveWritesFrozenSecs={liveWritesFrozenSecs}
        onStatus={onStatus}
        onRefresh={onRefresh}
        onOpenWriteMode={onOpenWriteMode}
        shortcutsEnabled={shortcutsEnabled}
        onShortcutsEnabled={onShortcutsEnabled}
      />

      {(status.source === "vault" || status.synthetic) && (
        <section id={`${idPrefix}-danger`} className="panel">
          <div className="section-heading">
            <div>
              <h2>
                {t(
                  "Account key & local removal",
                  "Kontoschlüssel & lokales Entfernen",
                )}
              </h2>
              <p className="muted">
                {status.synthetic
                  ? t(
                      "Demo mode stores synthetic sandbox data without vault encryption. Removing clears only this local demo state.",
                      "Der Demo-Modus speichert synthetische Beispieldaten ohne Tresorverschlüsselung. Entfernen löscht nur diesen lokalen Demo-Zustand.",
                    )
                  : t(
                      "Rotating re-encrypts this account's local store with a fresh key. Removing deletes only local Mailroom data and credentials; your mail on the provider stays untouched.",
                      "Rotieren verschlüsselt den lokalen Speicher dieses Kontos mit einem neuen Schlüssel. Entfernen löscht nur lokale Mailroom-Daten und Zugangsdaten; deine Nachrichten beim Anbieter bleiben unberührt.",
                    )}
              </p>
            </div>
          </div>
          <div className="actions">
            <Action disabled={busy} onClick={() => setRotateModal(true)}>
              <RotateCcw size={15} />
              {t("Rotate local key", "Lokalen Schlüssel rotieren")}
            </Action>
            <Action
              tone="danger-outline"
              disabled={busy}
              onClick={async () => {
                setBusy(true);
                setConnError("");
                setForgetError("");
                setForgetChecked(false);
                try {
                  setForgetPreview(await previewForget(account.id));
                } catch (err) {
                  setConnError(
                    localizedError(
                      err,
                      t,
                      t(
                        "Could not preview account removal.",
                        "Entfernen des Kontos konnte nicht geprüft werden.",
                      ),
                    ),
                  );
                } finally {
                  setBusy(false);
                }
              }}
            >
              <Trash2 size={15} />
              {t("Remove account", "Konto entfernen")}
            </Action>
          </div>
        </section>
      )}

      <Modal
        open={rotateModal}
        onOpenChange={(open) => {
          if (!busy) setRotateModal(open);
        }}
        title={
          status.synthetic
            ? t(
                "Rotate demo account key?",
                "Demo-Kontoschlüssel rotieren?",
              )
            : t(
                "Rotate local encryption key?",
                "Lokalen Schlüssel rotieren?",
              )
        }
        description={
          status.synthetic
            ? t(
                `Refreshes ${account.login}'s demo key metadata inside the local sandbox. No real provider account is connected.`,
                `Aktualisiert die Demo-Schlüsselmetadaten von ${account.login} in der lokalen Sandbox. Es besteht keine echte Anbieterverbindung.`,
              )
            : t(
                `Re-encrypts ${account.login}'s local census and rules with a newly generated key. Your provider account is not contacted.`,
                `Verschlüsselt die lokale Erfassung und Regeln von ${account.login} mit einem neuen Schlüssel. Dein Anbieterkonto wird nicht kontaktiert.`,
              )
        }
      >
        <div className="dialog-actions">
          <Action onClick={() => setRotateModal(false)} disabled={busy}>
            {t("Cancel", "Abbrechen")}
          </Action>
          <Action
            primary
            disabled={busy}
            onClick={async () => {
              setBusy(true);
              setConnError("");
              try {
                await rotateAccount(account.id);
                setRotateModal(false);
                setConnNotice(
                  status.synthetic
                    ? t(
                        "Demo key metadata rotated in sandbox.",
                        "Demo-Schlüsselmetadaten in der Sandbox rotiert.",
                      )
                    : t(
                        "Local encryption key rotated for this account.",
                        "Lokaler Verschlüsselungsschlüssel für dieses Konto rotiert.",
                      ),
                );
              } catch (err) {
                setConnError(
                  localizedError(
                    err,
                    t,
                    t(
                      "Could not rotate local key.",
                      "Schlüsselrotation fehlgeschlagen.",
                    ),
                  ),
                );
                setRotateModal(false);
              } finally {
                setBusy(false);
              }
            }}
          >
            <RotateCcw size={15} />
            {t("Rotate key", "Schlüssel rotieren")}
          </Action>
        </div>
      </Modal>

      <Modal
        open={forgetPreview !== null}
        onOpenChange={(open) => {
          if (!busy && !open) {
            setForgetPreview(null);
            setForgetError("");
          }
        }}
        title={t("Remove account locally?", "Konto lokal entfernen?")}
      >
        {forgetPreview && (
          <div className="page-stack">
            <p>
              <strong>{account.login}</strong> ·{" "}
              {pluralCount(
                forgetPreview.resources.length,
                language,
                "local file",
                "local files",
                "lokale Datei",
                "lokale Dateien",
              )}
            </p>
            <p className="muted">{forgetPreview.consequences[language]}</p>
            <CheckField checked={forgetChecked} onChange={setForgetChecked}>
              {status.synthetic
                ? t(
                    "Remove this synthetic demo account's local sandbox data. No provider mail is connected.",
                    "Lokale Beispieldaten dieses synthetischen Demo-Kontos entfernen. Es besteht keine Anbieterverbindung.",
                  )
                : t(
                    "Remove this account's local encrypted census, rules, and stored credentials from this Mac. Provider mail is untouched.",
                    "Lokale verschlüsselte Erfassung, Regeln und gespeicherte Zugangsdaten dieses Kontos entfernen. Nachrichten beim Anbieter bleiben unberührt.",
                  )}
            </CheckField>
            {forgetError && <Notice error>{forgetError}</Notice>}
            <div className="dialog-actions">
              <Action
                onClick={() => {
                  setForgetPreview(null);
                  setForgetError("");
                }}
                disabled={busy}
              >
                {t("Cancel", "Abbrechen")}
              </Action>
              <Action
                tone="danger"
                disabled={!forgetChecked || busy}
                onClick={async () => {
                  setBusy(true);
                  setForgetError("");
                  try {
                    await forgetAccount(account.id, forgetPreview);
                    setForgetPreview(null);
                    onRefresh();
                  } catch (err) {
                    setForgetError(
                      localizedError(
                        err,
                        t,
                        t(
                          "Could not remove account.",
                          "Konto konnte nicht entfernt werden.",
                        ),
                      ),
                    );
                  } finally {
                    setBusy(false);
                  }
                }}
              >
                <Trash2 size={15} />
                {t("Remove account", "Konto entfernen")}
              </Action>
            </div>
          </div>
        )}
      </Modal>
    </div>
  );
}
