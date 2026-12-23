import { useEffect, useId, useRef, useState } from "react";
import {
  Archive,
  Check,
  Copy,
  ExternalLink,
  Eye,
  EyeOff,
  KeyRound,
  RefreshCw,
  ShieldCheck,
} from "lucide-react";
import {
  createVault,
  unlockVault,
  VaultRefusal,
  connectAccount,
  syntheticAccount,
} from "../api";
import type { AccountStatus } from "../api";
import { localizedError, vaultProblemText } from "./status-labels";
import { Action, Busy, CheckField, Notice, useCopy } from "./components";

const PASSPHRASE_WORDS = [
  "acorn", "amber", "anchor", "apple", "apron", "aspen", "badge", "basil",
  "beach", "birch", "blossom", "boulder", "branch", "breeze", "bridge", "brook",
  "canyon", "cedar", "chalk", "clover", "cobalt", "coral", "cotton", "cove",
  "crane", "creek", "crest", "crocus", "cypress", "daisy", "dawn", "delta",
  "drift", "dune", "ember", "fern", "field", "finch", "fjord", "flora",
  "forest", "frost", "garden", "ginger", "glade", "granite", "gravel", "grove",
  "harbor", "haven", "hazel", "heath", "hemlock", "heron", "hollow", "horizon",
  "island", "jasper", "juniper", "kelp", "kettle", "kestrel", "lagoon", "larch",
  "lantern", "laurel", "leaf", "lichen", "lilac", "linden", "linen", "lotus",
  "maple", "marsh", "meadow", "mica", "mist", "moss", "myrtle", "nectar",
  "nettle", "noble", "oak", "oasis", "olive", "opal", "orchard", "oriole",
  "otter", "pebble", "pelican", "petal", "pine", "plover", "plum", "pond",
  "poplar", "prairie", "quartz", "rain", "raven", "reed", "ridge", "ripple",
  "river", "robin", "rowan", "saffron", "sage", "sand", "shore", "slate",
  "sparrow", "spruce", "stone", "stream", "summit", "thistle", "timber", "trail",
  "tulip", "valley", "verbena", "violet", "walnut", "wave", "willow", "wren",
] as const;

function cryptoRandBelow(max: number): number {
  const limit = Math.floor(0x100000000 / max) * max;
  const buf = new Uint32Array(1);
  while (true) {
    window.crypto.getRandomValues(buf);
    if (buf[0] < limit) return buf[0] % max;
  }
}

function generatePassphrase(): string {
  const words: string[] = [];
  const used = new Set<string>();
  while (words.length < 5) {
    const word = PASSPHRASE_WORDS[cryptoRandBelow(PASSPHRASE_WORDS.length)];
    if (!used.has(word)) {
      used.add(word);
      words.push(word);
    }
  }
  const suffix = 100 + cryptoRandBelow(900);
  return `${words.join("-")}-${suffix}`;
}

function isGroupedGmailAppPassword(value: string): boolean {
  return /^[a-zA-Z]{4}(?:\s+[a-zA-Z]{4}){3}$/.test(value.trim());
}

