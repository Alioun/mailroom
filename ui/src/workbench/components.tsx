import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import type { ReactNode, ComponentProps } from "react";
import { Button } from "@base-ui/react/button";
import { Dialog } from "@base-ui/react/dialog";
import { Select } from "@base-ui/react/select";
import { Checkbox } from "@base-ui/react/checkbox";
import { Tabs } from "@base-ui/react/tabs";
import {
  Check,
  ChevronDown,
  X,
  ArrowRight,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  CircleAlert,
  Inbox,
  Info,
  LoaderCircle,
  ShieldAlert,
  ShieldCheck,
  TriangleAlert,
} from "lucide-react";
import { formatNumber } from "./format";
import { statusMeta } from "./status-labels";
import type { BadgeTone } from "./status-labels";

export type Language = "en" | "de";
export const LanguageContext = createContext<Language>("en");
export function useCopy() {
  const language = useContext(LanguageContext);
  return useCallback(
    (en: string, de: string) => (language === "de" ? de : en),
    [language],
  );
}
export function Action({
  primary = false,
  tone,
  size = "default",
  className = "",
  ...props
}: ComponentProps<typeof Button> & {
  primary?: boolean;
  tone?: "default" | "primary" | "warning" | "danger" | "danger-outline";
  size?: "default" | "compact";
}) {
  const resolvedTone = tone ?? (primary ? "primary" : "default");
  const toneClass = resolvedTone === "default" ? "" : resolvedTone;
  const sizeClass = size === "compact" ? "compact" : "";
  return (
    <Button
      className={`button ${toneClass} ${sizeClass} ${className}`.trim()}
      {...props}
    />
  );
}
export function CheckField({
  checked,
  onChange,
  children,
  disabled = false,
}: {
  checked: boolean;
  onChange: (value: boolean) => void;
  children: ReactNode;
  disabled?: boolean;
}) {
  return (
    <label className="check-field">
      <Checkbox.Root
        checked={checked}
        onCheckedChange={onChange}
        disabled={disabled}
        className="checkbox"
      >
        <Checkbox.Indicator>
          <Check size={14} />
        </Checkbox.Indicator>
      </Checkbox.Root>
      <span>{children}</span>
    </label>
  );
}
export function Choice({
  value,
  onChange,
  options,
  label,
  fieldLabel,
  disabled = false,
}: {
  value: string;
  onChange: (value: string) => void;
  options: { value: string; label: string }[];
  label: string;
  fieldLabel?: string;
  disabled?: boolean;
}) {
  const labelId = useId();
  const select = (
    <Select.Root
      value={value}
      disabled={disabled}
      onValueChange={(next) => {
        if (next !== null) onChange(next);
      }}
      items={options}
    >
      <Select.Trigger
        className="select-trigger"
        aria-label={fieldLabel ? undefined : label}
        aria-labelledby={fieldLabel ? labelId : undefined}
      >
        <Select.Value />
        <Select.Icon>
          <ChevronDown size={16} />
        </Select.Icon>
      </Select.Trigger>
      <Select.Portal>
        <Select.Positioner sideOffset={5} className="select-positioner">
          <Select.Popup className="select-popup">
            <Select.List>
              {options.map((option) => (
                <Select.Item
                  className="select-item"
                  key={option.value}
                  value={option.value}
                >
                  <Select.ItemText>{option.label}</Select.ItemText>
                  <Select.ItemIndicator>
                    <Check size={16} />
                  </Select.ItemIndicator>
                </Select.Item>
              ))}
            </Select.List>
          </Select.Popup>
        </Select.Positioner>
      </Select.Portal>
    </Select.Root>
  );
  if (!fieldLabel) return select;
  return (
    <div className="field">
      <span id={labelId} className="field-label">
        {fieldLabel}
      </span>
      {select}
    </div>
  );
}
export function Modal({
  open,
  onOpenChange,
  title,
  description,
  children,
  wide = false,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  description?: string;
  children: ReactNode;
  wide?: boolean;
}) {
  const t = useCopy();
  const opener = useRef<HTMLElement | null>(null);
  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange}>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup
          className={`dialog ${wide ? "wide" : ""}`}
          aria-modal="true"
          initialFocus={() => {
            opener.current =
              document.activeElement instanceof HTMLElement
                ? document.activeElement
                : null;
            return true;
          }}
          finalFocus={() =>
            opener.current?.isConnected ? opener.current : true
          }
        >
          <div className="dialog-heading">
            <Dialog.Title>{title}</Dialog.Title>
            <Dialog.Close
              className="icon-button"
              aria-label={t("Close", "Schließen")}
            >
              <X size={20} />
            </Dialog.Close>
          </div>
          {description && (
            <Dialog.Description className="muted">
              {description}
            </Dialog.Description>
          )}
          {children}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
