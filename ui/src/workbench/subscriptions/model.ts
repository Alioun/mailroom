import type {
  BatchAction,
  SubscriptionBatch,
  SubscriptionRecord,
  SubscriptionReviewInput,
  SubscriptionReviewView,
  SubscriptionRow,
  UnsubscribeMethod,
} from "../../subscriptions-api";
import type { SubscriptionClaim } from "../../api";
import type { Topic } from "../subscription-wording";
import { identifier } from "../backlog/ListCleanupLink";

export type Selection = SubscriptionReviewInput["selections"][number];

/** One list at one receiving address, with its mail and records in every account. */
export interface MailingList {
  key: string;
  name: string;
  /** What tells two lists of one name apart. */
  detail: string;
  recipient: string;
  /** The row whose last message arrived last comes first. */
  rows: { account: string; row: SubscriptionRow }[];
  /** The filing rules Mailroom saved. A rule outlives the mail of its list. */
  rules: { account: string; subscription: string }[];
  /** Newest first. */
  records: { account: string; record: SubscriptionRecord }[];
  accounts: string[];
}

export type StopMethod = Extract<
  UnsubscribeMethod,
  "one_click" | "local_mail" | "browser_preparation" | "mail_app_preparation"
>;
export type Goal =
  | "leave"
  | Extract<
      UnsubscribeMethod,
      "mute" | "remove_mute" | "keep" | "retirement_preparation"
    >;
/** What the user wants for a list. A stop covers every account. A choice keeps the
 * exact mail it was made with, so new mail never moves it to another sender. */
export type Choice =
  | { kind: "stop"; request: Selection | null }
  | { kind: "each"; selections: Selection[] };
export type Choices = Record<string, Choice>;

export const stopMethods: StopMethod[] = [
  "one_click",
  "local_mail",
  "browser_preparation",
  "mail_app_preparation",
];
/** Whether a method aims to end the mail, through Mailroom or by the user's hand. */
export const isStop = (method: UnsubscribeMethod) =>
  (stopMethods as UnsubscribeMethod[]).includes(method);
/** Methods that ask a sender to stop. A prepared link asks nobody. */
export const asksSender = (method: UnsubscribeMethod) =>
  method === "one_click" ||
  method === "local_mail" ||
  method === "mail_app_preparation";

/** Joins the rows, records and filing rules that the server gives the same key. */
export function mailingLists(view: SubscriptionReviewView): MailingList[] {
  const lists = new Map<string, Omit<MailingList, "name" | "detail">>();
  const at = (key: string, recipient: string) => {
    const list = lists.get(key) ?? {
      key,
      recipient,
      rows: [],
      rules: [],
      records: [],
      accounts: [],
    };
    lists.set(key, list);
    return list;
  };
  for (const { account, report, history, mutes } of view.accounts) {
    for (const row of report.rows)
      at(row.list_key, row.recipient).rows.push({ account, row });
    for (const record of history)
      at(record.list_key, record.list?.recipient ?? "").records.push({
        account,
        record,
      });
    for (const subscription of Object.keys(mutes)) {
      const key =
        report.rows.find((row) => row.id === subscription)?.list_key ??
        history.find((record) => record.subscription === subscription)?.list_key;
      if (key) lists.get(key)?.rules.push({ account, subscription });
    }
  }
  return [...lists.values()].map((list) => {
    const rows = list.rows.sort(
      (a, b) =>
        (b.row.last_arrival ?? 0) - (a.row.last_arrival ?? 0) ||
        a.account.localeCompare(b.account) ||
        a.row.id.localeCompare(b.row.id),
    );
    // The server lists the oldest first, which decides within one second.
    const records = list.records
      .reverse()
      .sort((a, b) => b.record.time - a.record.time);
    const header =
      rows.map(({ row }) => row.list_id).find(Boolean) ??
      records.map(({ record }) => record.list?.list_id).find(Boolean) ??
      null;
    const senders = [
      ...new Set(
        rows.length > 0
          ? rows.map(({ row }) => row.sender)
          : records.map(({ record }) => record.sender_key),
      ),
    ];
    // The message that arrived last names the list. Records count once the mail is
    // gone, because they saved the name in lowercase. Of the rules saved together,
    // the first one is about the newest mail.
    const named = records.filter(({ record }) => record.list_name);
    const name =
      rows.length > 0
        ? rows[0].row.list_name
        : named
            .filter(({ record }) => record.time === named[0].record.time)
            .at(-1)?.record.list_name;
    return {
      ...list,
      name: name || senders[0],
      detail: name ? senders.join(", ") : identifier(header ?? ""),
      rows,
      records,
      accounts: [
        ...new Set([...list.rows, ...list.records].map((r) => r.account)),
      ],
    };
  });
}