export function VaultForm({
  status,
  onOpened,
}: {
  status: AccountStatus;
  onOpened: (value: AccountStatus) => void;
}) {
  const t = useCopy();
  const create = status.vault === "absent";
  const [password, setPassword] = useState("");
  const [repeat, setRepeat] = useState("");
  const [showPassword, setShowPassword] = useState(false);
  const [copied, setCopied] = useState(false);
  const [understood, setUnderstood] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const field = useRef<HTMLInputElement>(null);
  const copyTimerRef = useRef<number | null>(null);
  const pwId = useId();
  const repeatId = useId();
  const helpId = useId();
  const errorId = useId();
  const charCount = Array.from(password).length;

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  const errors: Record<string, string> = {
    unlock_failed: t(
      "That master password did not open the vault. Try again.",
      "Dieses Master-Passwort hat den Tresor nicht geöffnet. Versuche es erneut.",
    ),
    busy: t(
      "The vault is already opening. Wait a moment and try again.",
      "Der Tresor wird bereits geöffnet. Warte kurz und versuche es erneut.",
    ),
    weak_password: t(
      "Use at least 12 characters without control characters.",
      "Verwende mindestens 12 Zeichen ohne Steuerzeichen.",
    ),
    mismatch: t(
      "The two master passwords do not match.",
      "Die beiden Master-Passwörter stimmen nicht überein.",
    ),
    unavailable: t(
      "The vault cannot be read. Mailroom left it unchanged.",
      "Der Tresor lässt sich nicht lesen. Mailroom hat ihn unverändert gelassen.",
    ),
  };

  function handleGenerate() {
    const next = generatePassphrase();
    setPassword(next);
    setRepeat(next);
    setShowPassword(true);
    setCopied(false);
    setError("");
  }

  async function handleCopy() {
    if (!password) return;
    try {
      await navigator.clipboard.writeText(password);
      setCopied(true);
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
      copyTimerRef.current = window.setTimeout(() => {
        setCopied(false);
      }, 2500);
    } catch {
      // Clipboard write unavailable or blocked; user can select revealed text directly.
    }
  }

  async function submit() {
    if (create && password !== repeat) {
      setError(
        t(
          "The passwords do not match.",
          "Die Passwörter stimmen nicht überein.",
        ),
      );
      field.current?.focus();
      return;
    }
    setBusy(true);
    setError("");
    const entered = password;
    const confirmation = repeat;
    setPassword("");
    setRepeat("");
    setShowPassword(false);
    setCopied(false);
    try {
      onOpened(
        await (create
          ? createVault(entered, confirmation)
          : unlockVault(entered)),
      );
    } catch (e) {
      setError(
        errors[e instanceof VaultRefusal ? e.code : ""] ??
          t(
            "Could not open the vault. Check your master password and try again.",
            "Der Tresor ließ sich nicht öffnen. Prüfe dein Master-Passwort und versuche es erneut.",
          ),
      );
      requestAnimationFrame(() => field.current?.focus());
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="setup-card">
      <div className="setup-head">
        <KeyRound size={22} aria-hidden="true" />
        <h1>
          {create
            ? t("Welcome to Mailroom", "Willkommen bei Mailroom")
            : t("Welcome back", "Willkommen zurück")}
        </h1>
      </div>
      <p className="muted">
        {create
          ? t(
              "Understand your mailbox. Keep your credentials in an encrypted vault on this Mac.",
              "Verstehe dein Postfach. Deine Zugangsdaten bleiben in einem verschlüsselten Tresor auf diesem Mac.",
            )
          : t(
              "Enter your master password to open your accounts and saved findings.",
              "Gib dein Master-Passwort ein, um deine Konten und gespeicherten Ergebnisse zu öffnen.",
            )}
      </p>
      {status.vault === "unavailable" ? (
        <Notice error>
          <span>{vaultProblemText(status.vault_problem, t)}</span>
        </Notice>
      ) : (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
        >
          <div className="field">
            <label htmlFor={pwId}>
              {t("Master password", "Master-Passwort")}
            </label>
            <div className="password-input-wrap">
              <input
                id={pwId}
                ref={field}
                type={showPassword ? "text" : "password"}
                autoFocus
                autoComplete={create ? "new-password" : "current-password"}
                minLength={create ? 12 : undefined}
                maxLength={1024}
                required
                value={password}
                onChange={(e) => {
                  setPassword(e.target.value);
                  setCopied(false);
                }}
                aria-invalid={!!error}
                aria-describedby={
                  error ? errorId : create ? helpId : undefined
                }
                disabled={busy}
              />
              <button
                type="button"
                className="password-toggle"
                onClick={() => setShowPassword((prev) => !prev)}
                aria-label={
                  showPassword
                    ? t("Hide password", "Passwort verbergen")
                    : t("Show password", "Passwort anzeigen")
                }
                aria-pressed={showPassword}
                disabled={busy}
              >
                {showPassword ? <EyeOff size={16} /> : <Eye size={16} />}
              </button>
            </div>
          </div>
          {create && (
            <>
              <small id={helpId} className="help">
                {charCount >= 12
                  ? t(
                      `${charCount} / 12 characters. Length looks good.`,
                      `${charCount} / 12 Zeichen. Mindestlänge erreicht.`,
                    )
                  : t(
                      `${charCount} / 12 characters. Use at least 12 characters.`,
                      `${charCount} / 12 Zeichen. Verwende mindestens 12 Zeichen.`,
                    )}
              </small>
              <div className="vault-passphrase-actions">
                <Action
                  size="compact"
                  type="button"
                  onClick={handleGenerate}
                  disabled={busy}
                >
                  <RefreshCw size={14} />
                  {t("Generate strong passphrase", "Passphrase generieren")}
                </Action>
                {charCount >= 12 && (
                  <Action
                    size="compact"
                    type="button"
                    onClick={() => void handleCopy()}
                    disabled={busy}
                  >
                    {copied ? <Check size={14} /> : <Copy size={14} />}
                    {copied ? t("Copied", "Kopiert") : t("Copy", "Kopieren")}
                  </Action>
                )}
              </div>
              <div className="field">
                <label htmlFor={repeatId}>
                  {t("Repeat master password", "Master-Passwort wiederholen")}
                </label>
                <div className="password-input-wrap">
                  <input
                    id={repeatId}
                    type={showPassword ? "text" : "password"}
                    autoComplete="new-password"
                    required
                    maxLength={1024}
                    value={repeat}
                    onChange={(e) => setRepeat(e.target.value)}
                    aria-invalid={!!error}
                    aria-describedby={error ? errorId : undefined}
                    disabled={busy}
                  />
                </div>
              </div>
              {repeat.length > 0 && (
                <small
                  className={`help ${password === repeat && charCount >= 12 ? "match-ok" : "match-warn"}`}
                >
                  {password === repeat && charCount >= 12 ? (
                    <>
                      <Check size={14} />
                      {t("Passwords match.", "Passwörter stimmen überein.")}
                    </>
                  ) : (
                    t(
                      "Passwords do not match yet.",
                      "Passwörter stimmen noch nicht überein.",
                    )
                  )}
                </small>
              )}
              <Notice tone="warning">
                <span>
                <strong>
                  {t(
                    "Store this master password in your password manager.",
                    "Speichere dieses Master-Passwort in deinem Passwortmanager.",
                  )}
                </strong>{" "}
                {t(
                  "Mailroom never sends it anywhere and cannot recover it if forgotten.",
                  "Mailroom überträgt es nirgendwohin und kann es bei Verlust nicht wiederherstellen.",
                )}
                </span>
              </Notice>
              <CheckField checked={understood} onChange={setUnderstood}>
                {t(
                  "I have saved my master password somewhere safe.",
                  "Ich habe mein Master-Passwort sicher aufbewahrt.",
                )}
              </CheckField>
            </>
          )}
          {error && (
            <div id={errorId}>
              <Notice error>{error}</Notice>
            </div>
          )}
          <Action
            primary
            type="submit"
            className="full"
            disabled={
              busy ||
              !password ||
              (create && (!understood || charCount < 12 || !repeat))
            }
          >
            {busy ? (
              <Busy>{t("Opening…", "Wird geöffnet…")}</Busy>
            ) : create ? (
              t("Create vault", "Tresor anlegen")
            ) : (
              t("Unlock Mailroom", "Mailroom entsperren")
            )}
          </Action>
        </form>
      )}
      <div className="setup-foot">
        <ShieldCheck size={16} />
        {t(
          "Encrypted local vault. Provider access starts read-only.",
          "Verschlüsselter lokaler Tresor. Anbieterzugriff startet schreibgeschützt.",
        )}
      </div>
    </div>
  );
}

export function ConnectForm({
  synthetic,
  onConnected,
  onRestore,
  onCancel,
}: {
  synthetic: boolean;
  onConnected: (status: AccountStatus) => void;
  onRestore?: () => void;
  onCancel?: () => void;
}) {
  const t = useCopy();
  const [provider, setProvider] = useState<"mailbox_org" | "gmail">(
    "mailbox_org",
  );
  const [providerPinned, setProviderPinned] = useState(false);
  const [login, setLogin] = useState("");
  const [password, setPassword] = useState("");
  const [showPassword, setShowPassword] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const passwordField = useRef<HTMLInputElement>(null);
  const providerLabelId = useId();
  const emailId = useId();
  const appPwId = useId();
  const helpId = useId();
  const errorId = useId();

  const gmailGroupedSpaces =
    !synthetic && provider === "gmail" && isGroupedGmailAppPassword(password);

  async function submit(demo = false) {
    setBusy(true);
    setError("");
    const entered = password;
    setPassword("");
    setShowPassword(false);
    const cleanPassword =
      provider === "gmail" && isGroupedGmailAppPassword(entered)
        ? entered.replace(/\s+/g, "")
        : entered;
    try {
      onConnected(
        await (demo
          ? syntheticAccount(provider === "gmail")
          : connectAccount({
              provider,
              login: login.trim(),
              password: cleanPassword,
            })),
      );
    } catch (err) {
      setError(
        localizedError(
          err,
          t,
          t(
            "Connection could not start. Check your account details and try again.",
            "Die Verbindung konnte nicht starten. Prüfe deine Zugangsdaten und versuche es erneut.",
          ),
        ),
      );
      requestAnimationFrame(() => passwordField.current?.focus());
    } finally {
      setBusy(false);
    }
  }

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        if (synthetic) return;
        void submit();
      }}
      className="connect-form"
    >
      <p className="muted">
        {synthetic
          ? t(
              "Demo sandbox active: choose mailbox.org or Gmail below to load 100 sample headers read-only with no real credentials.",
              "Demo-Sandbox aktiv: Wähle unten mailbox.org oder Gmail, um 100 Beispiel-Kopfzeilen schreibgeschützt ohne echte Zugangsdaten zu laden.",
            )
          : t(
              "Connect once. Mailroom scans headers read-only without changing your mail.",
              "Einmal verbinden. Mailroom erfasst Kopfzeilen schreibgeschützt und verändert keine Nachrichten.",
            )}
      </p>
      <div className="field">
        <span className="field-label" id={providerLabelId}>
          {t("Provider", "Anbieter")}
        </span>
        <div
          className="provider-picker"
          role="group"
          aria-labelledby={providerLabelId}
        >
          <button
            type="button"
            className="provider-option"
            aria-pressed={provider === "mailbox_org"}
            disabled={busy}
            onClick={() => {
              setProvider("mailbox_org");
              setProviderPinned(true);
            }}
          >
            <span>mailbox.org</span>
            <small className="provider-meta">@mailbox.org</small>
          </button>
          <button
            type="button"
            className="provider-option"
            aria-pressed={provider === "gmail"}
            disabled={busy}
            onClick={() => {
              setProvider("gmail");
              setProviderPinned(true);
            }}
          >
            <span>Gmail</span>
            <small className="provider-meta">@gmail.com</small>
          </button>
        </div>
      </div>
      {!synthetic && (
        <>
          <div className="field">
            <label htmlFor={emailId}>
              {t("Email address", "E-Mail-Adresse")}
            </label>
            <input
              id={emailId}
              type="email"
              autoComplete="username"
              required
              value={login}
              onChange={(e) => {
                const next = e.target.value;
                setLogin(next);
                if (!providerPinned) {
                  const normalized = next.trim().toLowerCase();
                  if (/@(gmail|googlemail)\.com$/.test(normalized)) {
                    setProvider("gmail");
                  } else if (/@mailbox\.org$/.test(normalized)) {
                    setProvider("mailbox_org");
                  }
                }
              }}
              placeholder={
                provider === "gmail" ? "name@gmail.com" : "name@mailbox.org"
              }
              aria-invalid={!!error}
              aria-describedby={error ? errorId : helpId}
              disabled={busy}
            />
          </div>
          <div className="field">
            <label htmlFor={appPwId}>
              {t("App password", "App-Passwort")}
            </label>
            <div className="password-input-wrap">
              <input
                id={appPwId}
                ref={passwordField}
                type={showPassword ? "text" : "password"}
                autoComplete="off"
                maxLength={1024}
                required
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                disabled={busy}
                aria-invalid={!!error}
                aria-describedby={error ? errorId : helpId}
              />
              <button
                type="button"
                className="password-toggle"
                onClick={() => setShowPassword((prev) => !prev)}
                aria-label={
                  showPassword
                    ? t("Hide password", "Passwort verbergen")
                    : t("Show password", "Passwort anzeigen")
                }
                aria-pressed={showPassword}
                disabled={busy}
              >
                {showPassword ? <EyeOff size={16} /> : <Eye size={16} />}
              </button>
            </div>
          </div>
          {gmailGroupedSpaces && (
            <small className="help">
              {t(
                "Spaces in your 16-character Google app password will be removed automatically.",
                "Leerzeichen in deinem 16-stelligen Google-App-Passwort werden beim Verbinden automatisch entfernt.",
              )}
            </small>
          )}
          <div id={helpId} className="setup-guide">
            <div className="setup-guide-title">
              {provider === "gmail"
                ? t("How to create a Gmail app password", "So erstellst du ein Gmail-App-Passwort")
                : t(
                    "How to create a mailbox.org app password",
                    "So erstellst du ein mailbox.org-App-Passwort",
                  )}
            </div>
            {provider === "gmail" ? (
              <ol>
                <li>
                  {t(
                    "Turn on 2-Step Verification in your Google Account and open ",
                    "Aktiviere die Bestätigung in zwei Schritten im Google-Konto und öffne ",
                  )}
                  <a
                    href="https://myaccount.google.com/apppasswords"
                    target="_blank"
                    rel="noreferrer"
                  >
                    {t("Google App Passwords", "Google-App-Passwörter")}
                    <ExternalLink size={12} />
                  </a>
                  .
                </li>
                <li>
                  {t(
                    "Create a dedicated 16-character app password (your normal Google password will not work).",
                    "Erstelle ein 16-stelliges App-Passwort (dein normales Google-Passwort funktioniert hier nicht).",
                  )}
                </li>
                <li>
                  {t(
                    "Ensure IMAP access is enabled in Gmail settings and paste the code above.",
                    "Prüfe, ob IMAP in den Gmail-Einstellungen aktiviert ist, und füge den Code oben ein.",
                  )}
                </li>
              </ol>
            ) : (
              <ol>
                <li>
                  {t(
                    "In mailbox.org, open Settings → Security → App passwords (",
                    "Öffne bei mailbox.org Einstellungen → Sicherheit → App-Passwörter (",
                  )}
                  <a
                    href="https://kb.mailbox.org/en/private/account/app-passwords/"
                    target="_blank"
                    rel="noreferrer"
                  >
                    {t("mailbox.org guide", "mailbox.org-Anleitung")}
                    <ExternalLink size={12} />
                  </a>
                  ).
                </li>
                <li>
                  {t(
                    "Create an app password with mailbox and filter access enabled.",
                    "Erstelle ein App-Passwort mit Postfach- und Filterzugriff.",
                  )}
                </li>
                <li>
                  {t(
                    "Enter your full mailbox.org email and that app password above.",
                    "Gib oben deine mailbox.org-Adresse und dieses App-Passwort ein.",
                  )}
                </li>
              </ol>
            )}
          </div>
        </>
      )}
      {error && (
        <div id={errorId}>
          <Notice error>{error}</Notice>
        </div>
      )}
      <div className={onCancel ? "dialog-actions" : "actions"}>
        {onCancel && (
          <Action type="button" disabled={busy} onClick={onCancel}>
            {t("Cancel", "Abbrechen")}
          </Action>
        )}
        {synthetic ? (
          <Action
            primary
            type="button"
            disabled={busy}
            onClick={() => void submit(true)}
          >
            {busy ? (
              <Busy>{t("Loading demo…", "Demo wird geladen…")}</Busy>
            ) : (
              t("Use demo account", "Demokonto verwenden")
            )}
          </Action>
        ) : (
          <Action primary type="submit" disabled={busy}>
            {busy ? (
              <Busy>{t("Connecting…", "Wird verbunden…")}</Busy>
            ) : (
              t("Connect and scan", "Verbinden und erfassen")
            )}
          </Action>
        )}
      </div>
      {onRestore && (
        <div className="first-account-footer">
          <span className="help">
            {t(
              "Moving from another Mac or restoring a backup?",
              "Wechsel von einem anderen Mac oder Sicherung wiederherstellen?",
            )}
          </span>
          <Action type="button" onClick={onRestore}>
            <Archive size={14} />
            {t("Restore recovery bundle", "Sicherung wiederherstellen")}
          </Action>
        </div>
      )}
    </form>
  );
}