const NOTICE_ICON = {
  success: CheckCircle2,
  info: Info,
  warning: TriangleAlert,
  error: CircleAlert,
};
/** `busy` shows a spinner in place of the tone's icon. */
export function Notice({
  children,
  error = false,
  tone,
  live,
  busy = false,
}: {
  children: ReactNode;
  error?: boolean;
  tone?: "success" | "info" | "warning" | "error";
  live?: boolean;
  busy?: boolean;
}) {
  const resolved = error ? "error" : (tone ?? "success");
  const announce = live ?? resolved === "error";
  const Icon = busy ? LoaderCircle : NOTICE_ICON[resolved];
  return (
    <div
      className={`notice ${resolved}`}
      role={announce ? (resolved === "error" ? "alert" : "status") : undefined}
    >
      <span className="notice-icon" aria-hidden="true">
        <Icon size={16} className={busy ? "spin" : undefined} />
      </span>
      <div className="notice-body">{children}</div>
    </div>
  );
}
export function ReadOnlyNotice({
  children,
  onOpenWriteMode,
}: {
  children: ReactNode;
  onOpenWriteMode: () => void;
}) {
  const t = useCopy();
  return (
    <Notice tone="info">
      <span>{children}</span>
      <Action size="compact" tone="warning" onClick={onOpenWriteMode}>
        {t("Enable live writes", "Live-Schreibzugriff aktivieren")}
      </Action>
    </Notice>
  );
}
export function StatusBadge({
  status,
  label,
  tone,
}: {
  status: string;
  label?: ReactNode;
  tone?: BadgeTone;
}) {
  const t = useCopy();
  const meta = statusMeta(status, t);
  return (
    <span className={`badge ${tone ?? meta.tone}`}>{label ?? meta.label}</span>
  );
}
export function Empty({
  title,
  children,
  action,
  headingLevel = 2,
}: {
  title: string;
  children?: ReactNode;
  action?: ReactNode;
  headingLevel?: 2 | 3;
}) {
  return (
    <div className="empty">
      <div className="empty-head">
        <Inbox size={20} aria-hidden="true" />
        {headingLevel === 3 ? <h3>{title}</h3> : <h2>{title}</h2>}
      </div>
      {children ? <p className="muted">{children}</p> : null}
      {action}
    </div>
  );
}

export function RequiresLocalRules({
  message,
  onGoRules,
}: {
  message?: string;
  onGoRules?: () => void;
}) {
  const t = useCopy();
  return (
    <Notice tone="info">
      <span>
        {message ??
          t(
            "Create local rules once in Rules & deploy before using this workspace.",
            "Erstelle zuerst einmalig lokale Regeln unter Regeln & Bereitstellung, um diesen Bereich zu nutzen.",
          )}
      </span>
      {onGoRules && (
        <Action size="compact" onClick={onGoRules}>
          {t("Create local rules", "Lokale Regeln anlegen")}
          <ArrowRight size={14} />
        </Action>
      )}
    </Notice>
  );
}
export function Busy({ children }: { children: ReactNode }) {
  return (
    <span className="busy">
      <LoaderCircle size={16} className="spin" />
      {children}
    </span>
  );
}
export function Details({
  title,
  count,
  children,
  defaultOpen = false,
}: {
  title: string;
  count?: string;
  children: ReactNode;
  defaultOpen?: boolean;
}) {
  return (
    <details className="details" open={defaultOpen || undefined}>
      <summary>
        <span>
          {title}
          {count !== undefined && (
            <>
              {" "}
              <span className="count">{count}</span>
            </>
          )}
        </span>
      </summary>
      <div className="details-body">{children}</div>
    </details>
  );
}
export function Stat({
  label,
  value,
  detail,
}: {
  label: string;
  value: string | number;
  detail?: string;
}) {
  return (
    <div className="stat">
      <span className="muted">{label}</span>
      <strong>{value}</strong>
      {detail && <small>{detail}</small>}
    </div>
  );
}

