import { useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import {
  BellOff,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  Copy,
  ExternalLink,
  MailX,
  RefreshCw,
  Search,
  ShieldAlert,
} from "lucide-react";
import {
  clearKeep,
  confirmSubscriptionReview,
  dismissAction,
  openSubscriptionReview,
  previewSubscriptionReview,
  refusedActions,
  resolveUnsubscribe,
} from "../subscriptions-api";
import type {
  SubscriptionReviewPreview,
  SubscriptionReviewView,
  SubscriptionSetAside,
  UnsubscribeMethod,
} from "../subscriptions-api";
import type { Account, Suggestion } from "../api";
import type { ListScope } from "../backlog-api";
import { ListCleanupLink } from "./backlog/ListCleanupLink";
import {
  formatDateTime,
  formatNumber,
  formatShortDate,
  pluralCount,
} from "./format";
import type { SenderFocusScope } from "./Findings";
import { localizedError } from "./status-labels";
import {
  claimName,
  claimSentence,
  reasonSentence,
  suggestionSentence,
} from "./subscription-wording";
import {
  ExpiredAccounts,
  SetupGap,
  useSubscriptionSetups,
} from "./SubscriptionSetup";
import type { SetupVisit } from "./SubscriptionSetup";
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
  Stat,
  StatusBadge,
  useCopy,
} from "./components";

interface SavedCard {
  sender: string;
  method: UnsubscribeMethod;
  uri: string | null;
  to: string | null;
  subject: string | null;
}

const EXTERNAL_METHODS = new Set<UnsubscribeMethod>([
  "one_click",
  "local_mail",
  "mail_app_preparation",
]);

function isScanGap(suggestion: Suggestion): boolean {
  return (
    suggestion.state === "evidence_missing" &&
    (suggestion.reason === "scan_incomplete" ||
      suggestion.reason === "scan_too_old")
  );
}

/** Keeps the keys in the order the user selected them. Of two requests to one
 * list, the server keeps the first. */
function withSelection(
  selected: Record<string, boolean>,
  key: string,
  on: boolean,
): Record<string, boolean> {
  if (Boolean(selected[key]) === on) return selected;
  const { [key]: _, ...others } = selected;
  return { ...others, [key]: on };
}

