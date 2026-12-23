import { Suspense, lazy, useCallback, useEffect, useRef, useState } from "react";
import {
  BookUser,
  CheckCircle2,
  ChevronRight,
  FileText,
  FlaskConical,
  FolderSync,
  History,
  Keyboard,
  LayoutDashboard,
  Lock,
  LockKeyhole,
  Mail,
  MailX,
  Menu,
  Monitor,
  Moon,
  Plus,
  RefreshCw,
  Settings,
  ShieldAlert,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Sun,
  Users,
} from "lucide-react";
import {
  cancelAccount,
  finishInterrupted,
  lockVault,
  readAccountStatus,
  scanAccount,
  setWriteMode,
} from "../api";
import type { AccountStatus } from "../api";
import type { ListScope } from "../backlog-api";
import {
  LanguageContext,
  Action,
  ArmLiveWritesModal,
  Busy,
  CheckField,
  Choice,
  Empty,
  LiveCountdownBadge,
  Modal,
  Notice,
  useCopy,
} from "./components";
import type { Language } from "./components";
import { ConnectForm, VaultForm } from "./Setup";
import { AccountArea } from "./AccountWorkspace";
import type { Page } from "./AccountWorkspace";
import type { SetupVisit } from "./SubscriptionSetup";
import { NavigationDrawer } from "./NavigationDrawer";
import { formatNumber, pluralCount } from "./format";
import { localizedError } from "./status-labels";
import {
  autoScan,
  cycleThemePreference,
  remember,
  stored,
  useShortcutsEnabled,
  useThemePreference,
} from "./preferences";
import type { ThemePreference } from "./preferences";
import { useAccountSession } from "./useAccountSession";

const WorkspaceSettings = lazy(() =>
  import("./Settings").then((m) => ({ default: m.WorkspaceSettings })),
);
const ActivityOverview = lazy(() =>
  import("./ActivityOverview").then((m) => ({ default: m.ActivityOverview })),
);

export function App() {
  const [language, setLanguage] = useState<Language>(
    stored("mailroom.language") === "de" ? "de" : "en",
  );
  const [theme, setTheme] = useThemePreference();

  useEffect(() => {
    document.documentElement.lang = language;
    remember("mailroom.language", language);
  }, [language]);

  return (
    <LanguageContext value={language}>
      <Workbench
        language={language}
        onLanguage={setLanguage}
        theme={theme}
        onTheme={setTheme}
      />
    </LanguageContext>
  );
}