export function FilterChips<T extends string>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: T;
  options: { value: T; label: string }[];
  onChange: (value: T) => void;
}) {
  return (
    <div className="filter-chips" role="group" aria-label={label}>
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          className={`filter-chip ${value === option.value ? "active" : ""}`}
          aria-pressed={value === option.value}
          onClick={() => onChange(option.value)}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}

/** `page` counts from zero. Shows nothing when everything fits on one page. */
export function Pagination({
  page,
  perPage,
  total,
  onPage,
}: {
  page: number;
  perPage: number;
  total: number;
  onPage: (page: number) => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const pages = Math.ceil(total / perPage);
  if (pages <= 1) return null;
  const number = (n: number) => formatNumber(n, language);
  return (
    <div className="pagination">
      <span className="muted">
        {number(page * perPage + 1)}–
        {number(Math.min(total, (page + 1) * perPage))} / {number(total)}
      </span>
      <div>
        <Action
          size="compact"
          aria-label={t("Previous page", "Vorherige Seite")}
          disabled={page === 0}
          onClick={() => onPage(page - 1)}
        >
          <ChevronLeft size={16} />
        </Action>
        <span>
          {number(page + 1)} / {number(pages)}
        </span>
        <Action
          size="compact"
          aria-label={t("Next page", "Nächste Seite")}
          disabled={page + 1 >= pages}
          onClick={() => onPage(page + 1)}
        >
          <ChevronRight size={16} />
        </Action>
      </div>
    </div>
  );
}

export interface SubTabItem<T extends string = string> {
  value: T;
  label: string;
  icon?: ReactNode;
  content: ReactNode;
  keepMounted?: boolean;
}

export function SubTabs<T extends string>({
  value,
  onChange,
  label,
  items,
}: {
  value: T;
  onChange: (value: T) => void;
  label: string;
  items: SubTabItem<T>[];
}) {
  return (
    <Tabs.Root
      value={value}
      onValueChange={(next) => {
        if (typeof next === "string") onChange(next as T);
      }}
      className="subtabs-root"
    >
      <Tabs.List className="subtabs" aria-label={label}>
        {items.map((item) => (
          <Tabs.Tab key={item.value} value={item.value} className="subtab">
            {item.icon}
            <span>{item.label}</span>
          </Tabs.Tab>
        ))}
      </Tabs.List>
      {items.map((item) => (
        <Tabs.Panel
          key={item.value}
          value={item.value}
          keepMounted={item.keepMounted}
          className="subtab-panel"
        >
          {item.content}
        </Tabs.Panel>
      ))}
    </Tabs.Root>
  );
}

export function formatCountdown(totalSecs: number): string {
  const clamped = Math.max(0, Math.floor(totalSecs));
  const hours = Math.floor(clamped / 3600);
  const mins = Math.floor((clamped % 3600) / 60);
  const secs = clamped % 60;
  if (hours > 0) {
    return `${hours}:${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
  }
  return `${mins}:${String(secs).padStart(2, "0")}`;
}

export function useLiveCountdown(
  deadline: number | null,
  frozenSecs: number | null,
): number | null {
  const compute = useCallback(() => {
    if (frozenSecs !== null) return Math.max(0, Math.ceil(frozenSecs));
    if (deadline === null) return null;
    return Math.max(0, Math.ceil((deadline - Date.now()) / 1000));
  }, [deadline, frozenSecs]);

  const [secs, setSecs] = useState<number | null>(compute);

  useEffect(() => {
    setSecs(compute());
    if (deadline === null || frozenSecs !== null) return;
    const timer = setInterval(() => {
      setSecs(Math.max(0, Math.ceil((deadline - Date.now()) / 1000)));
    }, 1000);
    return () => clearInterval(timer);
  }, [deadline, frozenSecs, compute]);

  return secs;
}

export function LiveCountdownBadge({
  deadline,
  frozenSecs,
}: {
  deadline: number | null;
  frozenSecs: number | null;
}) {
  const secs = useLiveCountdown(deadline, frozenSecs);
  if (secs === null) return null;
  return (
    <span className="badge-countdown" aria-hidden="true">
      {formatCountdown(secs)}
    </span>
  );
}

export function LiveCountdownText({
  deadline,
  frozenSecs,
  fallbackSecs,
}: {
  deadline: number | null;
  frozenSecs: number | null;
  fallbackSecs: number | null;
}) {
  const secs = useLiveCountdown(deadline, frozenSecs);
  const resolved = secs ?? fallbackSecs;
  if (resolved === null) return null;
  return <>{formatCountdown(resolved)}</>;
}

export function ArmLiveWritesModal({
  open,
  onOpenChange,
  liveWrites,
  synthetic = false,
  requiresPassword = false,
  deadline = null,
  frozenSecs = null,
  timeoutSecs = 900,
  busy,
  runningJob,
  error,
  onConfirm,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  liveWrites: boolean;
  synthetic?: boolean;
  requiresPassword?: boolean;
  deadline?: number | null;
  frozenSecs?: number | null;
  timeoutSecs?: number;
  busy: boolean;
  runningJob?: boolean;
  error?: string;
  onConfirm: (
    enable: boolean,
    timeoutSecs?: number,
    password?: string,
  ) => Promise<void>;
}) {
  const t = useCopy();
  const [checked, setChecked] = useState(false);
  const [password, setPassword] = useState("");
  const [duration, setDuration] = useState(String(timeoutSecs));
  const expiresInSecs = useLiveCountdown(
    open ? deadline : null,
    open ? frozenSecs : null,
  );

  function handleOpenChange(next: boolean) {
    if (!busy) {
      if (next) setDuration(String(timeoutSecs));
      if (!next) {
        setChecked(false);
        setPassword("");
      }
      onOpenChange(next);
    }
  }

  const durationOptions = [
    { value: "300", label: t("5 minutes", "5 Minuten") },
    { value: "900", label: t("15 minutes (recommended)", "15 Minuten (empfohlen)") },
    { value: "1800", label: t("30 minutes", "30 Minuten") },
    { value: "3600", label: t("60 minutes", "60 Minuten") },
    { value: "0", label: t("Until locked or quit", "Bis Sperre oder Beenden") },
  ];

  return (
    <Modal
      open={open}
      onOpenChange={handleOpenChange}
      title={
        liveWrites
          ? t("Manage live writes mode", "Live-Schreibzugriff verwalten")
          : t("Enable live provider writes?", "Live-Schreibzugriff aktivieren?")
      }
      description={
        liveWrites
          ? t(
              "Disarming immediately blocks new provider writes across all accounts. You can also extend the auto-disarm timer.",
              "Das Deaktivieren sperrt sofort neue Schreibzugriffe für alle Konten. Du kannst den Auto-Deaktivierungs-Timer auch verlängern.",
            )
          : synthetic
            ? t(
                "This lets the synthetic demo sandbox simulate creating folders, saving rules, sorting invented mail, testing invoices, and running mock unsubscribe actions. It automatically returns to read-only when the timer expires or when you close the session.",
                "Damit darf die synthetische Demo-Umgebung Ordner-Erstellung, Regel-Bereitstellung, Bestandssortierung, Test-Rechnungen und Test-Abmeldungen auf erfundenen Mails simulieren. Der Modus kehrt automatisch zu Nur-Lese zurück, wenn der Timer abläuft oder du die Sitzung schließt.",
              )
            : t(
                "This lets Mailroom create folders, publish sorting rules, move or label existing mail, forward verified invoices, and send unsubscribe requests across your connected accounts. It automatically returns to read-only when the timer expires, when you lock the vault, or when you quit Mailroom.",
                "Damit darf Mailroom Ordner anlegen, Sortierregeln aktivieren, vorhandene Mails sortieren oder labeln, geprüfte Rechnungen weiterleiten und Abmeldungen senden. Der Modus kehrt automatisch zu Nur-Lese zurück, wenn der Timer abläuft, der Tresor gesperrt oder Mailroom beendet wird.",
              )
      }
    >
      <div className="page-stack">
        {liveWrites ? (
          <>
            {expiresInSecs !== null && (
              <>
                <Notice tone="info">
                  <span>
                    {runningJob
                      ? t(
                          `Auto-disarms in ${formatCountdown(expiresInSecs)} (paused while a job is running).`,
                          `Automatische Deaktivierung in ${formatCountdown(expiresInSecs)} (pausiert während laufender Aktionen).`,
                        )
                      : t(
                          `Auto-disarms in ${formatCountdown(expiresInSecs)}.`,
                          `Automatische Deaktivierung in ${formatCountdown(expiresInSecs)}.`,
                        )}
                  </span>
                </Notice>
                <span className="sr-only" role="status" aria-live="polite">
                  {expiresInSecs === 60
                    ? t(
                        "One minute remaining before live writes automatically disarm.",
                        "Noch eine Minute bis zur automatischen Deaktivierung des Live-Schreibzugriffs.",
                      )
                    : ""}
                </span>
              </>
            )}
            {runningJob && (
              <Notice tone="warning">
                {t(
                  "An operation is currently running. Returning to read-only prevents new writes, while an already-started operation must be stopped or allowed to settle.",
                  "Eine Aktion läuft derzeit. Der Nur-Lese-Modus verhindert neue Schreibzugriffe; eine bereits gestartete Aktion muss gestoppt oder abgewartet werden.",
                )}
              </Notice>
            )}
            {error && <Notice error>{error}</Notice>}
            <div className="dialog-actions">
              <Action onClick={() => handleOpenChange(false)} disabled={busy}>
                {t("Keep armed", "Aktiv lassen")}
              </Action>
              {timeoutSecs > 0 && !requiresPassword && (
                <Action
                  disabled={busy}
                  onClick={async () => {
                    await onConfirm(true, timeoutSecs);
                  }}
                >
                  {t(
                    `Reset timer (${Math.round(timeoutSecs / 60)}m)`,
                    `Timer zurücksetzen (${Math.round(timeoutSecs / 60)} Min.)`,
                  )}
                </Action>
              )}
              <Action
                primary
                disabled={busy}
                onClick={async () => {
                  await onConfirm(false);
                  setChecked(false);
                }}
              >
                <ShieldCheck size={15} />
                {t("Return to read-only", "Zurück zu Nur-Lese")}
              </Action>
            </div>
          </>
        ) : (
          <>
            {synthetic && (
              <Notice tone="info">
                <span>
                  {t(
                    "Demo session active: actions affect invented local demo mail only, never a live mail provider.",
                    "Demo-Sitzung aktiv: Aktionen betreffen nur erfundene lokale Demo-Mails, niemals ein echtes Postfach.",
                  )}
                </span>
              </Notice>
            )}
            <Choice
              label={t("Auto-disarm timer", "Auto-Deaktivierung")}
              fieldLabel={t(
                "Automatically return to read-only after",
                "Automatisch zurück zu Nur-Lese nach",
              )}
              value={
                durationOptions.some((o) => o.value === duration)
                  ? duration
                  : "900"
              }
              onChange={setDuration}
              options={durationOptions}
            />
            {requiresPassword && (
              <label className="field">
                {t("Master password", "Master-Passwort")}
                <input
                  type="password"
                  autoComplete="current-password"
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                  aria-invalid={Boolean(error)}
                  aria-describedby={error ? "arm-write-error" : undefined}
                  disabled={busy}
                />
              </label>
            )}
            <CheckField checked={checked} onChange={setChecked}>
              {synthetic
                ? t(
                    "I understand that confirmed demo actions will run against my synthetic demo mailbox. Every change still requires its own preview and confirmation.",
                    "Mir ist bewusst, dass bestätigte Demo-Aktionen auf meinem synthetischen Demo-Postfach ausgeführt werden. Jede Änderung erfordert weiterhin eine eigene Vorschau und Bestätigung.",
                  )
                : t(
                    "I understand that confirmed actions can modify my connected mail accounts. Every write still requires its own preview and confirmation.",
                    "Mir ist bewusst, dass bestätigte Aktionen meine verbundenen Mailkonten verändern können. Jede Änderung erfordert weiterhin eine eigene Vorschau und Bestätigung.",
                  )}
            </CheckField>
            {(!checked || (requiresPassword && !password)) && (
              <p id="arm-confirm-hint" className="help">
                {requiresPassword && !password
                  ? t(
                      "Enter your master password and tick the confirmation box to enable live writes.",
                      "Gib dein Master-Passwort ein und hake die Bestätigung an, um Live-Schreibzugriff zu aktivieren.",
                    )
                  : t(
                      "Tick the confirmation checkbox above to enable live writes.",
                      "Hake oben das Bestätigungsfeld an, um Live-Schreibzugriff zu aktivieren.",
                    )}
              </p>
            )}
            {error && (
              <div id="arm-write-error">
                <Notice error>{error}</Notice>
              </div>
            )}
            <div className="dialog-actions">
              <Action onClick={() => handleOpenChange(false)} disabled={busy}>
                {t("Stay read-only", "Im Nur-Lese-Modus bleiben")}
              </Action>
              <Action
                tone="warning"
                disabled={!checked || (requiresPassword && !password) || busy}
                aria-describedby={
                  !checked || (requiresPassword && !password)
                    ? "arm-confirm-hint"
                    : undefined
                }
                onClick={async () => {
                  const entered = password;
                  setPassword("");
                  await onConfirm(
                    true,
                    Number(duration),
                    requiresPassword ? entered : undefined,
                  );
                  setChecked(false);
                }}
              >
                {busy ? (
                  <Busy>{t("Enabling…", "Wird aktiviert…")}</Busy>
                ) : (
                  <>
                    <ShieldAlert size={15} />
                    {t("Enable live writes", "Live-Schreibzugriff aktivieren")}
                  </>
                )}
              </Action>
            </div>
          </>
        )}
      </div>
    </Modal>
  );
}