/** The list that `subscription` belongs to, also when only a rule or a record is left. */
export function findList(
  lists: MailingList[],
  account: string,
  subscription?: string,
): MailingList | undefined {
  return lists.find(
    (l) =>
      l.rows.some((r) => r.account === account && r.row.id === subscription) ||
      l.records.some(
        (r) => r.account === account && r.record.subscription === subscription,
      ),
  );
}

/** The request `method` makes, about the mail of `earlier` or else the newest mail
 * that offers it. */
export function requestBy(
  list: MailingList,
  method: UnsubscribeMethod,
  earlier?: { account: string; record: SubscriptionRecord },
): Selection | null {
  const able = list.rows.filter(({ row }) => row.methods.includes(method));
  const found =
    able.find(
      ({ account, row }) =>
        account === earlier?.account && row.id === earlier.record.subscription,
    ) ?? able[0];
  return found
    ? { account: found.account, subscription: found.row.id, method }
    : null;
}
export function offers(list: MailingList, method: UnsubscribeMethod): boolean {
  return requestBy(list, method) !== null;
}

/** The accounts whose saved Keep covers the list, with the record to clear. */
export function kept(list: MailingList): Map<string, string> {
  const found = new Map<string, string>();
  for (const { account, record } of list.records)
    if (record.claim === "kept" && !record.earlier && !found.has(account))
      found.set(account, record.id);
  return found;
}
export function filed(list: MailingList, account: string): boolean {
  return list.rules.some((rule) => rule.account === account);
}
/** Whether the page can offer a choice. A saved rule can go without any mail. */
export const hasChoice = (list: MailingList) =>
  list.rows.length > 0 || list.rules.length > 0;

/** What `goal` asks the server to do in one account. It is empty when the server
 * offers no such action there. */
export function goalActions(
  list: MailingList,
  account: string,
  goal: Goal,
): Selection[] {
  if (goal === "leave") return [];
  if (goal === "remove_mute")
    return list.rules
      .filter((rule) => rule.account === account)
      .map((rule) => ({ ...rule, method: goal }));
  const rows = list.rows.flatMap((r) =>
    r.account === account && r.row.methods.includes(goal) ? [r.row] : [],
  );
  // A filing rule names the header as the messages write it, so each spelling needs one.
  const headers = rows.map((row) => (goal === "mute" ? row.list_id : null));
  return rows
    .filter((_, i) => headers.indexOf(headers[i]) === i)
    .map((row) => ({ account, subscription: row.id, method: goal }));
}
export const goalOffered = (list: MailingList, account: string, goal: Goal) =>
  goal === "leave" || goalActions(list, account, goal).length > 0;

/** The actions a choice was made with. It is empty while the user has only opened it. */
export const madeWith = (choice: Choice): Selection[] =>
  choice.kind === "each"
    ? choice.selections
    : choice.request
      ? [choice.request]
      : [];
/** What no longer fits about a choice: actions that the server no longer offers and
 * filing rules for spellings that came later. The user has to choose again. */
export function outdated(list: MailingList, choice: Choice): Selection[] {
  const made = madeWith(choice);
  const header = (s: Selection) =>
    list.rows.find((r) => r.account === s.account && r.row.id === s.subscription)
      ?.row.list_id;
  const rules = made.filter((s) => s.method === "mute");
  const later = [...new Set(rules.map((s) => s.account))]
    .flatMap((account) => goalActions(list, account, "mute"))
    .filter(
      (s) =>
        !rules.some((r) => r.account === s.account && header(r) === header(s)),
    );
  const gone = made.filter(({ account, subscription, method }) =>
    method === "remove_mute"
      ? !list.rules.some(
          (r) => r.account === account && r.subscription === subscription,
        )
      : !list.rows.some(
          (r) =>
            r.account === account &&
            r.row.id === subscription &&
            r.row.methods.includes(method),
        ),
  );
  return [...gone, ...later];
}
/** What a choice asks the server to do. It is empty while the choice is not ready. */
export function selectionsFor(list: MailingList, choice: Choice): Selection[] {
  return outdated(list, choice).length > 0 ? [] : madeWith(choice);
}

/** The accounts a choice changes. */
export function touched(list: MailingList, choice: Choice): string[] {
  return choice.kind === "stop"
    ? list.accounts
    : choice.selections.map((s) => s.account);
}

/** The mail of a list in one account. */
export function mailIn(list: MailingList, account: string) {
  const rows = list.rows.flatMap((r) => (r.account === account ? [r.row] : []));
  return {
    count: rows.reduce((sum, r) => sum + r.count_12_months, 0),
    unread: rows.every((r) => r.flags_known)
      ? rows.reduce((sum, r) => sum + r.unread_volume, 0)
      : null,
    inbox: rows.some((r) => r.suggestion.count > 0),
    // The server gives every row of a list in one account the same suggestion.
    suggestion: rows[0]?.suggestion,
  };
}

