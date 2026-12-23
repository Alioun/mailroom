import type {
  AccountFiling,
  ActionMethod,
  BatchAction,
  Reach,
  SharedRequest,
  SharedWithheld,
  FilingChoice,
  FilingMethod,
  FilingRule,
  SubscriptionBatch,
  SubscriptionRecord,
  SubscriptionReviewInput,
  SubscriptionReviewView,
  SubscriptionRow,
  UnsubscribeMethod,
} from "../../subscriptions-api";
import type { Account, SubscriptionClaim } from "../../api";
import type { Topic } from "../subscription-wording";
import { identifier } from "../backlog/ListCleanupLink";

export type Selection = SubscriptionReviewInput["selections"][number];

/** One list at one receiving address, with its mail and records in every account. */
export interface MailingList {
  key: string;
  name: string;
  /** What tells two lists of one name apart. */
  detail: string;
  /** The receiving address as the sender knows it, so the alias of relayed mail. */
  recipient: string;
  /** The row whose last message arrived last comes first. */
  rows: { account: string; row: SubscriptionRow }[];
  /** The filing rules Mailroom saved. A rule outlives the mail of its list. */
  rules: { account: string; subscription: string }[];
  /** Mailroom's rules at the provider for this list. */
  filings: { account: string; rule: FilingRule }[];
  /** What each account that gets the list can do with rules. */
  filingIn: Record<string, AccountFiling>;
  /** Newest first. The accounts of a shared request hold one record together. */
  records: ListRecord[];
  accounts: string[];
  /** Whether the mail comes to another address than the login of its account, so
   * that the address can forward elsewhere. A rule tells that without any mail. */
  forwarded: boolean;
  /** Who gets the mail of the address, as the server last checked. Without a current
   * check it is missing. */
  reach?: Reach;
  /** The one request for all accounts that the address forwards to, or why there is none. */
  shared?: SharedRequest;
}
export interface ListRecord {
  account: string;
  record: SubscriptionRecord;
  /** Every account that holds the record, with its own name for the list. */
  copies: { account: string; subscription: string }[];
}

export type StopMethod = Extract<
  UnsubscribeMethod,
  "one_click" | "local_mail" | "browser_preparation" | "mail_app_preparation"
>;
export type Goal =
  | "leave"
  | "file"
  | "stop_filing"
  | Extract<UnsubscribeMethod, "remove_mute" | "keep" | "retirement_preparation">;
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
export const isStop = (method: ActionMethod) =>
  (stopMethods as ActionMethod[]).includes(method);
/** Methods that ask a sender to stop. A prepared link asks nobody. */
export const asksSender = (method: ActionMethod) =>
  method === "one_click" ||
  method === "local_mail" ||
  method === "mail_app_preparation";
/** The planned actions without the copies that repeat a shared request. */
export function oncePerRequest<
  A extends { method: ActionMethod; shared?: { id: string } },
>(actions: A[]): A[] {
  return actions.filter(
    ({ method, shared }, i) =>
      !shared ||
      i ===
        actions.findIndex((a) => a.shared?.id === shared.id && a.method === method),
  );
}
/** Whether the shared request takes the place of the accounts' own requests. */
const replacesOwn = ({ withheld }: SharedRequest) =>
  withheld === null || withheld === "kept" || withheld === "earlier_request";

/** One entry for each record. A shared request is one, although every account holds a copy. */
function oneEach(records: Omit<ListRecord, "copies">[]): ListRecord[] {
  const found = new Map<string, ListRecord>();
  for (const { account, record } of records) {
    const key = record.shared ? record.id : `${account}:${record.id}`;
    const copy = { account, subscription: record.subscription };
    const known = found.get(key);
    if (!known) found.set(key, { account, record, copies: [copy] });
    else {
      known.copies.push(copy);
      if (record.needs_attention && !known.record.needs_attention)
        Object.assign(known, { account, record });
    }
  }
  return [...found.values()];
}
/** The address a record is about, as the sender knows it. */
export const addressOf = ({ shared, list }: SubscriptionRecord) =>
  shared?.alias ?? list?.relayed?.alias ?? list?.recipient;