export function Subscriptions({
  account,
  accounts,
  active = true,
  liveWrites,
  refresh,
  running,
  focusedSenders,
  onClearFocusedSenders,
  onOpenWriteMode,
  onCleanUp,
  onScan,
  onVisit,
}: {
  account: Account;
  accounts: Account[];
  active?: boolean;
  liveWrites: boolean;
  refresh: number;
  running: boolean;
  focusedSenders?: SenderFocusScope | null;
  onClearFocusedSenders?: () => void;
  onOpenWriteMode: () => void;
  onCleanUp: (accountId: string, scope: ListScope) => void;
  onScan: (accountId: string) => void;
  onVisit: (visit: SetupVisit) => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  // The server puts each folder inside the account's Personal or Business folder.
  const defaultFolder = language === "de" ? "Stummgeschaltet" : "Muted";
  const [view, setView] = useState<SubscriptionReviewView | null>(null);
  const [allAccounts, setAllAccounts] = useState(false);
  const [query, setQuery] = useState("");
  const [page, setPage] = useState(0);
  const [methods, setMethods] = useState<Record<string, UnsubscribeMethod>>({});
  const [batchMethod, setBatchMethod] = useState<UnsubscribeMethod | "">("");
  const [selected, setSelected] = useState<Record<string, boolean>>({});
  const [personalFolder, setPersonalFolder] = useState(defaultFolder);
  const [businessFolder, setBusinessFolder] = useState(defaultFolder);
  const [preview, setPreview] = useState<SubscriptionReviewPreview | null>(
    null,
  );
  const [setAside, setSetAside] = useState<SubscriptionSetAside[]>([]);
  const [reviewChanged, setReviewChanged] = useState(false);
  const changedNotice = useRef<HTMLDivElement>(null);
  const [savedCards, setSavedCards] = useState<SavedCard[]>([]);
  const [confirmed, setConfirmed] = useState(false);
  const [mailConfirmed, setMailConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [asOf, setAsOf] = useState(() => Math.floor(Date.now() / 1000));

  useEffect(() => {
    const translate = (prev: string) =>
      prev === "Stummgeschaltet" || prev === "Muted" ? defaultFolder : prev;
    setPersonalFolder(translate);
    setBusinessFolder(translate);
  }, [defaultFolder]);

  useEffect(() => {
    if (!active || preview || !Object.values(selected).some(Boolean)) return;
    function onKeyDown(e: KeyboardEvent) {
      if (
        e.key === "Escape" &&
        !document.querySelector('[role="dialog"], [role="listbox"], [aria-modal="true"]')
      ) {
        setSelected({});
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [active, preview, selected]);

  const accountLogins = useMemo(
    () => new Map(accounts.map((a) => [a.id, a.login])),
    [accounts],
  );

  const hasFocus = Boolean(
    focusedSenders &&
      (focusedSenders.senders.length > 0 || focusedSenders.domains.length > 0),
  );
  const focusedMatches = useCallback(
    (sender: string, domain: string | null) => {
      if (!focusedSenders) return false;
      const senderSet = new Set(
        focusedSenders.senders.map((s) => s.toLowerCase()),
      );
      const domainSet = new Set(
        focusedSenders.domains.map((d) => d.toLowerCase()),
      );
      return (
        senderSet.has(sender.toLowerCase()) ||
        Boolean(domain && domainSet.has(domain.toLowerCase()))
      );
    },
    [focusedSenders],
  );

  const load = useCallback(async () => {
    setError("");
    const now = Math.floor(Date.now() / 1000);
    setAsOf(now);
    try {
      setView(await openSubscriptionReview(now));
    } catch (err) {
      setError(
        localizedError(
          err,
          t,
          t(
            "Could not load subscriptions. Scan your mailbox first.",
            "Abonnements konnten nicht geladen werden. Erfasse zuerst dein Postfach.",
          ),
        ),
      );
    }
  }, [account.id, t]);

  useEffect(() => {
    if (running || !active) return;
    void load();
  }, [active, load, refresh, running]);
  const setups = useSubscriptionSetups(
    (view?.accounts ?? []).map((a) => a.account),
    view,
  );

  useEffect(() => {
    const gone = (view?.accounts ?? []).flatMap((acc) =>
      acc.report.rows
        .map((row) => ({ row, key: `${acc.account}:${row.id}` }))
        .filter(({ row, key }) => methods[key] && !row.methods.includes(methods[key])),
    );
    if (gone.length === 0) return;
    setMethods((prev) => {
      const next = { ...prev };
      for (const { key } of gone) delete next[key];
      return next;
    });
    setSelected((prev) => ({
      ...prev,
      ...Object.fromEntries(gone.map(({ key }) => [key, false])),
    }));
  }, [view, methods]);

  const visibleAccounts = useMemo(
    () =>
      (view?.accounts ?? []).filter(
        (a) => allAccounts || a.account === account.id,
      ),
    [view, allAccounts, account.id],
  );

  const allRows = useMemo(
    () =>
      visibleAccounts.flatMap((acc) =>
        acc.report.rows.map((row) => ({
          accountId: acc.account,
          row,
          key: `${acc.account}:${row.id}`,
        })),
      ),
    [visibleAccounts],
  );

  const filteredRows = useMemo(() => {
    const base = hasFocus
      ? allRows.filter(({ row }) => focusedMatches(row.sender, row.domain))
      : allRows;
    const q = query.trim().toLowerCase();
    if (!q) return base;
    return base.filter(({ row, accountId }) =>
      `${row.sender} ${row.domain ?? ""} ${row.recipient} ${accountLogins.get(accountId) ?? ""}`
        .toLowerCase()
        .includes(q),
    );
  }, [allRows, query, accountLogins, hasFocus, focusedMatches]);

  const history = useMemo(
    () =>
      visibleAccounts.flatMap((acc) =>
        acc.history.map((entry) => ({ accountId: acc.account, entry })),
      ),
    [visibleAccounts],
  );

  const perPage = 25;
  const pages = Math.max(1, Math.ceil(filteredRows.length / perPage));
  const currentPage = Math.min(page, pages - 1);
  const pageRows = filteredRows.slice(
    currentPage * perPage,
    (currentPage + 1) * perPage,
  );

  function buildSelections() {
    const rows = new Map(allRows.map((r) => [r.key, r]));
    return Object.keys(selected).flatMap((key) => {
      const found = selected[key] ? rows.get(key) : undefined;
      const method = methods[key];
      if (!found || !method) return [];
      const { accountId, row } = found;
      return { account: accountId, subscription: row.id, method };
    });
  }

  const selectedRows = allRows.filter(({ key }) => Boolean(selected[key]));
  const commonMethods = useMemo(() => {
    if (selectedRows.length === 0) return [];
    return selectedRows[0].row.methods.filter((method) =>
      selectedRows.every(({ row }) => row.methods.includes(method)),
    );
  }, [selectedRows]);
  const effectiveBatchMethod = commonMethods.includes(
    batchMethod as UnsubscribeMethod,
  )
    ? batchMethod
    : "";
  const selections = buildSelections();
  const hasExternalSelection = selections.some((s) =>
    EXTERNAL_METHODS.has(s.method),
  );
  const previewHasExternal = Boolean(
    preview?.previews
      .flatMap((p) => p.actions)
      .some((a) => EXTERNAL_METHODS.has(a.method)),
  );

  // A changed review replaces the open one, and the user may be at its end.
  useEffect(() => {
    if (preview && reviewChanged) changedNotice.current?.focus();
  }, [preview, reviewChanged]);

  /** Tells two lists of one sender apart. */
  function listName(list: { recipient: string; list_id: string | null }) {
    const address = list.recipient || t("unknown address", "unbekannte Adresse");
    const id = list.list_id ? `, ${t("list", "Liste")} ${list.list_id}` : "";
    return `${t("to", "an")} ${address}${id}`;
  }

  function whySetAside(action: SubscriptionSetAside) {
    const row = view?.accounts
      .find((acc) => acc.account === action.account)
      ?.report.rows.find((r) => r.id === action.subscription);
    const sender = row?.sender ?? t("this sender", "diesem Absender");
    const why = reasonSentence(
      action.reason,
      { sender, recipient: row?.recipient },
      t,
    );
    const login = accountLogins.get(action.account) ?? action.account;
    const list = row ? `, ${listName(row)}` : "";
    return `${login}${list}, ${methodLabel(action.method)}: ${why}`;
  }

  function openReview(
    review: SubscriptionReviewPreview,
    aside: SubscriptionSetAside[],
    changed: boolean,
  ) {
    setConfirmed(false);
    setMailConfirmed(false);
    setSetAside([...aside, ...review.set_aside]);
    setReviewChanged(changed);
    setPreview(review);
  }

  async function runPreview() {
    if (selectedRows.length === 0) {
      setError(
        t(
          "Select at least one subscription first.",
          "Wähle zuerst mindestens ein Abonnement aus.",
        ),
      );
      return;
    }
    if (selections.length < selectedRows.length) {
      setError(
        t(
          "Choose a method for every selected subscription first.",
          "Wähle zuerst für jedes ausgewählte Abonnement eine Methode.",
        ),
      );
      return;
    }
    setBusy(true);
    setError("");
    setMessage("");
    try {
      openReview(
        await previewSubscriptionReview({
          as_of: asOf,
          selections,
          folders: {
            personal: personalFolder.trim() || defaultFolder,
            business: businessFolder.trim() || defaultFolder,
          },
        }),
        [],
        false,
      );
    } catch (err) {
      const refused = refusedActions(err);
      setError(
        refused.map(whySetAside).join(" ") || localizedError(
          err,
          t,
          t(
            "Could not preview subscription actions.",
            "Abo-Vorschau fehlgeschlagen.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  async function confirmActions() {
    if (!preview || !confirmed) return;
    if (preview.local_mail_confirmation && !mailConfirmed) return;
    setBusy(true);
    setError("");
    try {
      const preparedCards: SavedCard[] = preview.previews
        .flatMap((p) => p.actions)
        .filter((a) => a.copy_card?.uri || a.copy_card?.to)
        .map((a) => ({
          sender: a.sender,
          method: a.method,
          uri: a.copy_card?.uri ?? null,
          to: a.copy_card?.to ?? null,
          subject: a.copy_card?.subject ?? null,
        }));
      const next = await confirmSubscriptionReview(preview);
      if ("review" in next) {
        if (next.review) {
          openReview(next.review, next.set_aside, true);
        } else {
          setPreview(null);
          setError(next.set_aside.map(whySetAside).join(" "));
        }
        return;
      }
      setView(next);
      setSelected({});
      setMethods({});
      setBatchMethod("");
      setPreview(null);
      setConfirmed(false);
      setMailConfirmed(false);
      if (preparedCards.length > 0) setSavedCards(preparedCards);
      setMessage(
        t(
          "Selected subscription actions processed. Review prepared links and history below.",
          "Ausgewählte Abo-Aktionen ausgeführt. Prüfe vorbereitete Links und den Verlauf unten.",
        ),
      );
    } catch (err) {
      setError(
        localizedError(
          err,
          t,
          t(
            "Subscription action failed or was refused. Refresh before retrying.",
            "Abo-Aktion fehlgeschlagen oder abgelehnt. Aktualisiere vor einem neuen Versuch.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  async function changeEntry(
    change: Promise<SubscriptionReviewView>,
    done: string,
    failed: string,
  ) {
    setBusy(true);
    setError("");
    try {
      setView(await change);
      setMessage(done);
    } catch (err) {
      setError(localizedError(err, t, failed));
    } finally {
      setBusy(false);
    }
  }

  // A gap in the scan concerns the whole account, so the page names it once.
  const scanGaps = visibleAccounts.flatMap((acc) => {
    const gap = acc.report.rows
      .map((row) => row.suggestion)
      .find(isScanGap);
    return gap ? [{ accountId: acc.account, gap }] : [];
  });
  const noMethod = { value: "", label: t("Choose a method…", "Methode wählen…") };

  const methodLabel = (method: UnsubscribeMethod) =>
    ({
      one_click: t("Automatic unsubscribe", "Automatische Abmeldung"),
      local_mail: t("Send unsubscribe email", "Abmelde-E-Mail senden"),
      mail_app_preparation: t("Open in Mail app", "In Mail-App öffnen"),
      browser_preparation: t("Browser link card", "Browser-Link anzeigen"),
      retirement_preparation: t(
        "Address retirement prep",
        "Adress-Stilllegung vorbereiten",
      ),
      mute: t("Mute (local rule, mark read)", "Stummschalten (lokale Regel)"),
      remove_mute: t("Remove mute", "Stummschaltung aufheben"),
      keep: t("Keep as is", "Behalten"),
    })[method];

  return (
    <div className="page-stack">
      {!liveWrites && !view?.synthetic && (
        <Notice tone="info">
          <ShieldAlert size={16} />
          <span>
            {t(
              "Read-only mode is active. Previewing actions, saving local mutes, preparing browser cards, and resolving uncertain entries work now; sending unsubscribe requests requires Live writes.",
              "Der Nur-Lese-Modus ist aktiv. Vorschau, lokale Stummschaltungen, Browser-Karten und Klärung funktionieren sofort; das Versenden von Abmeldeanfragen erfordert Live-Schreibzugriff.",
            )}
          </span>
          <Action size="compact" tone="warning" onClick={onOpenWriteMode}>
            {t("Enable live writes", "Live-Schreibzugriff aktivieren")}
          </Action>
        </Notice>
      )}
      {hasFocus && focusedSenders && (
        <Notice tone="info">
          <span>
            {pluralCount(
              focusedSenders.senders.length || focusedSenders.domains.length,
              language,
              "sender",
              "senders",
              "Absender",
              "Absender",
            )}{" "}
            {t("focused from Senders", "aus Absender übernommen")}
          </span>
          {onClearFocusedSenders && (
            <Action size="compact" onClick={onClearFocusedSenders}>
              {t("Show all subscriptions", "Alle Abos anzeigen")}
            </Action>
          )}
        </Notice>
      )}
      {view && view.recovering_accounts.length > 0 && (
        <Notice tone="warning">
          {t(
            `Skipped recovering accounts until fresh scan completes: ${view.recovering_accounts.join(", ")}`,
            `Wiederhergestellte Konten bis zur neuen Erfassung übersprungen: ${view.recovering_accounts.join(", ")}`,
          )}
        </Notice>
      )}
      {scanGaps.map(({ accountId, gap }) => (
        <Notice tone="info" key={accountId}>
          <span>
            {allAccounts && `${accountLogins.get(accountId) ?? accountId}: `}
            {suggestionSentence(gap, language)}
          </span>
          <Action
            size="compact"
            disabled={busy || running}
            onClick={() => onScan(accountId)}
          >
            {t("Scan now", "Jetzt erfassen")}
          </Action>
        </Notice>
      ))}
      {error && <Notice error>{error}</Notice>}
      {message && (
        <Notice>
          <CheckCircle2 size={16} />
          <span>{message}</span>
        </Notice>
      )}

      {savedCards.length > 0 && (
        <section className="panel">
          <div className="section-heading">
            <h2>
              {t(
                "Prepared unsubscribe links & cards",
                "Vorbereitete Abmelde-Links & Karten",
              )}
            </h2>
            <Action size="compact" onClick={() => setSavedCards([])}>
              {t("Clear cards", "Karten schließen")}
            </Action>
          </div>
          <div className="page-stack">
            {savedCards.map((card, i) => (
              <div className="proposal-card" key={i}>
                <div>
                  <strong>{card.sender}</strong>
                  {card.uri && (
                    <p className="help">
                      <code>{card.uri}</code>
                    </p>
                  )}
                  {card.to && (
                    <p className="help">
                      {t("To", "An")}: <code>{card.to}</code>
                      {card.subject ? ` · ${card.subject}` : ""}
                    </p>
                  )}
                </div>
                <div className="actions">
                  {card.uri && (
                    <>
                      <Action
                        size="compact"
                        onClick={() => {
                          void navigator.clipboard?.writeText(card.uri!);
                          setMessage(t("Link copied.", "Link kopiert."));
                        }}
                      >
                        <Copy size={13} />
                        {t("Copy link", "Link kopieren")}
                      </Action>
                      <a
                        className="button compact"
                        href={card.uri}
                        target="_blank"
                        rel="noreferrer"
                      >
                        <ExternalLink size={13} />
                        {t("Open link", "Link öffnen")}
                      </a>
                    </>
                  )}
                </div>
              </div>
            ))}
          </div>
        </section>
      )}

      <section className="panel">
        <div className="section-heading">
          <div>
            <h2>
              {t(
                "Unsubscribe & volume-cutting pass",
                "Abmeldungen & Stummschaltung",
              )}
            </h2>
            <p className="muted">
              {t(
                "Unread bulk senders are ranked by volume. Unsubscribe automatically, prepare a browser link, or mute directly to dedicated folders (marked read).",
                "Ungelesene Massenabsender sind nach Volumen sortiert. Melde dich automatisch ab, bereite einen Link vor oder schalte sie lokal stumm.",
              )}
            </p>
          </div>
          <Action onClick={() => void load()} disabled={busy}>
            <RefreshCw size={15} />
            {t("Refresh", "Aktualisieren")}
          </Action>
        </div>

        <div className="stats compact">
          <Stat
            label={t("Subscriptions found", "Gefundene Abos")}
            value={formatNumber(allRows.length, language)}
          />
          <Stat
            label={t("Suggested", "Vorgeschlagen")}
            value={formatNumber(
              allRows.filter(({ row }) => row.suggestion.state === "suggested")
                .length,
              language,
            )}
          />
          <Stat
            label={t("Selected", "Ausgewählt")}
            value={formatNumber(selectedRows.length, language)}
          />
          <Stat
            label={t("History entries", "Verlaufseinträge")}
            value={formatNumber(history.length, language)}
          />
        </div>

        <Details
          title={t(
            "Muted destination folders",
            "Zielordner für Stummschaltung",
          )}
        >
          <div className="settings-form">
            <label className="field">
              {t("Personal muted folder", "Privater Stumm-Ordner")}
              <input
                value={personalFolder}
                onChange={(e) => setPersonalFolder(e.target.value)}
              />
            </label>
            <label className="field">
              {t("Business muted folder", "Geschäftlicher Stumm-Ordner")}
              <input
                value={businessFolder}
                onChange={(e) => setBusinessFolder(e.target.value)}
              />
            </label>
          </div>
        </Details>

        <div className="toolbar">
          <label className="search">
            <Search size={16} />
            <input
              type="search"
              aria-label={t("Search subscriptions", "Abonnements suchen")}
              placeholder={t(
                "Filter sender, domain, or recipient…",
                "Absender, Domain oder Empfänger filtern…",
              )}
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
                setPage(0);
              }}
            />
          </label>
          {accounts.length > 1 && (
            <CheckField
              checked={allAccounts}
              onChange={(next) => {
                setAllAccounts(next);
                setPage(0);
              }}
            >
              {t("All connected accounts", "Alle verbundenen Konten")}
            </CheckField>
          )}
          {filteredRows.length > 0 && (
            <div className="actions">
              <Action
                size="compact"
                onClick={() => {
                  let next = selected;
                  for (const { key } of filteredRows.slice(0, 64))
                    next = withSelection(next, key, true);
                  setSelected(next);
                }}
              >
                {t("Select visible", "Sichtbare wählen")}
              </Action>
              <Action
                size="compact"
                onClick={() => {
                  setSelected({});
                }}
              >
                {t("Clear selection", "Auswahl leeren")}
              </Action>
            </div>
          )}
        </div>

        {allRows.length === 0 ? (
          <Empty
            headingLevel={3}
            title={t(
              "No bulk subscriptions detected",
              "Keine Massen-Abonnements erkannt",
            )}
          >
            {t(
              "Run a mailbox scan to discover newsletters and bulk senders with List-Unsubscribe headers.",
              "Starte eine Postfacherfassung, um Newsletter und Massenabsender mit List-Unsubscribe-Kopfzeilen zu erkennen.",
            )}
          </Empty>
        ) : filteredRows.length === 0 ? (
          <Empty
            headingLevel={3}
            title={t(
              "No matching subscriptions",
              "Keine passenden Abonnements",
            )}
            action={
              hasFocus && onClearFocusedSenders ? (
                <Action size="compact" onClick={onClearFocusedSenders}>
                  {t("Show all subscriptions", "Alle Abos anzeigen")}
                </Action>
              ) : undefined
            }
          >
            {t(
              "Try clearing the search filter or showing all subscriptions.",
              "Leere das Suchfeld oder zeige alle Abonnements an.",
            )}
          </Empty>
        ) : (
          <>
            <ExpiredAccounts
              accounts={accounts.filter((a) => allAccounts || a.id === account.id)}
              setups={setups}
              onVisit={onVisit}
            />
            <div className="table-scroll" tabIndex={0}>
              <table className="subscriptions-table">
                <thead>
                  <tr>
                    <th scope="col">{t("Select", "Wahl")}</th>
                    <th scope="col">{t("Sender", "Absender")}</th>
                    {allAccounts && <th scope="col">{t("Account", "Konto")}</th>}
                    <th scope="col" className="numeric">
                      {t("Last 12 mo.", "Letzte 12 Mon.")}
                    </th>
                    <th scope="col" className="numeric">{t("Unread", "Ungelesen")}</th>
                    <th scope="col">{t("Method", "Methode")}</th>
                  </tr>
                </thead>
                <tbody>
                  {pageRows.map(({ accountId, row, key }) => (
                    <tr
                      key={key}
                      className={selected[key] ? "row-selected" : undefined}
                    >
                      <td className="sub-check">
                        <CheckField
                          checked={Boolean(selected[key])}
                          onChange={(checked) =>
                            setSelected((prev) =>
                              withSelection(prev, key, checked),
                            )
                          }
                        >
                          <span className="sr-only">{row.sender}</span>
                        </CheckField>
                      </td>
                      <td className="sub-sender">
                        <strong>{row.sender}</strong>
                        <small className="muted">
                          {row.domain ?? "—"} · {row.recipient || "—"}
                        </small>
                        {row.suggestion.state !== "not_suggested" &&
                          !isScanGap(row.suggestion) && (
                            <p className="help">
                              {suggestionSentence(row.suggestion, language)}
                            </p>
                          )}
                        {row.suggestion.state === "suggested" && (
                          <Details
                            title={t("Delivery dates", "Ankunftstage")}
                          >
                            {row.suggestion.dates
                              .map((day) =>
                                formatShortDate(
                                  Date.parse(`${day}T12:00`) / 1000,
                                  language,
                                ),
                              )
                              .join(" · ")}
                          </Details>
                        )}
                        <div className="actions">
                          <ListCleanupLink
                            account={accountId}
                            listId={row.list_id}
                            recipient={row.recipient}
                            onOpen={onCleanUp}
                          />
                          {row.alias && (
                            <Action
                              size="compact"
                              aria-label={`${t("Show alias", "Alias anzeigen")}: ${row.alias}, ${row.sender}`}
                              onClick={() =>
                                onVisit({
                                  account: accountId,
                                  page: "addresses",
                                  target: row.alias!,
                                })
                              }
                            >
                              {t("Show alias", "Alias anzeigen")}
                            </Action>
                          )}
                        </div>
                      </td>
                      {allAccounts && (
                        <td className="sub-account">
                          {accountLogins.get(accountId) ?? accountId}
                        </td>
                      )}
                      <td
                        className="numeric sub-count"
                        data-label={t("Last 12 mo.", "Letzte 12 Mon.")}
                      >
                        {formatNumber(row.count_12_months, language)}
                      </td>
                      <td
                        className="numeric sub-count"
                        data-label={t("Unread", "Ungelesen")}
                      >
                        {formatNumber(row.unread_volume, language)}
                      </td>
                      <td className="sub-method">
                        <Choice
                          label={`${t("Method for", "Methode für")} ${row.sender}`}
                          value={methods[key] ?? ""}
                          onChange={(value) =>
                            setMethods((prev) => {
                              const next = { ...prev };
                              if (value) next[key] = value as UnsubscribeMethod;
                              else delete next[key];
                              return next;
                            })
                          }
                          options={[
                            noMethod,
                            ...row.methods.map((m) => ({
                              value: m,
                              label: methodLabel(m),
                            })),
                          ]}
                        />
                        {row.request_blocked_by.length > 0 && (
                          <p className="help">
                            {t(
                              "An earlier request may already have gone out. Settle it in the history below before you ask again.",
                              "Eine frühere Abmeldung ist vielleicht schon verschickt. Kläre sie unten im Verlauf, bevor du dich noch einmal abmeldest.",
                            )}
                          </p>
                        )}
                        <SetupGap
                          row={row}
                          chosen={methods[key]}
                          setup={setups[accountId]}
                          account={accounts.find((a) => a.id === accountId)}
                          methodLabel={methodLabel}
                          onVisit={onVisit}
                        />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            {filteredRows.length > perPage && (
              <div className="pagination">
                <span className="muted">
                  {formatNumber(currentPage * perPage + 1, language)}–
                  {formatNumber(
                    Math.min((currentPage + 1) * perPage, filteredRows.length),
                    language,
                  )}{" "}
                  / {formatNumber(filteredRows.length, language)}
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
      </section>

      {selectedRows.length > 0 && (
        <div
          className="sticky-action-bar"
          role="region"
          aria-label={t(
            "Batch subscription actions",
            "Sammelaktionen für Abonnements",
          )}
        >
          <div>
            <strong role="status" aria-live="polite">
              {pluralCount(
                selectedRows.length,
                language,
                "subscription selected",
                "subscriptions selected",
                "Abonnement ausgewählt",
                "Abonnements ausgewählt",
              )}
            </strong>
            <span className="help ml-sm">
              {selections.length < selectedRows.length
                ? t(
                    "Choose a method for each selected subscription",
                    "Wähle für jedes ausgewählte Abonnement eine Methode",
                  )
                : hasExternalSelection
                ? t(
                    "Includes external unsubscribe action(s)",
                    "Enthält externe Abmeldeaktion(en)",
                  )
                : t(
                    "Local / preparation actions only (works in read-only mode)",
                    "Nur lokale / vorbereitende Aktionen (auch im Nur-Lese-Modus)",
                  )}
            </span>
          </div>
          <div className="actions">
            {commonMethods.length > 0 && (
              <>
                <Choice
                  label={t(
                    "Method for selected",
                    "Methode für ausgewählte Abonnements",
                  )}
                  value={effectiveBatchMethod}
                  onChange={(val) =>
                    setBatchMethod(val as UnsubscribeMethod)
                  }
                  options={[
                    noMethod,
                    ...commonMethods.map((m) => ({
                      value: m,
                      label: methodLabel(m),
                    })),
                  ]}
                />
                <Action
                  size="compact"
                  disabled={!effectiveBatchMethod || busy}
                  onClick={() => {
                    if (!effectiveBatchMethod) return;
                    const chosen = effectiveBatchMethod as UnsubscribeMethod;
                    setMethods((prev) => {
                      const next = { ...prev };
                      for (const { key } of selectedRows) {
                        next[key] = chosen;
                      }
                      return next;
                    });
                    setMessage(
                      t(
                        `Updated method to “${methodLabel(chosen)}” for selected subscriptions.`,
                        `Methode für ausgewählte Abonnements auf „${methodLabel(chosen)}“ gesetzt.`,
                      ),
                    );
                  }}
                >
                  {t("Apply method", "Methode übernehmen")}
                </Action>
              </>
            )}
            <Action primary onClick={() => void runPreview()} disabled={busy}>
              {busy ? (
                <Busy>{t("Preparing preview…", "Vorschau wird erstellt…")}</Busy>
              ) : (
                <>
                  <MailX size={15} />
                  {t(
                    "Preview selected actions",
                    "Ausgewählte Aktionen prüfen",
                  )}
                </>
              )}
            </Action>
          </div>
        </div>
      )}

      {history.length > 0 && (
        <section className="panel">
          <h2>
            {t("Subscription action history", "Verlauf der Abo-Aktionen")}
          </h2>
          <div className="table-scroll" tabIndex={0}>
            <table>
              <thead>
                <tr>
                  <th scope="col">
                    {t("What happened", "Was passiert ist")}
                  </th>
                  <th scope="col">{t("Resolution", "Klärung")}</th>
                </tr>
              </thead>
              <tbody>
                {history.map(({ accountId, entry }) => (
                  <tr key={`${accountId}:${entry.id}`}>
                    <td>
                      {claimSentence(
                        entry.claim,
                        {
                          sender: entry.sender_key,
                          recipient: entry.list?.recipient,
                        },
                        t,
                      )}
                      <p className="help">
                        {methodLabel(entry.method)} ·{" "}
                        {claimName(entry.claim, t)}
                      </p>
                      <p className="help">
                        {[
                          accountLogins.get(accountId) ?? accountId,
                          formatDateTime(entry.time, language),
                          entry.list?.list_id,
                        ]
                          .filter(Boolean)
                          .join(" · ")}
                      </p>
                    </td>
                    <td>
                      <div className="cell-actions">
                        {entry.needs_attention && (
                          <StatusBadge
                            status="review"
                            label={t("Needs attention", "Prüfung nötig")}
                          />
                        )}
                        {entry.claim === "kept" && !entry.earlier && (
                          <Action
                            size="compact"
                            disabled={busy}
                            onClick={() =>
                              void changeEntry(
                                clearKeep(accountId, entry.id, asOf),
                                t("Keep cleared.", "Behalten aufgehoben."),
                                t(
                                  "Could not clear Keep.",
                                  "Behalten konnte nicht aufgehoben werden.",
                                ),
                              )
                            }
                          >
                            {t("Clear Keep", "Behalten aufheben")}
                          </Action>
                        )}
                        {entry.needs_attention &&
                          entry.claim !== "outcome_unknown" && (
                            <Action
                              size="compact"
                              disabled={busy}
                              onClick={() =>
                                void changeEntry(
                                  dismissAction(accountId, entry.id, asOf),
                                  t("Dismissed.", "Als erledigt vermerkt."),
                                  t(
                                    "Could not dismiss this entry.",
                                    "Der Eintrag konnte nicht als erledigt vermerkt werden.",
                                  ),
                                )
                              }
                            >
                              {t("Dismiss", "Als erledigt")}
                            </Action>
                          )}
                        {(entry.status === "uncertain" ||
                          entry.status === "intent") && (
                          <>
                            <Action
                              size="compact"
                              disabled={busy}
                              onClick={async () => {
                                setBusy(true);
                                setError("");
                                try {
                                  await resolveUnsubscribe(
                                    accountId,
                                    entry.id,
                                    "sent",
                                    asOf,
                                  );
                                  setMessage(
                                    t(
                                      "Marked as sent.",
                                      "Als gesendet vermerkt.",
                                    ),
                                  );
                                  await load();
                                } catch (err) {
                                  setError(
                                    localizedError(
                                      err,
                                      t,
                                      t(
                                        "Could not resolve entry.",
                                        "Klärung fehlgeschlagen.",
                                      ),
                                    ),
                                  );
                                } finally {
                                  setBusy(false);
                                }
                              }}
                            >
                              {t("Mark sent", "Als gesendet")}
                            </Action>
                            <Action
                              size="compact"
                              disabled={busy}
                              onClick={async () => {
                                setBusy(true);
                                setError("");
                                try {
                                  await resolveUnsubscribe(
                                    accountId,
                                    entry.id,
                                    "not_sent",
                                    asOf,
                                  );
                                  setMessage(
                                    t(
                                      "Marked as not sent.",
                                      "Als nicht gesendet vermerkt.",
                                    ),
                                  );
                                  await load();
                                } catch (err) {
                                  setError(
                                    localizedError(
                                      err,
                                      t,
                                      t(
                                        "Could not resolve entry.",
                                        "Klärung fehlgeschlagen.",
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
          if (!busy && !open) setPreview(null);
        }}
        title={t(
          "Review exact subscription actions",
          "Genaue Abo-Aktionen bestätigen",
        )}
        wide
      >
        {preview && (
          <div className="page-stack">
            {view?.synthetic && (
              <p className="help">
                {t(
                  "This is a demo with made-up mail. Mailroom contacts no one and opens nothing.",
                  "Das ist eine Demo mit erfundenen Mails. Mailroom kontaktiert niemanden und öffnet nichts.",
                )}
              </p>
            )}
            {reviewChanged && (
              <div
                ref={changedNotice}
                tabIndex={-1}
                role="group"
                aria-labelledby="review-changed"
              >
                <Notice tone="warning">
                  <span id="review-changed">
                    {t(
                      "Something changed since your review, so Mailroom did nothing yet. Check the list again.",
                      "Seit deiner Prüfung hat sich etwas geändert, deshalb hat Mailroom noch nichts getan. Prüfe die Liste noch einmal.",
                    )}
                  </span>
                </Notice>
              </div>
            )}
            {setAside.length > 0 && (
              <Notice tone="info">
                <div>
                  <strong>
                    {t("Not in this review", "Nicht in dieser Prüfung")}
                  </strong>
                  {setAside.map((action) => (
                    <p key={`${action.account}:${action.subscription}`}>
                      {whySetAside(action)}
                    </p>
                  ))}
                </div>
              </Notice>
            )}
            {preview.previews
              .flatMap((p) => p.actions)
              .map((act, i) => (
                <div className="proposal-card" key={`${act.subscription}-${i}`}>
                  <div>
                    <strong>
                      {act.sender} · {methodLabel(act.method)}
                    </strong>
                    <p className="help">{listName(act)}</p>
                    <p className="muted">{act.effect}</p>
                    {act.destination && (
                      <p className="help">
                        <BellOff size={13} /> {act.destination}
                      </p>
                    )}
                    {act.copy_card?.uri && (
                      <p className="help">
                        <code>{act.copy_card.uri}</code>
                      </p>
                    )}
                    {act.copy_card?.to && (
                      <p className="help">
                        {t("To", "An")}: <code>{act.copy_card.to}</code> ·{" "}
                        {t("From", "Von")}: <code>{act.copy_card.from}</code> ·{" "}
                        {t("Subject", "Betreff")}:{" "}
                        <code>{act.copy_card.subject || t("none", "keiner")}</code>
                      </p>
                    )}
                  </div>
                </div>
              ))}
            <Details
              title={t("Exact confirmation summary", "Bestätigungsdetails")}
            >
              <p>{preview.confirmation.display}</p>
            </Details>
            <CheckField checked={confirmed} onChange={setConfirmed}>
              {t(
                "I reviewed this exact list of separate subscription actions and confirm applying them.",
                "Ich habe diese genaue Liste einzelner Abo-Aktionen geprüft und bestätige deren Ausführung.",
              )}
            </CheckField>
            {preview.local_mail_confirmation && (
              <CheckField checked={mailConfirmed} onChange={setMailConfirmed}>
                {t(
                  "I confirm sending the listed unsubscribe emails from the displayed receiving addresses. Sent mail cannot be undone.",
                  "Ich bestätige den Versand der aufgeführten Abmelde-E-Mails von den angezeigten Empfängeradressen. Gesendete E-Mails lassen sich nicht zurücknehmen.",
                )}
              </CheckField>
            )}
            <div className="dialog-actions">
              <Action onClick={() => setPreview(null)} disabled={busy}>
                {t("Cancel", "Abbrechen")}
              </Action>
              {previewHasExternal && !liveWrites && !view?.synthetic ? (
                <Action tone="warning" onClick={onOpenWriteMode}>
                  <ShieldAlert size={15} />
                  {t(
                    "Enable live writes to execute",
                    "Live-Schreibzugriff aktivieren",
                  )}
                </Action>
              ) : (
                <Action
                  tone={previewHasExternal ? "warning" : "primary"}
                  disabled={
                    busy ||
                    !confirmed ||
                    (Boolean(preview.local_mail_confirmation) && !mailConfirmed)
                  }
                  onClick={() => void confirmActions()}
                >
                  {busy ? (
                    <Busy>{t("Applying…", "Wird ausgeführt…")}</Busy>
                  ) : (
                    t("Confirm actions", "Aktionen ausführen")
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