/** Whether the list needs a filing rule but its address has no role yet. */
export function roleMissing(list: MailingList, account: string): boolean {
  return list.rows.some(
    (r) => r.account === account && r.row.list_id && r.row.role === "unknown_or_mixed",
  );
}

/** One thing the user has to settle about a list. */
export interface Need {
  about: Topic;
  account: string;
  record: SubscriptionRecord;
  /** Older problems that a later request replaced. They settle with this one. */
  replaced: MailingList["records"];
}
/**
 * The open requests of a shown batch stay out, because the batch asks about them.
 * Once the user took the next step, an older problem with the list asks no more.
 * An unknown outcome keeps asking, because only the user can settle it.
 */
export function needs(list: MailingList, inBatch: Set<string>): Need[] {
  const late = new Map(
    list.rows.flatMap(({ row }): [string | null, Topic][] =>
      row.follow_up === "needs_attention"
        ? [[row.follow_up_request, "late"]]
        : row.follow_up === "reached_inbox"
          ? [[row.follow_up_request, "reached_inbox"]]
          : [],
    ),
  );
  const latest = list.records.findIndex(
    ({ record }) =>
      isStop(record.method) &&
      record.claim !== "not_started" &&
      record.claim !== "not_sent",
  );
  const isReplaced = (index: number) => {
    const { record } = list.records[index];
    return (
      latest >= 0 &&
      index > latest &&
      isStop(record.method) &&
      record.needs_attention &&
      record.claim !== "outcome_unknown"
    );
  };
  return list.records.flatMap(({ account, record }, index): Need[] => {
    if (inBatch.has(record.id) || isReplaced(index)) return [];
    const about = record.needs_attention
      ? record.claim
      : late.get(record.id);
    if (!about) return [];
    const replaced =
      index === latest ? list.records.filter((_, i) => isReplaced(i)) : [];
    return [{ about, account, record, replaced }];
  });
}

const reachedNobody = new Set<SubscriptionClaim>([
  "not_started",
  "not_sent",
  "mail_rejected",
  "sign_in_failed",
  "draft_prepared",
  "draft_opened",
]);
/** Whether the user marked the last request as not sent. Nothing proves that, so
 * the next one may reach the sender as a second request. */
export function mayRepeat(list: MailingList): boolean {
  const last = list.records.find(
    ({ record }) =>
      asksSender(record.method) && !reachedNobody.has(record.claim),
  );
  return last?.record.claim === "marked_not_sent";
}

const waiting = new Set<SubscriptionClaim>([
  "acknowledged",
  "accepted_for_processing",
  "mail_accepted",
]);
const settled = new Set<SubscriptionClaim>([
  ...waiting,
  "simulated",
  "marked_sent",
  "prepared",
  "kept",
]);
export const isWaiting = (claim: SubscriptionClaim) => waiting.has(claim);

/** The records that say how a list stands now, at most one per account and method. */
export function standing(list: MailingList): MailingList["records"] {
  const seen = new Set<string>();
  return list.records.filter(({ account, record }) => {
    // An action that never started changed nothing. Its batch names it.
    if (record.claim === "not_started") return false;
    // A Keep from an older version has no effect, so it only shows in the history.
    if (record.claim === "kept" && record.earlier) return false;
    const rule = record.method === "mute" || record.method === "remove_mute";
    const key = asksSender(record.method)
      ? "request"
      : `${account}:${rule ? "rule" : record.method}`;
    if (seen.has(key)) return false;
    seen.add(key);
    return (
      settled.has(record.claim) ||
      (record.claim === "rule_saved" && filed(list, account))
    );
  });
}

export const groups = [
  "attention",
  "choices",
  "review",
  "progress",
  "rest",
] as const;
export type Group = (typeof groups)[number];

export function groupOf(
  list: MailingList,
  chosen: boolean,
  inBatch: Set<string>,
): Group {
  if (needs(list, inBatch).length > 0) return "attention";
  if (chosen) return "choices";
  if (
    standing(list).length > 0 ||
    list.records.some(({ record }) => inBatch.has(record.id))
  )
    return "progress";
  if (list.rows.some(({ row }) => row.suggestion.state === "suggested"))
    return "review";
  return "rest";
}

/** An action of a batch with the list and record it is about, where they are known. */
export interface BatchItem {
  action: BatchAction;
  list?: MailingList;
  record?: SubscriptionRecord;
}
export function batchItems(
  batch: SubscriptionBatch,
  lists: MailingList[],
): BatchItem[] {
  return batch.actions.map((action) => {
    const list = findList(lists, action.account, action.subscription);
    return {
      action,
      list,
      record: list?.records.find((r) => r.record.id === action.entry)?.record,
    };
  });
}