/** Joins the rows, records and filing rules that the server gives the same key. */
export function mailingLists(
  view: SubscriptionReviewView,
  places: Pick<Account, "id" | "login">[],
): MailingList[] {
  const lists = new Map<string, Omit<MailingList, "name" | "detail">>();
  const isLogin = (account: string, address: string) =>
    places.some(
      (a) => a.id === account && a.login.toLowerCase() === address.toLowerCase(),
    );
  const at = (key: string, recipient: string) => {
    const list = lists.get(key) ?? {
      key,
      recipient,
      rows: [],
      rules: [],
      filings: [],
      filingIn: {},
      records: [],
      accounts: [],
      forwarded: false,
    };
    lists.set(key, list);
    return list;
  };
  for (const { account, report, history, mutes, filing } of view.accounts) {
    for (const row of report.rows)
      at(row.list_key, row.relayed?.alias ?? row.recipient).rows.push({ account, row });
    for (const record of history)
      at(record.list_key, addressOf(record) ?? "").records.push({
        account,
        record,
        copies: [],
      });
    for (const subscription of Object.keys(mutes)) {
      const key =
        report.rows.find((row) => row.id === subscription)?.list_key ??
        history.find((record) => record.subscription === subscription)?.list_key;
      if (key) lists.get(key)?.rules.push({ account, subscription });
    }
    for (const rule of filing?.rules ?? [])
      at(rule.list_key, rule.recipient).filings.push({ account, rule });
    if (filing)
      for (const list of lists.values()) list.filingIn[account] = filing;
  }
  const found = [...lists.values()].map((list) => {
    const rows = list.rows.sort(
      (a, b) =>
        (b.row.last_arrival ?? 0) - (a.row.last_arrival ?? 0) ||
        a.account.localeCompare(b.account) ||
        a.row.id.localeCompare(b.row.id),
    );
    // The server lists the oldest first, which decides within one second.
    const records = oneEach(list.records)
      .reverse()
      .sort((a, b) => b.record.time - a.record.time);
    const header = [
      ...rows.map(({ row }) => row),
      ...records.map(({ record }) => record.list),
      ...list.filings.map(({ rule }) => rule),
    ]
      // A relay moves the sender's own List-Id to another header.
      .map((from) => (from && "relayed" in from && from.relayed ? from.relayed : from)?.list_id)
      .find(Boolean);
    const senders = [
      ...new Set(
        rows.length > 0
          ? rows.map(({ row }) => row.sender)
          : [
              ...records.map(({ record }) => record.sender_key),
              ...list.filings.map(({ rule }) => rule.sender),
            ],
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
    const id = identifier(header ?? "");
    return {
      ...list,
      id,
      name: name || senders[0],
      detail: name ? senders.join(", ") : id,
      rows,
      records,
      accounts: [
        ...new Set(
          [...list.rows, ...list.records, ...list.filings].map((r) => r.account),
        ),
      ],
      forwarded:
        rows.some(({ row }) => row.alias ?? row.relayed) ||
        list.filings.some(({ account, rule }) => !isLogin(account, rule.recipient)),
      reach: view.reaches[list.key],
      shared: view.shared.find(({ id }) =>
        rows.some(({ row }) => row.shared === id),
      ),
    };
  });
  // Two lists of one sender can have one name, and then only the identifier differs.
  const label = (l: (typeof found)[number]) =>
    JSON.stringify([l.name, l.detail, l.recipient]);
  const labels = found.map(label);
  return found.map(({ id, ...list }, i) =>
    id && list.detail !== id && labels.indexOf(labels[i]) !== labels.lastIndexOf(labels[i])
      ? { ...list, detail: `${list.detail}, ${id}` }
      : list,
  );
}

/** Whether the record, or a copy of it, is about this list of this account. */
export const holds = (
  { copies }: ListRecord,
  account: string,
  subscription?: string,
) => copies.some((c) => c.account === account && c.subscription === subscription);

/** The list that `subscription` belongs to, also when only a rule or a record is left. */
export function findList(
  lists: MailingList[],
  account: string,
  subscription?: string,
): MailingList | undefined {
  return lists.find(
    (l) =>
      l.rows.some((r) => r.account === account && r.row.id === subscription) ||
      l.records.some((r) => holds(r, account, subscription)) ||
      l.filings.some(
        (f) => f.account === account && f.rule.subscription === subscription,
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
  const { shared } = list;
  if (shared && replacesOwn(shared) && asksSender(method)) {
    // One selection stands for every account, whichever of them it names.
    const member = shared.accounts.find((a) => a.subscription);
    return member && shared.methods.includes(method)
      ? {
          account: member.account,
          subscription: member.subscription!,
          method,
          shared: true,
        }
      : null;
  }
  const offering = list.rows.filter(({ row }) => row.methods.includes(method));
  // A Keep always holds back the request of its own account.
  const keeps = kept(list);
  const free = offering.filter(({ account }) => !keeps.has(account));
  const able = asksSender(method) && free.length > 0 ? free : offering;
  const found =
    able.find(
      ({ account, row }) =>
        account === earlier?.account && row.id === earlier.record.subscription,
    ) ?? able[0];
  return found
    ? { account: found.account, subscription: found.row.id, method }
    : null;
}
/** What to check again after a batch. A request can come from other mail by now, and
 * several accounts can share one that was their own, or the other way round. */
export function selectAgain(items: BatchItem[]): Selection[] {
  const found = items.flatMap(({ action, list, record }): Selection[] => {
    const { account, filing } = action;
    const subscription = action.subscription ?? record?.subscription;
    if (!subscription) return [];
    if (filing) {
      const { method, destination } = filing;
      const folders = list?.filingIn[account];
      if (destination === null || !folders) return [{ account, subscription, method }];
      return [{ account, subscription, method, filing: fileInto(folders, destination) }];
    }
    if (!record) return [];
    const { method } = record;
    const request =
      list && isStop(method) ? requestBy(list, method, { account, record }) : null;
    // Without a request to offer, the server says why there is none.
    return [
      request ?? {
        account,
        subscription,
        method,
        ...(record.shared && list?.shared ? { shared: true } : {}),
      },
    ];
  });
  const same = (a: Selection, b: Selection) =>
    a.account === b.account && a.subscription === b.subscription && a.method === b.method;
  return found.filter((s, i) => i === found.findIndex((other) => same(s, other)));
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
/** The Keeps that a request has to wait for. One does not count once a check proves
 * that the address stopped forwarding to its account, unless only the mail of that
 * account offers a request. */
export function blockingKeeps(list: MailingList): Map<string, string> {
  const keeps = kept(list);
  if (!list.reach) return keeps;
  const members = reached(list);
  const asking = list.rows
    .filter(({ row }) => row.methods.some(asksSender))
    .map(({ account }) => account);
  const own = asking.every((account) => keeps.has(account)) ? asking : [];
  return new Map(
    [...keeps].filter(
      ([account]) => members.includes(account) || own.includes(account),
    ),
  );
}
/** The accounts whose Keep holds nothing back, because the address left them. */
export function liftedKeeps(list: MailingList): string[] {
  const blocking = blockingKeeps(list);
  return [...kept(list).keys()].filter((account) => !blocking.has(account));
}
/** Whether an earlier request may already have reached the list. */
export function blockedByEarlier(list: MailingList): boolean {
  return list.shared && replacesOwn(list.shared)
    ? list.shared.blocked_by.length > 0
    : list.rows.some(({ row }) => row.request_blocked_by.length > 0);
}
export const requestBlocked = (list: MailingList) =>
  blockingKeeps(list).size > 0 || blockedByEarlier(list);
/** Why there is no request for all accounts, and whether the accounts can still
 * send their own. */
export function withheld(
  list: MailingList,
): { code: SharedWithheld; ownLeft: boolean } | null {
  const own = list.rows
    .map(({ row }) => row.request_withheld)
    .find((code) => code !== undefined);
  const code = list.shared?.withheld ?? own;
  return code ? { code, ownLeft: own === undefined } : null;
}
/** The accounts that a request to the sender stops the list in. Without a current
 * check, each account that knows the list counts. */
export function reached(list: MailingList): string[] {
  return list.reach?.accounts.map((a) => a.account) ?? list.accounts;
}
/** Whether the list came through an address that can forward elsewhere, and no
 * current check proves who gets its mail now. */
export function forwardingUnknown(reach: Reach | undefined, list: MailingList): boolean {
  return !reach && (list.accounts.length > 1 || list.forwarded);
}
/** Where a request stops the list: in accounts, and in mailboxes of nobody connected. */
export function recipients(reach: Reach | undefined, known: string[]): string[] {
  return reach
    ? [...reach.accounts.map((a) => a.account), ...reach.other_mailboxes]
    : known;
}
export function filed(list: MailingList, account: string): boolean {
  return list.rules.some((rule) => rule.account === account);
}
/** Whether the page can offer a choice. A saved rule can go without any mail. */
export const hasChoice = (list: MailingList) =>
  list.rows.length > 0 || list.rules.length > 0 || list.filings.length > 0;

/** Mailroom's rule for the list in one account. */
export const ruleIn = (list: MailingList, account: string) =>
  list.filings.find((f) => f.account === account)?.rule;
export const changesRule = (method: ActionMethod): method is FilingMethod =>
  method === "file" || method === "stop_filing";
/** Whether only a check or the provider's own settings can settle the rule. */
export const isClosed = (rule?: FilingRule) =>
  rule?.status === "edited" || rule?.status === "outcome_unknown";
/** Whether Mailroom could not see its rule at the provider since the last good
 * check, so nobody knows what the rule does now. */
export const isUnseen = (rule?: FilingRule, filing?: AccountFiling): boolean =>
  Boolean(rule?.installed) &&
  (Boolean(filing?.access_ended) || rule!.installed!.check_failed_at !== null);

/** Where the next message of a list goes in one account while nothing changes. */
export type NextMail =
  | { state: "gone" | "folder_gone" | "no_answer" | "unchecked" | "edited" }
  | { state: "filed" | "unknown" | "earlier" | "inbox" }
  | { state: "other_rules" | "filter_gone" }
  /** Nobody knows what the rule does now, but a good check found it. */
  | { state: "last_seen"; folder: string }
  /** Mailroom's own rule runs, or the user noted a filter. */
  | { state: "rule" | "filter"; folder: string };
/** What is known about the next message of a list in one account, and what limits it.
 * The status of the rule, the review and both columns of the table only word this. */
export interface Outlook {
  /** Whether a current check proves that the list's mail arrives in the account. */
  arrives: "yes" | "unproven" | "no";
  now: NextMail;
  /** The user's own rules that can act before Mailroom's. Nothing when Mailroom
   * cannot tell which, as for a rule that the review has yet to place. */
  first: string[] | null;
  /** What makes an approved change to the rule take effect. */
  change: "mailroom" | "user" | "nothing";
}
export function outlook(
  list: MailingList,
  account: string,
  reach: Reach | undefined,
): Outlook {
  const arrives = !recipients(reach, [account]).includes(account)
    ? "no"
    : forwardingUnknown(reach, list)
      ? "unproven"
      : "yes";
  const installed = ruleIn(list, account)?.installed;
  return {
    arrives,
    now: nextMail(list, account, arrives),
    first: installed ? installed.may_act_first : null,
    change: changedBy(list.filingIn[account]),
  };
}
function changedBy(filing?: AccountFiling): Outlook["change"] {
  if (filing?.access.mode === "made_up") return "mailroom";
  if (filing?.access.mode === "user") return "user";
  // Mailroom changes a rule only after it has read the current ones.
  return filing?.access.live_writes &&
    filing.access.rules_current &&
    !filing.access_ended
    ? "mailroom"
    : "nothing";
}
/** The first state that applies counts. Mail and rules from before the address moved
 * say nothing about the next message, so that comes before any rule. Mail that came
 * before a rule says nothing about what the rule does now. */
function nextMail(
  list: MailingList,
  account: string,
  arrives: Outlook["arrives"],
): NextMail {
  if (arrives === "no") return { state: "gone" };
  const rule = ruleIn(list, account);
  if (rule) {
    const { status, installed, recorded } = rule;
    if (status === "destination_missing") return { state: "folder_gone" };
    if (status === "edited") return { state: "edited" };
    const seen =
      installed?.found.state === "unchanged" ? installed.destination : null;
    if (status === "outcome_unknown" || isUnseen(rule, list.filingIn[account])) {
      if (seen) return { state: "last_seen", folder: seen };
      return { state: status === "outcome_unknown" ? "no_answer" : "unchecked" };
    }
    if (seen) return { state: "rule", folder: seen };
    if (recorded?.destination)
      return { state: "filter", folder: recorded.destination };
    if (recorded) return { state: "filter_gone" };
    if (installed) return { state: "other_rules" };
  }
  if (filed(list, account)) return { state: "filed" };
  if (!mailIn(list, account).inbox) return { state: "unknown" };
  return { state: arrives === "unproven" ? "earlier" : "inbox" };
}
/** The list after the review found no rule of Mailroom in `accounts` any more. */
export const withoutRules = (list: MailingList, accounts: string[]): MailingList => ({
  ...list,
  filings: list.filings.map(({ account, rule }) => ({
    account,
    rule:
      rule.installed && accounts.includes(account)
        ? {
            ...rule,
            status: "missing",
            installed: {
              ...rule.installed,
              found: { state: "missing" },
              check_failed_at: null,
            },
          }
        : rule,
  })),
});
/** A destination as the server takes it. A folder nobody has seen gets created. */
export const fileInto = (
  filing: AccountFiling,
  destination: string,
): FilingChoice => ({
  destination,
  ...(filing.folders.includes(destination) ? {} : { create: true }),
});

/** What `goal` asks the server to do in one account. It is empty when the server
 * offers no such action there. */
export function goalActions(
  list: MailingList,
  account: string,
  goal: Goal,
): Selection[] {
  if (goal === "leave") return [];
  if (changesRule(goal)) {
    const rule = ruleIn(list, account);
    if (isClosed(rule)) return [];
    if (goal === "stop_filing")
      return rule &&
        rule.status !== "needs_removal" &&
        rule.status !== "removed_unverified"
        ? [{ account, subscription: rule.subscription, method: goal }]
        : [];
    const filing = list.filingIn[account];
    const row = list.rows.find((r) => r.account === account && r.row.can_file);
    if (!filing || !row) return [];
    const folder = rule?.destination ?? filing.suggested;
    return [
      {
        account,
        subscription: row.row.id,
        method: goal,
        filing: fileInto(filing, folder),
      },
    ];
  }
  if (goal === "remove_mute")
    return list.rules
      .filter((rule) => rule.account === account)
      .map((rule) => ({ ...rule, method: goal }));
  const found = list.rows.find(
    (r) => r.account === account && r.row.methods.includes(goal),
  );
  return found ? [{ account, subscription: found.row.id, method: goal }] : [];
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
/** The actions of a choice that the server no longer offers. The user has to choose
 * again. */
export function outdated(list: MailingList, choice: Choice): Selection[] {
  return madeWith(choice).filter(({ account, subscription, method, shared }) => {
    if (changesRule(method))
      return !goalActions(list, account, method).some(
        (s) => s.subscription === subscription,
      );
    if (shared || (list.shared && replacesOwn(list.shared) && asksSender(method)))
      return !(
        shared &&
        requestBy(list, method)?.shared &&
        list.shared?.accounts.some(
          (a) => a.account === account && a.subscription === subscription,
        )
      );
    return method === "remove_mute"
      ? !list.rules.some(
          (r) => r.account === account && r.subscription === subscription,
        )
      : !list.rows.some(
          (r) =>
            r.account === account &&
            r.row.id === subscription &&
            r.row.methods.includes(method),
        );
  });
}
/** Whether a choice files mail in a new folder that has no name yet. */
export const lacksFolder = (choice: Choice): boolean =>
  madeWith(choice).some((s) => s.filing?.destination.trim() === "");
/** What a choice asks the server to do. It is empty while the choice is not ready. */
export function selectionsFor(list: MailingList, choice: Choice): Selection[] {
  return outdated(list, choice).length > 0 || lacksFolder(choice)
    ? []
    : madeWith(choice);
}

/** The accounts a choice changes. */
export function touched(list: MailingList, choice: Choice): string[] {
  return choice.kind === "stop"
    ? reached(list)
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

/** One thing the user has to settle about a list. */
export interface Need {
  about: Topic;
  account: string;
  record: SubscriptionRecord;
  /** Older problems that a later request replaced. They settle with this one. */
  replaced: ListRecord[];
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
export function standing(list: MailingList): ListRecord[] {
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
  if (
    needs(list, inBatch).length > 0 ||
    list.filings.some(({ rule }) => rule.needs_attention)
  )
    return "attention";
  if (chosen) return "choices";
  if (
    standing(list).length > 0 ||
    list.filings.length > 0 ||
    list.records.some(({ record }) => inBatch.has(record.id))
  )
    return "progress";
  if (list.rows.some(({ row }) => row.suggestion.state === "suggested"))
    return "review";
  return "rest";
}

/** An action of a batch with the list and record it is about, where they are known.
 * The copies of a shared request are one action. */
export interface BatchItem {
  action: BatchAction;
  /** Every account that holds a copy. */
  accounts: string[];
  list?: MailingList;
  record?: SubscriptionRecord;
}
export function batchItems(
  batch: SubscriptionBatch,
  lists: MailingList[],
): BatchItem[] {
  const entries = [...new Set(batch.actions.map((a) => a.entry))];
  return entries.map((entry) => {
    const copies = batch.actions.filter((a) => a.entry === entry);
    // An account that is gone no longer names the list, so another copy does. Every
    // account has to hold its approval, so one change stops them all.
    const action = {
      ...(copies.find((a) => a.subscription) ?? copies[0]),
      changed: copies.find((a) => a.changed)?.changed ?? null,
      can_continue: copies.every((a) => a.can_continue),
    };
    const list = findList(lists, action.account, action.subscription);
    return {
      action,
      accounts: copies.map((a) => a.account),
      list,
      record: list?.records.find((r) => r.record.id === entry)?.record,
    };
  });
}