function Workbench({
  language,
  onLanguage,
  theme,
  onTheme,
}: {
  language: Language;
  onLanguage: (value: Language) => void;
  theme: ThemePreference;
  onTheme: (value: ThemePreference) => void;
}) {
  const t = useCopy();
  const {
    status,
    accounts,
    selected,
    setSelected,
    page,
    setPage,
    error,
    setError,
    refresh,
    bumpRefresh,
    liveWritesDeadline,
    liveWritesFrozenSecs,
    loadAccounts,
    applyStatus,
    pushUrl,
  } = useAccountSession(t);
  const [add, setAdd] = useState(false);
  const [menu, setMenu] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [shortcutsEnabled, setShortcutsEnabled] = useShortcutsEnabled();
  const [writeModal, setWriteModal] = useState(false);
  const [writeBusy, setWriteBusy] = useState(false);
  const [writeError, setWriteError] = useState("");
  const [notice, setNotice] = useState("");
  const [pending, setPending] = useState(false);
  const [cleanup, setCleanup] = useState<{
    account: string;
    scope: ListScope;
    /** Counts the times a cleanup was opened, so each one starts fresh. */
    opened: number;
  } | null>(null);
  const [counts, setCounts] = useState<Record<string, number>>({});
  const heading = useRef<HTMLHeadingElement>(null);
  const menuTrigger = useRef<HTMLButtonElement>(null);
  const drawerNavigated = useRef(false);
  const pendingSearchFocusRef = useRef(false);
  const chordRef = useRef<{ key: string; at: number } | null>(null);
  const account = accounts.find((value) => value.id === selected);
  const [setupVisit, setSetupVisit] = useState<
    (SetupVisit & { from: string; scroll: number }) | null
  >(null);

  useEffect(() => {
    if (!pendingSearchFocusRef.current || page !== "senders") return;
    pendingSearchFocusRef.current = false;
    document
      .querySelector<HTMLInputElement>(
        '[data-active-account="true"] input[data-senders-search="true"]',
      )
      ?.focus();
  }, [page, selected]);

  const navigate = useCallback(
    (next: Page, focusHeading = true) => {
      if (menu) drawerNavigated.current = true;
      setSetupVisit(null);
      setPage(next);
      setMenu(false);
      pushUrl(next, selected);
      if (focusHeading) {
        requestAnimationFrame(() => heading.current?.focus());
      }
      window.scrollTo({ top: 0 });
    },
    [menu, pushUrl, selected, setPage],
  );

  function selectAccount(nextId: string) {
    setSelected(nextId);
    setMenu(false);
    pushUrl(page, nextId);
  }

  const selectAccountAndPage = useCallback(
    (nextId: string, nextPage: Page) => {
      if (menu) drawerNavigated.current = true;
      setSelected(nextId);
      setPage(nextPage);
      setMenu(false);
      pushUrl(nextPage, nextId);
      requestAnimationFrame(() => heading.current?.focus());
      window.scrollTo({ top: 0 });
    },
    [menu, pushUrl, setPage, setSelected],
  );

  const cleanUpList = useCallback(
    (account: string, scope: ListScope) => {
      setCleanup((previous) => ({
        account,
        scope,
        opened: (previous?.opened ?? 0) + 1,
      }));
      selectAccountAndPage(account, "backlog");
    },
    [selectAccountAndPage],
  );
  const leaveCleanup = useCallback(() => {
    setCleanup(null);
    heading.current?.focus();
  }, []);
  const visitSetup = useCallback(
    (visit: SetupVisit) => {
      setSetupVisit({ ...visit, from: selected, scroll: window.scrollY });
      selectAccountAndPage(visit.account, visit.page);
    },
    [selected, selectAccountAndPage],
  );
  /** Back to the list that led to the setting, at the same place in it. */
  const returnToSubscriptions = useCallback(() => {
    if (!setupVisit) return;
    selectAccountAndPage(setupVisit.from, "subscriptions");
    setSetupVisit(null);
    requestAnimationFrame(() => window.scrollTo({ top: setupVisit.scroll }));
  }, [setupVisit, selectAccountAndPage]);

  function cycleTheme() {
    onTheme(cycleThemePreference(theme));
  }

  const action = useCallback(
    async (work: () => Promise<AccountStatus>) => {
      setPending(true);
      setNotice("");
      try {
        await applyStatus(await work());
      } catch (err) {
        setNotice(
          localizedError(
            err,
            t,
            t(
              "The action could not start. Your saved work is retained. Try again.",
              "Die Aktion konnte nicht starten. Deine gespeicherte Arbeit bleibt erhalten. Versuche es erneut.",
            ),
          ),
        );
      } finally {
        setPending(false);
      }
    },
    [applyStatus, t],
  );

  const handleAccountCount = useCallback((accountId: string, count: number) => {
    setCounts((previous) =>
      previous[accountId] === count
        ? previous
        : { ...previous, [accountId]: count },
    );
  }, []);

  const handleAccountStatus = useCallback(
    (next: AccountStatus) => {
      void applyStatus(next);
    },
    [applyStatus],
  );

  const handleAccountRefresh = useCallback(() => {
    void loadAccounts();
    bumpRefresh();
  }, [loadAccounts, bumpRefresh]);

  const handleOpenWriteMode = useCallback(() => {
    setWriteError("");
    setWriteModal(true);
  }, []);

  const handleScanAccount = useCallback(
    (accountId: string) => {
      void action(() => scanAccount(accountId));
    },
    [action],
  );

  async function handleWriteMode(
    enable: boolean,
    timeoutSecs?: number,
    password?: string,
  ) {
    setWriteBusy(true);
    setWriteError("");
    try {
      await applyStatus(
        await setWriteMode(enable, enable, timeoutSecs, password),
      );
      setWriteModal(false);
    } catch (err) {
      setWriteError(
        localizedError(
          err,
          t,
          t(
            "Could not change safety mode.",
            "Sicherheitsmodus konnte nicht geändert werden.",
          ),
        ),
      );
    } finally {
      setWriteBusy(false);
    }
  }

  const mailboxNav = [
    {
      page: "overview",
      label: t("Overview", "Übersicht"),
      icon: LayoutDashboard,
    },
    { page: "senders", label: t("Senders", "Absender"), icon: Users },
    {
      page: "recommendations",
      label: t("Recommendations", "Vorschläge"),
      icon: Sparkles,
    },
  ] satisfies { page: Page; label: string; icon: typeof Mail }[];

  const organizeNav = [
    {
      page: "rules",
      label: t("Rules & deploy", "Regeln & Bereitstellung"),
      icon: SlidersHorizontal,
    },
    {
      page: "backlog",
      label: t("Backlog", "Bestand sortieren"),
      icon: FolderSync,
    },
    {
      page: "invoices",
      label: t("Invoices", "Rechnungen"),
      icon: FileText,
    },
    {
      page: "subscriptions",
      label: t("Subscriptions", "Abonnements"),
      icon: MailX,
    },
    {
      page: "addresses",
      label: t("Addresses & wind-down", "Adressen & Abbau"),
      icon: BookUser,
    },
    {
      page: "activity",
      label: t("Activity & undo", "Aktivität & Rücknahme"),
      icon: History,
    },
  ] satisfies { page: Page; label: string; icon: typeof Mail }[];

  const allNav = [...mailboxNav, ...organizeNav];
  const currentTitle =
    allNav.find((item) => item.page === page)?.label ??
    t("Settings", "Einstellungen");

  const subtitles: Record<Page, string> = {
    overview: t(
      "A clearer view of your mailbox.",
      "Ein klarer Blick auf dein Postfach.",
    ),
    senders: t(
      "Find patterns in who sends you mail.",
      "Erkenne Muster in deinen Absendern.",
    ),
    recommendations: t(
      "Useful suggestions, ready for your review.",
      "Nützliche Vorschläge, bereit für deine Prüfung.",
    ),
    rules: t(
      "Edit rules, simulate saved mail, provision folders, and deploy Sieve safely.",
      "Regeln bearbeiten, lokal prüfen, Ordner anlegen und Sieve sicher bereitstellen.",
    ),
    backlog: t(
      "Sort existing mail with previews, journals, flag protection, and undo.",
      "Sortiere deinen Bestand mit Vorschau, Protokoll, Markierungsschutz und Rücknahme.",
    ),
    invoices: t(
      "Review business invoices and forward verified originals to accounting.",
      "Prüfe Geschäftsrechnungen und leite verifizierte Originale an die Buchhaltung weiter.",
    ),
    subscriptions: t(
      "Unsubscribe from bulk senders or mute them into dedicated folders.",
      "Melde Massenabsender ab oder schalte sie in eigene Ordner stumm.",
    ),
    addresses: t(
      "Manage per-service addresses, Gmail forwarding, and account wind-down.",
      "Verwalte Dienstadressen, Gmail-Weiterleitung und den Konto-Abbau.",
    ),
    activity: t(
      "Cross-account health, active 90-day undo windows, and persisted action history.",
      "Kontostatus, aktive 90-Tage-Rücknahmefenster und gespeichertes Aktionsprotokoll.",
    ),
    settings: t(
      "Safety timers, account connections, Takeout import, T3 config, and vault backup.",
      "Sicherheitstimer, Konten, Takeout-Import, T3-Konfiguration und Tresor-Sicherung.",
    ),
  };

  const vaultGated =
    !!status &&
    (status.vault === "absent" ||
      status.vault === "locked" ||
      status.vault === "unavailable");

  const runningJob = status?.job?.progress.state === "running";

  useEffect(() => {
    if (vaultGated || !shortcutsEnabled) return;
    function onKeyDown(e: KeyboardEvent) {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      const target = e.target as HTMLElement | null;
      if (
        target?.closest(
          'input, textarea, select, [contenteditable="true"], [role="textbox"], [role="listbox"], [role="combobox"]',
        )
      ) {
        return;
      }
      if (add || writeModal) return;
      const openOverlay = Boolean(
        document.querySelector(
          '[role="dialog"], [role="alertdialog"], [role="listbox"], [aria-modal="true"]',
        ),
      );
      if (e.key === "?") {
        if (!shortcutsOpen && openOverlay) return;
        e.preventDefault();
        setShortcutsOpen((prev) => !prev);
        chordRef.current = null;
        return;
      }
      if (shortcutsOpen || openOverlay) return;
      if (e.key === "/") {
        e.preventDefault();
        setShortcutsOpen(false);
        chordRef.current = null;
        const searchInput = document.querySelector<HTMLInputElement>(
          '[data-active-account="true"] input[data-senders-search="true"]',
        );
        if (searchInput && !searchInput.closest("[hidden]")) {
          searchInput.focus();
          return;
        }
        pendingSearchFocusRef.current = true;
        navigate("senders", false);
        return;
      }
      const now = Date.now();
      if (
        chordRef.current &&
        chordRef.current.key === "g" &&
        now - chordRef.current.at < 900
      ) {
        chordRef.current = null;
        const map: Record<string, Page> = {
          o: "overview",
          s: "senders",
          m: "recommendations",
          r: "rules",
          b: "backlog",
          i: "invoices",
          u: "subscriptions",
          d: "addresses",
          a: "activity",
          ",": "settings",
        };
        const dest = map[e.key.toLowerCase()];
        if (dest) {
          e.preventDefault();
          setShortcutsOpen(false);
          navigate(dest);
        }
        return;
      }
      if (e.key === "g") {
        chordRef.current = { key: "g", at: now };
      } else {
        chordRef.current = null;
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [vaultGated, shortcutsEnabled, shortcutsOpen, add, writeModal, navigate]);

  const baseLabels = accounts.map(
    (value) =>
      `${value.login} · ${value.provider === "gmail" ? "Gmail" : "mailbox.org"}`,
  );
  const labelCounts = new Map<string, number>();
  for (const label of baseLabels) {
    labelCounts.set(label, (labelCounts.get(label) ?? 0) + 1);
  }
  const accountOptions = accounts.map((value, idx) => {
    const base = baseLabels[idx];
    return {
      value: value.id,
      label:
        (labelCounts.get(base) ?? 0) > 1
          ? `${base} (${value.id.slice(0, 6)})`
          : base,
    };
  });
  const currentAccountLabel =
    accountOptions.find((option) => option.value === selected)?.label ??
    t("All connected accounts", "Alle verbundenen Konten");

  const themeLabel =
    theme === "dark"
      ? t("Dark", "Dunkel")
      : theme === "light"
        ? t("Light", "Hell")
        : t("Auto", "Auto");

  return (
    <>
      <a className="skip-link" href="#main-content">
        {t("Skip to content", "Zum Inhalt springen")}
      </a>
      <div
        className={`workbench ${menu ? "menu-open" : ""} ${vaultGated ? "gated" : ""} ${status?.live_writes ? "live-armed" : ""}`}
      >
        {!vaultGated && (
          <NavigationDrawer
            open={menu}
            onOpenChange={setMenu}
            triggerRef={menuTrigger}
            headingRef={heading}
            shouldFocusHeadingRef={drawerNavigated}
          >
            <a href="/" className="brand">
              <span className="brand-icon">
                <Mail size={20} />
              </span>
              mailroom<span className="brand-dot">.</span>
            </a>
            <div className="account-switcher">
              <span className="nav-section-label m-0">
                {t("Workspace", "Arbeitsbereich")}
              </span>
              {accounts.length > 0 ? (
                <Choice
                  label={t("Select account", "Konto auswählen")}
                  value={selected}
                  onChange={selectAccount}
                  options={accountOptions}
                />
              ) : (
                <span className="muted">
                  {t("No account yet", "Noch kein Konto")}
                </span>
              )}
              <Action
                className="add-account"
                onClick={() => {
                  setMenu(false);
                  setAdd(true);
                }}
              >
                <Plus size={15} />
                {t("Add account", "Konto hinzufügen")}
              </Action>
            </div>
            <nav aria-label={t("Main navigation", "Hauptnavigation")}>
              <span className="nav-section-label">
                {t("Mailbox", "Postfach")}
              </span>
              {mailboxNav.map((item) => (
                <button
                  type="button"
                  className={`nav-item ${page === item.page ? "active" : ""}`}
                  key={item.page}
                  aria-current={page === item.page ? "page" : undefined}
                  onClick={() => navigate(item.page)}
                >
                  <item.icon size={17} />
                  <span>{item.label}</span>
                  {item.page === "recommendations" &&
                    (counts[selected] ?? 0) > 0 && (
                      <span className="nav-count">{counts[selected]}</span>
                    )}
                </button>
              ))}
              <span className="nav-section-label">
                {t("Organize", "Ordnen")}
              </span>
              {organizeNav.map((item) => (
                <button
                  type="button"
                  className={`nav-item ${page === item.page ? "active" : ""}`}
                  key={item.page}
                  aria-current={page === item.page ? "page" : undefined}
                  onClick={() => navigate(item.page)}
                >
                  <item.icon size={17} />
                  <span>{item.label}</span>
                </button>
              ))}
            </nav>
            <div className="sidebar-bottom">
              <button
                type="button"
                className={`nav-item ${page === "settings" ? "active" : ""}`}
                aria-current={page === "settings" ? "page" : undefined}
                onClick={() => navigate("settings")}
              >
                <Settings size={17} />
                <span>{t("Settings", "Einstellungen")}</span>
              </button>
              <div className="local-status">
                <span className={`status-dot ${status?.synthetic ? "amber" : ""}`} />
                {status?.synthetic
                  ? t("Synthetic demo sandbox", "Synthetische Demo")
                  : t("Running on this Mac", "Läuft auf diesem Mac")}
                <small>
                  {status?.synthetic
                    ? t(
                        "Invented local mail only",
                        "Nur erfundene lokale Mails",
                      )
                    : t(
                        "Your workspace stays local",
                        "Dein Arbeitsbereich bleibt lokal",
                      )}
                </small>
              </div>
            </div>
          </NavigationDrawer>
        )}
        <div className="main-shell">
          <header className="topbar">
            {!vaultGated && (
              <button
                type="button"
                className="icon-button mobile-menu"
                ref={menuTrigger}
                onClick={() => setMenu(!menu)}
                aria-label={t("Open navigation", "Navigation öffnen")}
                aria-expanded={menu}
              >
                <Menu size={21} />
              </button>
            )}
            <div className="breadcrumb">
              {vaultGated ? (
                <a href="/" className="brand compact">
                  <span className="brand-icon">
                    <Mail size={18} />
                  </span>
                  mailroom<span className="brand-dot">.</span>
                </a>
              ) : (
                <>
                  <span>Mailroom</span>
                  <ChevronRight size={14} />
                  <span>{currentTitle}</span>
                </>
              )}
            </div>
            <div className="topbar-actions">
              {!vaultGated && status?.synthetic && (
                <span
                  className="demo-badge"
                  title={t(
                    "Synthetic sandbox using invented mail. No live mail accounts are connected.",
                    "Synthetische Demo mit erfundenen Mails. Es sind keine echten Konten verbunden.",
                  )}
                >
                  <FlaskConical size={13} aria-hidden="true" />
                  <span className="badge-full">
                    {t("Demo data", "Demodaten")}
                  </span>
                  <span className="badge-short">{t("Demo", "Demo")}</span>
                </span>
              )}
              {!vaultGated && (
                <button
                  type="button"
                  className={`readonly-badge ${status?.live_writes ? "live" : ""}`}
                  aria-label={
                    status?.live_writes
                      ? t("Live writes armed", "Live-Schreibzugriff aktiv")
                      : t("Provider read-only", "Anbieter nur lesbar")
                  }
                  onClick={() => {
                    setWriteError("");
                    setWriteModal(true);
                  }}
                  title={
                    status?.live_writes
                      ? t(
                          "Live writes armed. Click to manage or return to read-only.",
                          "Live-Schreibzugriff aktiv. Zum Verwalten oder Deaktivieren klicken.",
                        )
                      : t(
                          "Read-only mode. Click to enable Live writes.",
                          "Nur-Lese-Modus. Für Live-Schreibzugriff klicken.",
                        )
                  }
                >
                  {status?.live_writes ? (
                    <>
                      <ShieldAlert size={14} />
                      <span className="badge-full">
                        {t("Live writes armed", "Live-Schreibzugriff aktiv")}
                      </span>
                      <span className="badge-short">{t("Live", "Live")}</span>
                      <LiveCountdownBadge
                        deadline={liveWritesDeadline}
                        frozenSecs={liveWritesFrozenSecs}
                      />
                    </>
                  ) : (
                    <>
                      <ShieldCheck size={14} />
                      <span className="badge-full">
                        {t("Provider read-only", "Anbieter nur lesbar")}
                      </span>
                      <span className="badge-short">
                        {t("Read-only", "Nur-Lese")}
                      </span>
                    </>
                  )}
                </button>
              )}
              {!vaultGated && (
                <button
                  type="button"
                  className="shortcuts-button"
                  onClick={() => setShortcutsOpen(true)}
                  aria-label={t("Keyboard shortcuts", "Tastenkürzel")}
                  title={t("Keyboard shortcuts (?)", "Tastenkürzel (?)")}
                >
                  <Keyboard size={14} />
                  <span className="lock-label">?</span>
                </button>
              )}
              {!vaultGated && status?.source === "vault" && (
                <Action
                  size="compact"
                  className="lock-button"
                  disabled={pending}
                  onClick={() => void action(lockVault)}
                  aria-label={t("Lock vault", "Tresor sperren")}
                >
                  <Lock size={14} />
                  <span className="lock-label">{t("Lock", "Sperren")}</span>
                </Action>
              )}
              <button
                type="button"
                className="theme-toggle"
                onClick={cycleTheme}
                aria-label={t(
                  `Theme: ${themeLabel} (click to switch)`,
                  `Darstellung: ${themeLabel} (klicken zum Wechseln)`,
                )}
                title={t(
                  `Theme: ${themeLabel}`,
                  `Darstellung: ${themeLabel}`,
                )}
              >
                {theme === "dark" ? (
                  <Moon size={14} />
                ) : theme === "light" ? (
                  <Sun size={14} />
                ) : (
                  <Monitor size={14} />
                )}
                <span className="lock-label">{themeLabel}</span>
              </button>
              <Choice
                label={t("Language", "Sprache")}
                value={language}
                onChange={(value) => {
                  if (value === "en" || value === "de") onLanguage(value);
                }}
                options={[
                  { value: "en", label: "English" },
                  { value: "de", label: "Deutsch" },
                ]}
              />
            </div>
          </header>
          <main
            id="main-content"
            tabIndex={-1}
            className={vaultGated ? "setup-main" : "main-content"}
          >
            {error && (
              <Notice error>
                <span>{error}</span>
                <Action
                  size="compact"
                  onClick={() =>
                    void readAccountStatus()
                      .then(applyStatus)
                      .catch((err) =>
                        setError(
                          localizedError(
                            err,
                            t,
                            t(
                              "Still unable to reach Mailroom.",
                              "Mailroom ist weiterhin nicht erreichbar.",
                            ),
                          ),
                        ),
                      )
                  }
                >
                  {t("Retry", "Erneut versuchen")}
                </Action>
              </Notice>
            )}
            {!status ? (
              <Empty
                title={t(
                  "Opening your workspace…",
                  "Dein Arbeitsbereich wird geöffnet…",
                )}
              />
            ) : vaultGated ? (
              <VaultForm
                status={status}
                onOpened={(next) => {
                  void applyStatus(next);
                  bumpRefresh();
                }}
              />
            ) : (
              <>
                <div className="page-heading">
                  <div>
                    <h1 ref={heading} tabIndex={-1}>
                      {currentTitle}
                    </h1>
                    <p className="muted">{subtitles[page]}</p>
                    <div className="page-context">
                      <span>
                        {account && page !== "activity"
                          ? currentAccountLabel
                          : t("All connected accounts", "Alle verbundenen Konten")}
                      </span>
                    </div>
                  </div>
                  {account && page === "overview" && (
                    <Action
                      primary
                      disabled={pending || runningJob}
                      onClick={() => void action(() => scanAccount(account.id))}
                    >
                      <RefreshCw size={16} />
                      {status.job?.progress.state === "cancelled" ||
                      status.job?.progress.state === "failed"
                        ? t("Resume scan", "Erfassung fortsetzen")
                        : t("Scan mailbox", "Postfach erfassen")}
                    </Action>
                  )}
                </div>
                {notice && <Notice error>{notice}</Notice>}
                {runningJob && status.job && (
                  <div className="activity-strip">
                    <span role="status">
                      <Busy>
                        {status.job.operation === "connect"
                          ? t("Connecting account…", "Konto wird verbunden…")
                          : status.job.operation === "scan"
                            ? t("Scanning mailbox…", "Postfach wird erfasst…")
                            : status.job.operation === "backlog"
                              ? t("Sorting backlog…", "Bestand wird sortiert…")
                              : status.job.operation === "folders"
                                ? t("Creating folders…", "Ordner werden angelegt…")
                                : status.job.operation === "sieve"
                                  ? t(
                                      "Publishing filter rules…",
                                      "Filterregeln werden bereitgestellt…",
                                    )
                                  : t("Working…", "In Arbeit…")}
                      </Busy>
                    </span>
                    <span>
                      {status.job.account?.login} ·{" "}
                      {formatNumber(status.job.progress.saved, language)}{" "}
                      {t("headers saved", "Kopfzeilen gespeichert")} ·{" "}
                      {pluralCount(
                        status.job.progress.folders,
                        language,
                        "folder",
                        "folders",
                        "Ordner",
                        "Ordner",
                      )}
                    </span>
                    <Action
                      size="compact"
                      onClick={() => void action(cancelAccount)}
                      disabled={pending}
                    >
                      {t("Stop", "Stoppen")}
                    </Action>
                  </div>
                )}
                {status.job?.progress.state === "failed" && (
                  <Notice error>
                    <span>
                      {status.job.operation === "connect"
                        ? t(
                            "Connection failed. Check the app password in Settings and reconnect.",
                            "Verbindung fehlgeschlagen. Prüfe das App-Passwort in den Einstellungen und verbinde erneut.",
                          )
                        : t(
                            "The operation was interrupted. Saved progress is retained. Resume when ready.",
                            "Die Aktion wurde unterbrochen. Gespeicherter Fortschritt bleibt erhalten. Setze sie bei Bedarf fort.",
                          )}
                    </span>
                    <Action
                      size="compact"
                      onClick={() => {
                        const failedAccount = status.job?.account;
                        if (failedAccount) {
                          selectAccount(failedAccount.id);
                          navigate("settings");
                        } else setAdd(true);
                      }}
                    >
                      {t("Connection settings", "Verbindungseinstellungen")}
                    </Action>
                  </Notice>
                )}
                {status.interrupted.length > 0 && (
                  <Notice tone="warning">
                    <span>
                      {t(
                        `Account setup was interrupted (${status.interrupted.join(", ")}). Clean up or finish it so you can reconnect cleanly.`,
                        `Eine Kontoeinrichtung wurde unterbrochen (${status.interrupted.join(", ")}). Bereinige oder schließe sie ab, um sauber neu zu verbinden.`,
                      )}
                    </span>
                    <div className="actions">
                      {status.interrupted.map((id, idx) => (
                        <Action
                          key={id}
                          size="compact"
                          title={id}
                          onClick={() =>
                            void action(() => finishInterrupted(id))
                          }
                          disabled={pending}
                        >
                          {status.interrupted.length > 1
                            ? t(
                                `Clean up setup #${idx + 1}`,
                                `Einrichtung #${idx + 1} bereinigen`,
                              )
                            : t(
                                "Clean up interrupted setup",
                                "Unterbrochene Einrichtung bereinigen",
                              )}
                        </Action>
                      ))}
                    </div>
                  </Notice>
                )}
                {page === "activity" ? (
                  <Suspense
                    fallback={
                      <div className="lazy-fallback">
                        <Busy>{t("Loading activity…", "Aktivität wird geladen…")}</Busy>
                      </div>
                    }
                  >
                    <ActivityOverview
                      selectedAccount={selected}
                      refresh={refresh}
                      onSelectAccountPage={selectAccountAndPage}
                    />
                  </Suspense>
                ) : accounts.length === 0 ? (
                  page === "settings" ? (
                    <Suspense
                      fallback={
                        <div className="lazy-fallback">
                          <Busy>{t("Loading settings…", "Einstellungen werden geladen…")}</Busy>
                        </div>
                      }
                    >
                      <WorkspaceSettings
                        accounts={accounts}
                        status={status}
                        liveWritesDeadline={liveWritesDeadline}
                        liveWritesFrozenSecs={liveWritesFrozenSecs}
                        onStatus={handleAccountStatus}
                        onRefresh={handleAccountRefresh}
                        onOpenWriteMode={handleOpenWriteMode}
                        shortcutsEnabled={shortcutsEnabled}
                        onShortcutsEnabled={setShortcutsEnabled}
                      />
                    </Suspense>
                  ) : (
                    <section className="panel first-account">
                      <ol
                        className="onboarding-steps"
                        aria-label={t("Setup progress", "Einrichtungsfortschritt")}
                      >
                        <li className="onboarding-step done">
                          <CheckCircle2 size={14} />
                          <span>
                            {status.synthetic
                              ? t("Demo sandbox", "Demo-Sandbox")
                              : t("Vault unlocked", "Tresor entsperrt")}
                          </span>
                        </li>
                        <li className="onboarding-sep" aria-hidden="true">
                          <ChevronRight size={13} />
                        </li>
                        <li className="onboarding-step current" aria-current="step">
                          <span>
                            {status.synthetic
                              ? t("Pick provider", "Anbieter wählen")
                              : t("Connect mailbox", "Postfach verbinden")}
                          </span>
                        </li>
                        <li className="onboarding-sep" aria-hidden="true">
                          <ChevronRight size={13} />
                        </li>
                        <li className="onboarding-step">
                          <span>
                            {status.synthetic
                              ? t("Sample scan", "Beispiel-Scan")
                              : t("Read-only scan", "Nur-Lese-Erfassung")}
                          </span>
                        </li>
                      </ol>
                      <h2>
                        {t(
                          "Bring your mailbox into focus",
                          "Verschaffe dir einen Überblick",
                        )}
                      </h2>
                      <ConnectForm
                        synthetic={status.synthetic}
                        onConnected={(next) => {
                          autoScan(true);
                          void applyStatus(next);
                        }}
                        onRestore={
                          status.source === "vault" || status.synthetic
                            ? () => navigate("settings")
                            : undefined
                        }
                      />
                    </section>
                  )
                ) : (
                  accounts.map((value) => (
                    <AccountArea
                      key={value.id}
                      account={value}
                      accounts={accounts}
                      status={status}
                      hidden={value.id !== selected}
                      page={page}
                      refresh={refresh}
                      running={runningJob}
                      liveWritesDeadline={liveWritesDeadline}
                      liveWritesFrozenSecs={liveWritesFrozenSecs}
                      onNavigate={navigate}
                      onSelectAccountPage={selectAccountAndPage}
                      cleanupScope={
                        cleanup?.account === value.id ? cleanup.scope : null
                      }
                      cleanupOpened={
                        cleanup?.account === value.id ? cleanup.opened : 0
                      }
                      onCleanUp={cleanUpList}
                      onLeaveCleanup={leaveCleanup}
                      onCount={handleAccountCount}
                      onStatus={handleAccountStatus}
                      onRefresh={handleAccountRefresh}
                      onOpenWriteMode={handleOpenWriteMode}
                      onScan={handleScanAccount}
                      shortcutsEnabled={shortcutsEnabled}
                      onShortcutsEnabled={setShortcutsEnabled}
                      visit={setupVisit?.account === value.id ? setupVisit : null}
                      onVisit={visitSetup}
                      onReturn={returnToSubscriptions}
                    />
                  ))
                )}
              </>
            )}
            {!vaultGated && (
              <footer className="workbench-footer">
                <span>
                  <LockKeyhole size={13} />
                  {status?.synthetic
                    ? t(
                        "Synthetic demo sandbox (invented mail)",
                        "Synthetische Demo-Umgebung (erfundene Mails)",
                      )
                    : status?.source === "vault"
                      ? t(
                          "Encrypted local vault",
                          "Verschlüsselter lokaler Tresor",
                        )
                      : t(
                          "Local macOS workspace",
                          "Lokaler macOS-Arbeitsbereich",
                        )}
                </span>
                <span>
                  {status?.live_writes
                    ? t(
                        "Live writes armed for all accounts in this session; every change still requires preview and confirmation.",
                        "Live-Schreibzugriff für alle Konten dieser Sitzung aktiv; jede Änderung erfordert Vorschau und Bestätigung.",
                      )
                    : t(
                        "Read-only mode active. Use the safety badge above when ready to deploy or sort.",
                        "Nur-Lese-Modus aktiv. Nutze das Sicherheitssymbol oben, wenn du bereit zur Ausführung bist.",
                      )}
                </span>
              </footer>
            )}
          </main>
        </div>
      </div>
      <Modal
        open={shortcutsOpen}
        onOpenChange={setShortcutsOpen}
        title={t("Keyboard shortcuts", "Tastenkürzel")}
        description={t(
          "Navigate Mailroom faster without leaving the keyboard.",
          "Navigiere schneller durch Mailroom direkt per Tastatur.",
        )}
      >
        <CheckField
          checked={shortcutsEnabled}
          onChange={setShortcutsEnabled}
        >
          {t(
            "Enable single-key shortcuts (?, /, g)",
            "Einzel-Tastenkürzel aktivieren (?, /, g)",
          )}
        </CheckField>
        <h3 className="mt-md">{t("Actions", "Aktionen")}</h3>
        <ul className="shortcut-list">
          <li>
            <span>
              {t(
                "Open or close this shortcut list",
                "Diese Übersicht öffnen oder schließen",
              )}
            </span>
            <span className="shortcut-keys">
              <kbd>?</kbd>
            </span>
          </li>
          <li>
            <span>{t("Search senders", "Absender suchen")}</span>
            <span className="shortcut-keys">
              <kbd>/</kbd>
            </span>
          </li>
          <li>
            <span>{t("Close open dialog", "Geöffneten Dialog schließen")}</span>
            <span className="shortcut-keys">
              <kbd>Esc</kbd>
            </span>
          </li>
        </ul>
        <h3>{t("Navigation", "Navigation")}</h3>
        <ul className="shortcut-list">
          <li>
            <span>{t("Overview", "Übersicht")}</span>
            <span className="shortcut-keys">
              <kbd>g</kbd>
              <kbd>o</kbd>
            </span>
          </li>
          <li>
            <span>{t("Senders", "Absender")}</span>
            <span className="shortcut-keys">
              <kbd>g</kbd>
              <kbd>s</kbd>
            </span>
          </li>
          <li>
            <span>{t("Recommendations", "Vorschläge")}</span>
            <span className="shortcut-keys">
              <kbd>g</kbd>
              <kbd>m</kbd>
            </span>
          </li>
          <li>
            <span>{t("Rules & deploy", "Regeln & Bereitstellung")}</span>
            <span className="shortcut-keys">
              <kbd>g</kbd>
              <kbd>r</kbd>
            </span>
          </li>
          <li>
            <span>{t("Backlog", "Bestand sortieren")}</span>
            <span className="shortcut-keys">
              <kbd>g</kbd>
              <kbd>b</kbd>
            </span>
          </li>
          <li>
            <span>{t("Invoices", "Rechnungen")}</span>
            <span className="shortcut-keys">
              <kbd>g</kbd>
              <kbd>i</kbd>
            </span>
          </li>
          <li>
            <span>{t("Subscriptions", "Abonnements")}</span>
            <span className="shortcut-keys">
              <kbd>g</kbd>
              <kbd>u</kbd>
            </span>
          </li>
          <li>
            <span>{t("Addresses & wind-down", "Adressen & Abbau")}</span>
            <span className="shortcut-keys">
              <kbd>g</kbd>
              <kbd>d</kbd>
            </span>
          </li>
          <li>
            <span>{t("Activity & undo", "Aktivität & Rücknahme")}</span>
            <span className="shortcut-keys">
              <kbd>g</kbd>
              <kbd>a</kbd>
            </span>
          </li>
          <li>
            <span>{t("Settings", "Einstellungen")}</span>
            <span className="shortcut-keys">
              <kbd>g</kbd>
              <kbd>,</kbd>
            </span>
          </li>
        </ul>
      </Modal>
      <Modal
        open={add}
        onOpenChange={setAdd}
        title={t("Add an account", "Konto hinzufügen")}
      >
        <ConnectForm
          synthetic={status?.synthetic ?? false}
          onCancel={() => setAdd(false)}
          onConnected={(next) => {
            autoScan(true);
            setAdd(false);
            void applyStatus(next);
          }}
        />
      </Modal>
      <ArmLiveWritesModal
        open={writeModal}
        onOpenChange={setWriteModal}
        liveWrites={Boolean(status?.live_writes)}
        synthetic={Boolean(status?.synthetic)}
        requiresPassword={status?.source === "vault"}
        deadline={liveWritesDeadline}
        frozenSecs={liveWritesFrozenSecs}
        timeoutSecs={status?.live_writes_timeout_secs ?? 900}
        busy={writeBusy}
        runningJob={runningJob}
        error={writeError}
        onConfirm={handleWriteMode}
      />
    </>
  );
}
