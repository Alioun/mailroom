import {
  Fragment,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { ReactNode } from "react";
import {
  CheckCircle2,
  RefreshCw,
  Search,
  ShieldAlert,
} from "lucide-react";
import { ApiError } from "../../api";
import type { Account } from "../../api";
import type { ListScope } from "../../backlog-api";
import {
  cancelBatch,
  checkFiling,
  clearKeep,
  confirmSubscriptionReview,
  dismissAction,
  forgetFiling,
  openSubscriptionReview,
  previewSubscriptionReview,
  readSubscriptionProgress,
  recordFiling,
  refusedActions,
  removeLeftovers,
  resolveUnsubscribe,
  resumeBatch,
} from "../../subscriptions-api";
import type {
  FilingRule,
  SubscriptionBatch,
  SubscriptionReviewPreview,
  SubscriptionReviewView,
  SharedWithheld,
  SubscriptionSetAside,
} from "../../subscriptions-api";
import {
  Action,
  Busy,
  CheckField,
  Empty,
  LanguageContext,
  Notice,
  useCopy,
} from "../components";
import { obstacleSentence } from "../filing-wording";
import type { SenderFocusScope } from "../Findings";
import { formatNumber, pluralCount } from "../format";
import { localizedError } from "../status-labels";
import { ExpiredAccounts, useSubscriptionSetups } from "../SubscriptionSetup";
import type { ListAccount, SetupVisit } from "../SubscriptionSetup";
import {
  listed,
  reasonSentence,
  refusedSentence,
  suggestionSentence,
  withheldSentence,
} from "../subscription-wording";
import { ChoicesBar, outdatedCount, readyCount } from "./ChoicesBar";
import type { BulkGoal } from "./ChoicesBar";
import { accountNames, groupName, methodName } from "./labels";
import { ListCard } from "./ListCard";
import { ruleElement } from "./FilingRuleStatus";
import { ListRow } from "./ListRow";
import type { RowActions } from "./ListRow";
import {
  changesRule,
  filed,
  findList,
  goalActions,
  goalOffered,
  groupOf,
  groups,
  hasChoice,
  holds,
  kept,
  lacksFolder,
  madeWith,
  mailingLists,
  mailIn,
  oncePerRequest,
  outdated,
  requestBlocked,
  requestBy,
  ruleIn,
  selectAgain,
  selectionsFor,
  touched,
} from "./model";
import type { BatchItem, Choice, Choices, Group, MailingList, Selection } from "./model";
import { Named } from "./Named";
import { PreparedCards } from "./PreparedCards";
import type { PreparedCard } from "./PreparedCards";
import { Review } from "./Review";
import { titleOf, UnfinishedWork } from "./UnfinishedWork";

/** The server takes at most this many actions in one review. */
const MOST_ACTIONS = 64;
const PAGE = 25;
/** How long to wait before asking again for lists that a scan holds back. */
const ASK_AGAIN_MS = 1000;

interface OpenReview {
  plan: SubscriptionReviewPreview;
  setAside: SubscriptionSetAside[];
  changed: boolean;
  /** Whether it holds the choices of the page, not one request from a problem. */
  ofChoices: boolean;
}

export function Subscriptions({
  account,
  accounts,
  active,
  liveWrites,
  refresh,
  running: scanning,
  focusedSenders,
  onClearFocusedSenders,
  onOpenWriteMode,
  onCleanUp,
  onScan,
  onVisit,
}: {
  account: Account;
  accounts: Account[];
  active: boolean;
  liveWrites: boolean;
  refresh: number;
  running: boolean;
  focusedSenders: SenderFocusScope | null;
  onClearFocusedSenders: () => void;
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
  const [asOf, setAsOf] = useState(0);
  const [allAccounts, setAllAccounts] = useState(true);
  const [query, setQuery] = useState("");
  const [more, setMore] = useState<Partial<Record<Group, number>>>({});
  const [choices, setChoices] = useState<Choices>({});
  const [held, setHeld] = useState<Set<string>>(new Set());
  const [ticks, setTicks] = useState<Set<string>>(new Set());
  // An open card stays in its group while the user changes it.
  const [open, setOpen] = useState<{ key: string; group: Group } | null>(null);
  const [review, setReview] = useState<OpenReview | null>(null);
  const [runningBatch, setRunningBatch] = useState<SubscriptionBatch | null>(null);
  // The batch that ended while the page was open. It stays until the user closes it.
  const [finished, setFinished] = useState<string | null>(null);
  const [started, setStarted] = useState(false);
  const [cards, setCards] = useState<PreparedCard[]>([]);
  const [busy, setBusy] = useState(false);
  // When the server last held the lists back for a scan. The page learns of a scan
  // a moment after it starts, so `scanning` can still be false then.
  const [heldBackAt, setHeldBackAt] = useState<number | null>(null);
  const [error, showError] = useState<ReactNode>("");
  /** What the server refused last. An entry goes once the choice it is about changes. */
  const [refusals, setRefusals] = useState<SubscriptionSetAside[]>([]);
  const setError = useCallback(
    (text: ReactNode, out: SubscriptionSetAside[] = []) => {
      showError(text);
      setRefusals(out);
    },
    [],
  );
  /** Elements that get the focus after a change, the first one the page has. */
  const [focusOn, setFocusOn] = useState<string[]>([]);
  const [message, setMessage] = useState("");
  const [announcement, setAnnouncement] = useState("");
  /** The element that gets the focus back when the review closes. */
  const returnTo = useRef<string | null>(null);
  /** What the last review asked for, so an exception can repeat it. */
  const asked = useRef<[Selection[], string, boolean]>([[], "", false]);

  // One login may exist at two providers, so the name says which one is meant.
  const logins = useMemo(
    () =>
      new Map(
        accounts.map((a) => {
          const provider = a.provider === "gmail" ? "Gmail" : "mailbox.org";
          return [
            a.id,
            accounts.some((b) => b.id !== a.id && b.login === a.login)
              ? t(`${a.login} at ${provider}`, `${a.login} bei ${provider}`)
              : a.login,
          ];
        }),
      ),
    [accounts, t],
  );
  const login = (id: string) => logins.get(id) ?? id;
  const accountOf = (id: string) => accounts.find((a) => a.id === id) ?? account;
  const lists = useMemo(() => (view ? mailingLists(view, accounts) : []), [view, accounts]);
  const setups = useSubscriptionSetups(
    (view?.accounts ?? []).map((a) => a.account),
    view,
  );
  /** Where the user can change that Mailroom does not know a forwarding. */
  function aliasSetting(code: SharedWithheld): string | undefined {
    const known = accounts.flatMap(({ id }) => {
      const state = setups[id]?.needs.alias_provider.state;
      return state ? [{ id, state }] : [];
    });
    const missing = known.find((a) => a.state === "not_set_up")?.id;
    const connected = known.find(
      (a) => a.state !== "not_set_up" && a.state !== "no_vault" && a.state !== "unavailable",
    )?.id;
    if (code === "not_connected") return missing;
    if (code === "not_listed") return missing ?? connected;
    return code === "check_failed" ||
      code === "check_too_old" ||
      code === "records_disagree"
      ? connected
      : undefined;
  }
  /** The rows of a list, with those of the open account first. */
  const placesOf = (list: MailingList): ListAccount[] =>
    list.rows
      .flatMap(({ account: id, row }) => {
        const found = accounts.find((a) => a.id === id);
        return found ? [{ account: found, row, setup: setups[id] }] : [];
      })
      .sort(
        (a, b) =>
          Number(b.account.id === account.id) -
          Number(a.account.id === account.id),
      );
  const scope = useMemo(
    () => new Set(allAccounts ? accounts.map((a) => a.id) : [account.id]),
    [accounts, allAccounts, account.id],
  );
  const listOf = (key: string) => lists.find((l) => l.key === key);

  /** Shows the progress of a batch for as long as the server works on `request`. */
  const follow = useCallback(async <T,>(request: Promise<T>): Promise<T> => {
    let over = false;
    let running: boolean = false;
    void (async () => {
      for (;;) {
        await new Promise((resolve) => window.setTimeout(resolve, 500));
        if (over) return;
        // While the macOS dialog waits, nothing runs and the user may be away.
        const batch: SubscriptionBatch | null = await readSubscriptionProgress(!running).catch(() => null);
        if (over) return;
        running = batch !== null;
        if (batch) setRunningBatch(batch);
      }
    })();
    try {
      return await request;
    } finally {
      over = true;
      setRunningBatch(null);
    }
  }, []);

  const load = useCallback(async () => {
    setError("");
    const now = Math.floor(Date.now() / 1000);
    try {
      setView(await follow(openSubscriptionReview(now)));
      setAsOf(now);
      setHeldBackAt(null);
    } catch (err) {
      const wait = err instanceof ApiError && err.code === "job_running";
      setHeldBackAt(wait ? Date.now() : null);
      if (wait) return;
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
  }, [follow, setError, t]);
  useEffect(() => {
    if (scanning || !active) return;
    void load();
  }, [active, load, refresh, scanning, liveWrites]);
  useEffect(() => {
    if (heldBackAt === null || scanning || !active) return;
    const timer = window.setTimeout(() => void load(), ASK_AGAIN_MS);
    return () => window.clearTimeout(timer);
  }, [active, heldBackAt, load, scanning]);

  // A choice that changes a hidden account goes on hold until the user releases it.
  useEffect(() => {
    const hidden = Object.entries(choices).flatMap(([key, choice]) => {
      const list = lists.find((l) => l.key === key);
      return list && touched(list, choice).some((a) => !scope.has(a))
        ? [key]
        : [];
    });
    setHeld((prev) =>
      hidden.every((key) => prev.has(key)) ? prev : new Set([...prev, ...hidden]),
    );
  }, [choices, lists, scope]);

  // A choice cannot outlast its list, so the page says that it is gone.
  const before = useRef(lists);
  useEffect(() => {
    const gone = before.current.filter(({ key }) => {
      const now = lists.find((l) => l.key === key);
      return choices[key] && !(now && hasChoice(now));
    });
    before.current = lists;
    if (gone.length === 0) return;
    choose(Object.fromEntries(gone.map((l) => [l.key, null])));
    const names = gone.map((l) => l.name);
    setError(
      <Named names={names}>
        {t(
          `Your choice for ${names.join(", ")} is gone, because the last scan found no mail of it.`,
          `Deine Auswahl für ${names.join(", ")} ist weg, weil die letzte Erfassung keine Mails davon gefunden hat.`,
        )}
      </Named>,
    );
  }, [choices, lists, t]);

  useEffect(() => {
    if (review || !returnTo.current) return;
    document.getElementById(returnTo.current)?.focus();
    returnTo.current = null;
  }, [review]);
  useEffect(() => {
    if (focusOn.length === 0) return;
    const found = focusOn.map((id) => document.getElementById(id));
    found.find((element) => element !== null)?.focus();
    setFocusOn([]);
  }, [focusOn]);

  const batches = useMemo(() => {
    // Older batches wait until the running one shows what it changed.
    if (runningBatch) return [runningBatch];
    return (view?.batches ?? [])
      .filter(
        (b) =>
          b.id === finished || b.leftovers || b.actions.some((a) => a.open),
      )
      .reverse();
  }, [view, finished, runningBatch]);
  const inBatch = useMemo(
    () =>
      new Set(
        batches.flatMap((b) =>
          b.actions.filter((a) => a.open).map((a) => a.entry),
        ),
      ),
    [batches],
  );

  const ready = (list: MailingList) =>
    choices[list.key] ? selectionsFor(list, choices[list.key]).length > 0 : false;
  const senderNames = new Set(
    (focusedSenders?.senders ?? []).map((s) => s.toLowerCase()),
  );
  const domainNames = new Set(
    (focusedSenders?.domains ?? []).map((d) => d.toLowerCase()),
  );
  const focused = senderNames.size + domainNames.size > 0;
  const ofFocused = (list: MailingList) =>
    !focused ||
    list.rows.some(
      ({ row }) =>
        senderNames.has(row.sender.toLowerCase()) ||
        (row.domain && domainNames.has(row.domain.toLowerCase())),
    );
  const inScope = lists.filter((l) => l.accounts.some((a) => scope.has(a)));
  const words = query.trim().toLowerCase();
  const visible = inScope.filter((list) => {
    if (!ofFocused(list)) return false;
    const text = [
      list.name,
      list.detail,
      list.recipient,
      ...list.rows.map(({ row }) => `${row.sender} ${row.domain ?? ""}`),
      ...list.accounts.filter((a) => scope.has(a)).map(login),
    ];
    return text.join(" ").toLowerCase().includes(words);
  });
  const unread = (list: MailingList) =>
    list.accounts
      .filter((a) => scope.has(a))
      .reduce((sum, a) => sum + (mailIn(list, a).unread ?? 0), 0);
  const groupNow = (list: MailingList): Group => {
    const real = groupOf(list, Boolean(choices[list.key]), inBatch);
    return open?.key === list.key && real !== "attention" ? open.group : real;
  };
  const inGroup = (some: MailingList[], group: Group) =>
    some
      .filter((l) => groupNow(l) === group)
      .sort((a, b) => unread(b) - unread(a));
  const grouped = groups.map((group) => ({
    group,
    lists: inGroup(visible, group),
  }));
  const shownIn = (group: Group) => more[group] ?? PAGE;
  const shown = grouped.flatMap((g) => g.lists.slice(0, shownIn(g.group)));
  const queue = shown.filter(hasChoice);

  const chosen = Object.keys(choices).flatMap((key) => listOf(key) ?? []);
  const isOutdated = (list: MailingList) =>
    choices[list.key] ? outdated(list, choices[list.key]).length > 0 : false;
  const included = chosen.filter((l) => ready(l) && !held.has(l.key));
  const lost = chosen.filter(isOutdated);
  const onHold = chosen.filter((l) => held.has(l.key) && !isOutdated(l));
  const hidesAccounts = (some: MailingList[]) =>
    some.some((l) => touched(l, choices[l.key]).some((a) => !scope.has(a)));
  const refused = view?.requests_refused ?? null;

  // A bulk edit changes only what the user sees. Other ticks wait.
  const ticked = shown.filter((l) => ticks.has(l.key));
  const bulkChoice = (list: MailingList, goal: BulkGoal): Choice | null => {
    if (goal === "one_click") {
      const blocked = refused !== null || requestBlocked(list);
      const request = requestBy(list, "one_click");
      return request && !blocked ? { kind: "stop", request } : null;
    }
    const able = list.accounts.filter(
      (a) =>
        scope.has(a) &&
        goalOffered(list, a, goal) &&
        !(goal === "keep"
          ? kept(list).has(a)
          : filed(list, a) || ruleIn(list, a)),
    );
    return able.length > 0
      ? {
          kind: "each",
          selections: able.flatMap((a) => goalActions(list, a, goal)),
        }
      : null;
  };
  const allowing = (goal: BulkGoal) =>
    ticked.filter((l) => bulkChoice(l, goal) !== null);

  function choose(changes: Record<string, Choice | null>) {
    setRefusals((prev) =>
      prev.filter(({ account, subscription }) => {
        const list = findList(lists, account, subscription);
        return !(list && list.key in changes);
      }),
    );
    setChoices((prev) => {
      const next = { ...prev };
      for (const [key, choice] of Object.entries(changes)) {
        if (choice) next[key] = choice;
        else delete next[key];
      }
      return next;
    });
    setHeld((prev) => {
      const next = new Set(prev);
      for (const key of Object.keys(changes)) next.delete(key);
      return next;
    });
  }
  function untick(some: MailingList[]) {
    setTicks((prev) => {
      const next = new Set(prev);
      for (const { key } of some) next.delete(key);
      return next;
    });
  }
  function release(some: MailingList[]) {
    if (hidesAccounts(some)) setAllAccounts(true);
    setHeld((prev) => {
      const next = new Set(prev);
      for (const { key } of some) next.delete(key);
      return next;
    });
  }
  /** Moves from one card to another. A choice that names no action yet is dropped. */
  function openCard(list: MailingList | null) {
    const last = open && listOf(open.key);
    if (last && choices[last.key] && madeWith(choices[last.key]).length === 0)
      choose({ [last.key]: null });
    setOpen(list && { key: list.key, group: groupNow(list) });
  }

  function why(action: SubscriptionSetAside): ReactNode {
    const list = findList(lists, action.account, action.subscription);
    const sender = list?.name ?? t("this sender", "diesem Absender");
    const reason =
      action.withheld && list
        ? withheldSentence(action.withheld, list.recipient, language)
        : action.obstacle
          ? obstacleSentence(
              action.obstacle,
              {
                name: sender,
                folder: action.filing?.destination ?? "",
                guided: list?.filingIn[action.account]?.access.mode === "user",
              },
              language,
            )
          : reasonSentence(
              action.reason,
              {
                sender,
                recipient: list?.recipient,
                rule: changesRule(action.method),
              },
              t,
            );
    const text = [
      list?.name,
      action.shared && list?.shared
        ? listed(accountNames(list.shared.accounts, login), language)
        : login(action.account),
      methodName(action.method, t),
    ]
      .filter(Boolean)
      .join(", ");
    return (
      <>
        <Named names={[list?.name]}>{`${text}: ${reason}`}</Named>{" "}
        {action.obstacle?.code === "rule_elsewhere" && (
          <Action
            size="compact"
            className="filing-exception"
            aria-label={t(
              `Make an exception for ${text}`,
              `Ausnahme machen für ${text}`,
            )}
            onClick={() => makeException(action)}
          >
            {t("Make an exception", "Ausnahme machen")}
          </Action>
        )}
      </>
    );
  }
  /** Checks the same actions again, with one rule before the user's own. */
  function makeException({ account, subscription }: SubscriptionSetAside) {
    const [selections, from, ofChoices] = asked.current;
    const allow = (some: Selection[]) =>
      some.map((s) =>
        s.account === account && s.subscription === subscription && s.filing
          ? { ...s, filing: { ...s.filing, exception: true } }
          : s,
      );
    if (!ofChoices) {
      void check(allow(selections), from);
      return;
    }
    // The choices may have changed since the last review.
    const now = Object.fromEntries(
      included.map(({ key }) => {
        const choice = choices[key];
        return [
          key,
          choice.kind === "each"
            ? { ...choice, selections: allow(choice.selections) }
            : choice,
        ];
      }),
    );
    choose(now);
    void check(
      included.flatMap((l) => selectionsFor(l, now[l.key])),
      from,
      true,
    );
  }
  const whyEach = (some: SubscriptionSetAside[]): ReactNode =>
    some.map((action, i) => <Fragment key={i}>{why(action)} </Fragment>);

  async function check(
    selections: Selection[],
    from: string,
    ofChoices = false,
  ) {
    if (selections.length > MOST_ACTIONS) {
      setError(
        t(
          `One review holds at most ${MOST_ACTIONS} actions. Undo some choices and check the rest afterwards.`,
          `Eine Prüfung fasst höchstens ${MOST_ACTIONS} Aktionen. Nimm einige zurück und prüfe sie danach.`,
        ),
      );
      return;
    }
    asked.current = [selections, from, ofChoices];
    setBusy(true);
    setError("");
    setMessage("");
    try {
      const plan = await previewSubscriptionReview({
        as_of: asOf,
        selections,
        folders: { personal: defaultFolder, business: defaultFolder },
      });
      returnTo.current = from;
      setReview({ plan, setAside: plan.set_aside, changed: false, ofChoices });
    } catch (err) {
      const out = refusedActions(err);
      // A refusal goes with the choice it is about, and leaves no other text behind.
      setError(
        out.length > 0
          ? ""
          : localizedError(
              err,
              t,
              t(
                "Could not check these actions. Refresh and try again.",
                "Die Aktionen konnten nicht geprüft werden. Aktualisiere und versuche es noch einmal.",
              ),
            ),
        out,
      );
    } finally {
      setBusy(false);
    }
  }

  /** Shows what a batch did once it ended. */
  function showResult(next: SubscriptionReviewView, before: SubscriptionReviewView | null, id?: string) {
    const known = new Set(before?.batches.map((b) => b.id));
    const batch = [...next.batches]
      .reverse()
      .find((b) => (id ? b.id === id : !known.has(b.id)));
    setView(next);
    setFinished(batch?.id ?? null);
    setStarted(true);
    if (batch) setAnnouncement(titleOf(batch, mailingLists(next, accounts), language));
    else setMessage(t("Your choices are saved.", "Deine Auswahl ist gespeichert."));
  }

  async function run(request: () => Promise<void>, failed: string) {
    setBusy(true);
    setError("");
    setMessage("");
    try {
      await request();
    } catch (err) {
      setReview(null);
      await load();
      setError(localizedError(err, t, failed));
    } finally {
      setBusy(false);
    }
  }
  const approve = ({ plan, ofChoices }: OpenReview) =>
    run(
      async () => {
        setStarted(true);
        setFinished(null);
        const next = await follow(confirmSubscriptionReview(plan));
        if ("review" in next) {
          if (next.review)
            setReview({
              plan: next.review,
              setAside: [...next.set_aside, ...next.review.set_aside],
              changed: true,
              ofChoices,
            });
          else {
            setReview(null);
            setError("", next.set_aside);
          }
          return;
        }
        const approved = plan.previews.flatMap((p) => p.actions);
        setCards(
          oncePerRequest(approved)
            .filter((a) => a.copy_card && a.method !== "local_mail")
            .map((a) => ({
              account: a.account,
              subscription: a.subscription,
              sender: a.sender,
              uri: a.copy_card?.uri ?? null,
              to: a.copy_card?.to ?? null,
              subject: a.copy_card?.subject ?? null,
            })),
        );
        const wasApproved = (s: Selection) =>
          approved.some(
            (a) => a.account === s.account && a.subscription === s.subscription,
          );
        // What the review left out stays chosen, with its folder.
        if (ofChoices)
          choose(
            Object.fromEntries(
              included.flatMap((l) => {
                const choice = choices[l.key];
                const selected = selectionsFor(l, choice);
                if (!selected.some(wasApproved)) return [];
                const left = selected.filter((s) => !wasApproved(s));
                const rest =
                  choice.kind === "each" && left.length > 0
                    ? { ...choice, selections: left }
                    : null;
                return [[l.key, rest]];
              }),
            ),
          );
        returnTo.current = null;
        setReview(null);
        setOpen(null);
        showResult(next, view);
      },
      t(
        "Mailroom could not carry out these actions. Check the lists below before you try again.",
        "Mailroom konnte die Aktionen nicht ausführen. Sieh dir die Listen unten an, bevor du es noch einmal versuchst.",
      ),
    );
  const carryOn = (batch: SubscriptionBatch) =>
    run(
      async () => {
        setStarted(true);
        showResult(await follow(resumeBatch(batch.id, asOf)), view, batch.id);
      },
      t(
        "Mailroom could not continue. Check the rest again.",
        "Mailroom konnte nicht weitermachen. Prüfe den Rest noch einmal.",
      ),
    );
  /** Saves what the user decided about something that already happened. */
  const note = (
    changes: (() => Promise<SubscriptionReviewView>)[],
    done: string,
  ): Promise<void> =>
    run(
      async () => {
        for (const change of changes) setView(await change());
        setMessage(done);
      },
      t("Could not save this.", "Das konnte nicht gespeichert werden."),
    );
  /** Saves a change to a rule. Its button can go with that, so the focus moves on. */
  async function noteRule(
    list: MailingList,
    account: string,
    rule: FilingRule,
    changes: (() => Promise<SubscriptionReviewView>)[],
    done: string,
  ) {
    await note(changes, done);
    focusRule(list, account, rule);
  }
  function focusRule(list: MailingList, account: string, rule?: FilingRule) {
    setFocusOn([
      ...(rule ? [ruleElement(account, rule)] : []),
      `choose-${list.key}`,
      "sub-lists",
    ]);
  }
  async function stop(batch: SubscriptionBatch) {
    try {
      const next = await cancelBatch(batch.id);
      // The batch may have ended while this answer was on its way.
      setRunningBatch((shown) => shown && (next ?? shown));
    } catch (err) {
      setError(
        localizedError(
          err,
          t,
          t("Could not stop the batch.", "Das Anhalten hat nicht geklappt."),
        ),
      );
    }
  }
  const leave = (items: BatchItem[]) =>
    note(
      items.map(
        ({ action }) =>
          () =>
            dismissAction(action.account, action.entry, asOf),
      ),
      t(
        "The rest is left out. You can choose these lists again.",
        "Der Rest ist weggelassen. Du kannst diese Listen wieder auswählen.",
      ),
    );

  async function copy(link: string) {
    setMessage("");
    setError("");
    try {
      await navigator.clipboard.writeText(link);
      setMessage(t("Link copied.", "Link kopiert."));
    } catch {
      setError(
        t(
          "The link could not be copied. Select it and copy it yourself.",
          "Der Link konnte nicht kopiert werden. Markiere ihn und kopiere ihn selbst.",
        ),
      );
    }
  }

  const rulesUnread = t(
    "Mailroom could not read your rules. Try again later.",
    "Mailroom konnte deine Regeln nicht lesen. Versuche es später noch einmal.",
  );
  const actions: RowActions = {
    resolve: ({ account, record }, outcome) =>
      void note(
        [() => resolveUnsubscribe(account, record.id, outcome, asOf)],
        outcome === "sent"
          ? t("Marked as sent.", "Als gesendet vermerkt.")
          : t("Marked as not sent.", "Als nicht gesendet vermerkt."),
      ),
    dismiss: ({ account, record, replaced }) =>
      void note(
        [{ account, record }, ...replaced].map(
          ({ account, record }) =>
            () =>
              dismissAction(account, record.id, asOf),
        ),
        t("Dismissed.", "Als erledigt vermerkt."),
      ),
    clearKeep: (account, record) =>
      void note(
        [() => clearKeep(account, record, asOf)],
        t("Keep cleared.", "Behalten aufgehoben."),
      ),
    request: (list, method, earlier) => {
      const request = requestBy(list, method, earlier);
      if (request) void check([request], `choose-${list.key}`);
    },
    decide: (list) => {
      openCard(list);
      if (choices[list.key]?.kind !== "each")
        choose({ [list.key]: { kind: "each", selections: [] } });
    },
    visit: onVisit,
    rules: {
      check: (list, id) =>
        void run(
          async () => {
            const next = await checkFiling(id, asOf);
            setView(next);
            const seen = next.accounts.find((a) => a.account === id)?.filing;
            if (seen?.last_check_failed) setError(rulesUnread);
            else setMessage(t("Rules checked.", "Regeln geprüft."));
          },
          rulesUnread,
        ).then(() => focusRule(list, id, ruleIn(list, id))),
      record: (list, id, rule) =>
        void noteRule(
          list,
          id,
          rule,
          [() => recordFiling(id, rule.id, asOf)],
          t(
            "Noted. Mailroom cannot check it at your provider.",
            "Vermerkt. Mailroom kann das bei deinem Anbieter nicht prüfen.",
          ),
        ),
      forget: (list, id, rule) =>
        void noteRule(
          list,
          id,
          rule,
          [() => forgetFiling(id, rule.id, asOf)],
          t(
            "Mailroom forgot the rule. Nothing changed at your provider.",
            "Mailroom hat die Regel vergessen. Bei deinem Anbieter hat sich nichts geändert.",
          ),
        ),
      review: (list, selection) => void check([selection], `choose-${list.key}`),
      changeFolder: (list, id) => {
        openCard(list);
        const others =
          choices[list.key]?.kind === "each" ? madeWith(choices[list.key]) : [];
        choose({
          [list.key]: {
            kind: "each",
            selections: [
              ...others.filter((s) => s.account !== id),
              ...goalActions(list, id, "file"),
            ],
          },
        });
      },
    },
  };

  // A gap in the scan concerns the whole account, so the page names it once.
  const scanGaps = (view?.accounts ?? []).flatMap(({ account, report }) => {
    const gap = report.rows
      .map((row) => row.suggestion)
      .find(
        (s) =>
          s.state === "evidence_missing" &&
          (s.reason === "scan_incomplete" || s.reason === "scan_too_old"),
      );
    return gap && scope.has(account) ? [{ account, gap }] : [];
  });
  // A card counts from the moment its link or draft exists until the user is done with it.
  const prepared = cards.filter((card) =>
    lists.some((l) =>
      l.records.some(
        (saved) =>
          holds(saved, card.account, card.subscription) &&
          (saved.record.claim === "link_prepared" ||
            saved.record.claim === "draft_prepared" ||
            saved.record.claim === "draft_opened") &&
          saved.record.needs_attention,
      ),
    ),
  );
  const working = runningBatch !== null;
  const problem = refusals.length > 0 ? whyEach(refusals) : error;
  const waiting = scanning || heldBackAt !== null;
  const locked = busy || waiting || working;
  const barShown =
    active && !working && !review && (chosen.length > 0 || ticked.length > 0);

  return (
    <div className="page-stack subscriptions">
      <p className="sr-only" role="status">
        {working && started
          ? t("Mailroom started.", "Mailroom hat angefangen.")
          : announcement}
      </p>
      <p className="sr-only" role="status">
        {chosen.length > 0 &&
          [
            readyCount(included.length, language),
            lost.length > 0 && outdatedCount(lost.length, language),
          ]
            .filter(Boolean)
            .join(". ")}
      </p>
      {!(review && !working) && (
        <>
          <ExpiredAccounts
            accounts={accounts.filter((a) => scope.has(a.id))}
            setups={setups}
            login={login}
            onVisit={onVisit}
          />
          {view && refused && (
            <Notice tone="info">
              <ShieldAlert size={16} aria-hidden="true" />
              <span>{refusedSentence(refused, view.review_available, t)}</span>
              {refused === "live_writes_off" && (
                <Action size="compact" tone="warning" onClick={onOpenWriteMode}>
                  {t("Enable live writes", "Live-Schreibzugriff aktivieren")}
                </Action>
              )}
            </Notice>
          )}
          {view && view.recovering_accounts.length > 0 && (
            <Notice tone="warning">
              {t(
                `Not shown until you scan again after the recovery: ${view.recovering_accounts.map(login).join(", ")}`,
                `Erst nach einer neuen Erfassung wieder sichtbar: ${view.recovering_accounts.map(login).join(", ")}`,
              )}
            </Notice>
          )}
          {view?.journal_unreadable && (
            <Notice tone="warning">
              {t(
                "Mailroom could not read its notes about earlier approvals. Requests without a result show as unknown, and Mailroom continues none of them.",
                "Mailroom konnte seine Notizen zu früheren Freigaben nicht lesen. Anfragen ohne Ergebnis gelten als unbekannt, und Mailroom setzt keine davon fort.",
              )}
            </Notice>
          )}
          {problem && <Notice error>{problem}</Notice>}
          <div role="status" className="sub-message">
            {message && (
              <Notice live={false}>
                <CheckCircle2 size={16} aria-hidden="true" />
                <span>{message}</span>
              </Notice>
            )}
          </div>
          {batches.map((batch) => (
            <UnfinishedWork
              key={batch.id}
              batch={batch}
              lists={lists}
              login={login}
              busy={locked}
              focus={started && (batch.running || batch.id === finished)}
              onStop={() => void stop(batch)}
              onContinue={() => void carryOn(batch)}
              onCheck={(items) =>
                void check(selectAgain(items), `batch-${batch.id}`)
              }
              onLeave={(items) => void leave(items)}
              onRemoveLeftovers={() =>
                void note(
                  [() => removeLeftovers(batch.id, asOf)],
                  t("Leftovers removed.", "Reste entfernt."),
                )
              }
              onClose={() => setFinished(null)}
            />
          ))}
          {prepared.length > 0 && (
            <PreparedCards
              cards={prepared}
              synthetic={view?.synthetic ?? false}
              onCopy={(link) => void copy(link)}
              onClose={() => setCards([])}
            />
          )}
        </>
      )}

      {review && !working ? (
        <Review
          plan={review.plan}
          changed={review.changed}
          setAside={review.setAside.map(why)}
          held={review.ofChoices ? onHold.map((l) => l.name) : []}
          lists={lists}
          accountOf={accountOf}
          login={login}
          synthetic={view?.synthetic ?? false}
          busy={busy}
          error={problem}
          onBack={() => {
            setError("");
            setReview(null);
          }}
          onApprove={() => void approve(review)}
        />
      ) : (
        !working && (
          <section
            id="sub-lists"
            tabIndex={-1}
            className="panel"
            aria-label={t("Mailing lists", "Mailinglisten")}
          >
            <div className="toolbar">
              <label className="search">
                <Search size={16} aria-hidden="true" />
                <input
                  type="search"
                  aria-label={t("Search subscriptions", "Abonnements suchen")}
                  placeholder={t(
                    "Search by name, sender or address",
                    "Nach Name, Absender oder Adresse suchen",
                  )}
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                />
              </label>
              {accounts.length > 1 && (
                <CheckField checked={allAccounts} onChange={setAllAccounts}>
                  {t("All connected accounts", "Alle verbundenen Konten")}
                </CheckField>
              )}
              <Action onClick={() => void load()} disabled={locked}>
                <RefreshCw size={15} aria-hidden="true" />
                {t("Refresh", "Aktualisieren")}
              </Action>
            </div>
            {focused && (
              <Notice tone="info">
                <span>
                  {pluralCount(
                    senderNames.size || domainNames.size,
                    language,
                    "sender",
                    "senders",
                    "Absender",
                    "Absender",
                  )}{" "}
                  {t("focused from Senders", "aus Absender übernommen")}
                </span>
                <Action size="compact" onClick={onClearFocusedSenders}>
                  {t("Show all subscriptions", "Alle Abos anzeigen")}
                </Action>
              </Notice>
            )}
            {scanGaps.map(({ account, gap }) => (
              <Notice tone="info" key={account}>
                <span>
                  {accounts.length > 1 && <strong>{login(account)}: </strong>}
                  {suggestionSentence(gap, language)}
                </span>
                <Action
                  tone="primary"
                  size="compact"
                  disabled={locked}
                  aria-label={
                    accounts.length > 1
                      ? t(
                          `Scan now: ${login(account)}`,
                          `Jetzt erfassen: ${login(account)}`,
                        )
                      : undefined
                  }
                  onClick={() => onScan(account)}
                >
                  {t("Scan now", "Jetzt erfassen")}
                </Action>
              </Notice>
            ))}
            {!view && !problem && (
              <p>
                <Busy>
                  {waiting
                    ? t(
                        "Mailroom is still scanning. Your lists load afterwards.",
                        "Mailroom erfasst noch. Danach laden deine Listen.",
                      )
                    : t("Loading lists…", "Listen werden geladen…")}
                </Busy>
              </p>
            )}
            {view && visible.length === 0 && (
              <Empty
                title={
                  inScope.length === 0
                    ? t("No lists found", "Keine Listen gefunden")
                    : t("No matching lists", "Keine passenden Listen")
                }
              >
                {inScope.length === 0
                  ? t(
                      "Scan your mailbox to find newsletters and other lists.",
                      "Erfasse dein Postfach, um Newsletter und andere Listen zu finden.",
                    )
                  : t(
                      "Change the search or show all accounts.",
                      "Ändere die Suche oder zeige alle Konten an.",
                    )}
              </Empty>
            )}
            {grouped
              .filter((g) => g.lists.length > 0)
              .map(({ group, lists: members }) => (
                <section
                  className="sub-group"
                  key={group}
                  aria-labelledby={`group-${group}`}
                >
                  <h2 id={`group-${group}`}>
                    {groupName(group, t)}{" "}
                    <span className="muted">
                      {formatNumber(members.length, language)}
                    </span>
                  </h2>
                  <ul>
                    {members.slice(0, shownIn(group)).map((list) => {
                      const next = queue[queue.indexOf(list) + 1];
                      const isOpen = open?.key === list.key;
                      return (
                        <ListRow
                          key={list.key}
                          list={list}
                          places={placesOf(list)}
                          scope={scope}
                          accountOf={accountOf}
                          login={login}
                          choice={choices[list.key]}
                          ready={ready(list)}
                          outdated={isOutdated(list)}
                          held={held.has(list.key)}
                          ticked={ticks.has(list.key)}
                          open={isOpen}
                          busy={locked}
                          refused={refused}
                          inBatch={inBatch}
                          actions={actions}
                          onTick={(on) =>
                            setTicks((prev) => {
                              const next = new Set(prev);
                              if (on) next.add(list.key);
                              else next.delete(list.key);
                              return next;
                            })
                          }
                          onToggle={() => openCard(isOpen ? null : list)}
                        >
                          {isOpen && (
                            <ListCard
                              list={list}
                              places={placesOf(list)}
                              scope={scope}
                              accountOf={accountOf}
                              login={login}
                              choice={choices[list.key]}
                              held={held.has(list.key)}
                              hidesAccounts={
                                held.has(list.key) && hidesAccounts([list])
                              }
                              busy={locked}
                              refused={refused}
                              next={next}
                              aliasSetting={aliasSetting}
                              onCheckRules={(account) =>
                                actions.rules.check(list, account)
                              }
                              onChoose={(choice) =>
                                choose({ [list.key]: choice })
                              }
                              onRelease={() => release([list])}
                              onClearKeep={actions.clearKeep}
                              onNext={() => openCard(next)}
                              onCleanUp={onCleanUp}
                              onVisit={onVisit}
                            />
                          )}
                        </ListRow>
                      );
                    })}
                  </ul>
                  {members.length > shownIn(group) && (
                    <Action
                      onClick={() =>
                        setMore((prev) => ({
                          ...prev,
                          [group]: shownIn(group) + PAGE,
                        }))
                      }
                    >
                      {t(
                        `Show more under ${groupName(group, t)}`,
                        `Mehr unter „${groupName(group, t)}“ anzeigen`,
                      )}
                    </Action>
                  )}
                </section>
              ))}
          </section>
        )
      )}

      {barShown && (
        <ChoicesBar
          ready={included.length}
          outdated={lost.map((l) => l.name)}
          hidden={included.filter((l) => !shown.includes(l)).map((l) => l.name)}
          noMethod={chosen
            .filter((l) => {
              const choice = choices[l.key];
              return choice.kind === "stop" && !choice.request && !held.has(l.key);
            })
            .map((l) => l.name)}
          noFolder={chosen
            .filter((l) => lacksFolder(choices[l.key]) && !held.has(l.key))
            .map((l) => l.name)}
          held={onHold.map((l) => l.name)}
          hidesAccounts={hidesAccounts(onHold)}
          ticked={ticked.length}
          bulk={{
            one_click: allowing("one_click").length,
            file: allowing("file").length,
            keep: allowing("keep").length,
          }}
          busy={locked}
          onShowHidden={() => {
            setQuery("");
            if (!included.every(ofFocused)) onClearFocusedSenders();
            setMore((prev) => {
              const next = { ...prev };
              for (const group of groups) {
                const members = inGroup(inScope, group);
                next[group] = Math.max(
                  shownIn(group),
                  ...included.map((l) => members.indexOf(l) + 1),
                );
              }
              return next;
            });
          }}
          onRelease={() => release(onHold)}
          onBulk={(goal) => {
            const some = allowing(goal);
            choose(
              Object.fromEntries(some.map((l) => [l.key, bulkChoice(l, goal)])),
            );
            untick(some);
          }}
          onClearTicks={() => untick(ticked)}
          onCheck={() =>
            void check(
              included.flatMap((l) => selectionsFor(l, choices[l.key])),
              "check-choices",
              true,
            )
          }
        />
      )}
    </div>
  );
}
