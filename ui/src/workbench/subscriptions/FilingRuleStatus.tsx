import { useContext } from "react";
import type { ReactNode } from "react";
import { AlertTriangle, Check, CircleDashed } from "lucide-react";
import type { Account } from "../../api";
import type {
  AccountFiling,
  FilingRule,
  FilingGuide,
} from "../../subscriptions-api";
import { Action, Details, LanguageContext, useCopy } from "../components";
import {
  changeName,
  folderResult,
  goneSentence,
  outcomeName,
  ruleReasons,
  ruleStanding,
} from "../filing-wording";
import { formatDateTime, formatNumber, pluralCount } from "../format";
import { providerName } from "../SubscriptionSetup";
import type { SetupVisit } from "../SubscriptionSetup";
import { FiledMail } from "./FiledMail";
import { FilingSteps } from "./FilingSteps";
import { goalActions, isUnseen, outlook } from "./model";
import type { MailingList, Selection } from "./model";
import { Exact, Named } from "./Named";

/** What the user can do about a rule. */
export interface RuleActions {
  /** Reads the rules of an account at its provider. */
  check: (list: MailingList, account: string) => void;
  /** Saves that the user finished the guided steps. */
  record: (list: MailingList, account: string, rule: FilingRule) => void;
  forget: (list: MailingList, account: string, rule: FilingRule) => void;
  /** Opens a review of this one change. The other choices stay. */
  review: (list: MailingList, selection: Selection) => void;
  /** Opens the card at the folder of this account. */
  changeFolder: (list: MailingList, account: string) => void;
}

/** The ID of the element that shows a rule. */
export const ruleElement = (account: string, rule: FilingRule) =>
  `rule-${account}-${rule.id}`;

/** One rule: what it does as of the last check, and what is left to do about it. */
export function FilingRuleStatus({
  list,
  account,
  rule,
  filing,
  login,
  busy,
  actions,
  onVisit,
}: {
  list: MailingList;
  account: Account;
  rule: FilingRule;
  filing: AccountFiling;
  /** The login, when the page shows several accounts. */
  login: string | null;
  busy: boolean;
  actions: RuleActions;
  onVisit: (visit: SetupVisit) => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const { status, installed, guide, failed, recorded } = rule;
  const { access, access_ended: ended } = filing;
  const { name } = list;
  const failedAt = installed?.check_failed_at ?? null;
  const unseen = isUnseen(rule, filing);
  const known = outlook(list, account.id, list.reach);
  const standing = ruleStanding(rule, name, account.provider, known, unseen, t, language);
  const when = (at: number) => formatDateTime(at, language);
  const named = (text: string) => <Named names={[name]}>{text}</Named>;
  // An account can get one list at two addresses, so the name alone is not enough.
  const tell = (label: string) =>
    `${label}: ${[name, rule.recipient, login].filter(Boolean).join(", ")}`;

  // Without access, only the user can change a rule that Mailroom wrote.
  const locked = access.mode === "user" && installed !== null;
  const lost = ended && rule.manager === "mailroom";
  const applies = !locked && known.change !== "nothing";
  const unchecked = access.mode === "mailroom" && !access.rules_current;
  const [again] = goalActions(list, account.id, "file");
  const [end] = goalActions(list, account.id, "stop_filing");
  const button = (
    key: string,
    label: string,
    onClick: () => void,
    primary = false,
  ) => (
    <Action
      key={key}
      size="compact"
      tone={primary ? "primary" : "default"}
      disabled={busy}
      aria-label={tell(label)}
      onClick={onClick}
    >
      {label}
    </Action>
  );
  const apply = (label: string) =>
    again &&
    applies &&
    button("apply", label, () => actions.review(list, again), true);
  const check =
    access.mode !== "user" &&
    rule.manager === "mailroom" &&
    button(
      "check",
      status === "outcome_unknown"
        ? t("Check the rule", "Regel prüfen")
        : t("Check again", "Noch einmal prüfen"),
      () => actions.check(list, account.id),
      status === "outcome_unknown",
    );
  const change =
    again &&
    !locked &&
    button("change", t("Change the folder", "Ordner ändern"), () =>
      actions.changeFolder(list, account.id),
    );
  const stop =
    end &&
    button(
      "stop",
      status === "stop_pending"
        ? t("Stop it now", "Jetzt beenden")
        : t("Stop filing", "Nicht mehr ablegen"),
      () => actions.review(list, end),
      status === "stop_pending" && applies,
    );
  const forget =
    rule.unanswered_since === null &&
    (rule.manager === "user" ||
      (installed && installed.found.state !== "unchanged")) &&
    button("forget", t("Forget the rule", "Regel vergessen"), () =>
      actions.forget(list, account.id, rule),
    );
  const done = button(
    "done",
    t("The steps are done", "Schritte sind erledigt"),
    () => actions.record(list, account.id, rule),
    true,
  );
  const restore =
    lost &&
    button("restore", t("Open setting", "Einstellung öffnen"), () =>
      onVisit({ account: account.id, page: "settings", target: "filing" }),
    );

  // A folder can exist although the rule for it never ran.
  const unclearFolder = rule.activity.find(
    (a) => a.folder?.outcome === "no_answer",
  )?.folder;
  const options: Record<FilingRule["status"], ReactNode[]> = {
    saved: [
      apply(t("Set up the rule", "Regel einrichten")),
      (unclearFolder || (unchecked && access.live_writes)) && check,
      change,
      stop,
    ],
    active: [check, change, stop],
    change_pending: [
      apply(t("Change it now", "Jetzt ändern")),
      check,
      change,
      stop,
    ],
    stop_pending: applies ? [stop, check] : [check],
    outcome_unknown: [check],
    edited: [check, forget],
    missing: [
      apply(t("Set the rule up again", "Regel neu einrichten")),
      check,
      forget,
    ],
    destination_missing: [
      apply(t("Create the folder again", "Ordner neu anlegen")),
      change,
      check,
      stop,
    ],
    needs_setup: [done, change, stop, forget],
    needs_removal: [done, forget],
    set_up_unverified: [change, stop, forget],
    removed_unverified: [forget],
  };
  const [first, ...more] = [restore, ...options[status]].filter(Boolean);
  const steps = status === "needs_setup" || status === "needs_removal";
  const settled = !rule.needs_attention;
  const files = installed?.destination ?? recorded?.destination;
  const Icon = rule.needs_attention
    ? AlertTriangle
    : status === "active"
      ? Check
      : CircleDashed;

  const body = (
    <>
      {known.arrives === "no" && <p>{named(goneSentence(rule, name, login ?? account.login, t))}</p>}
      {standing.text && <p>{named(standing.text)}</p>}
      {login && <p className="help">{login}</p>}
      {installed && (
        <p className="help">
          {t(
            `Last seen at ${providerName(account.provider)}: ${when(installed.checked_at)}.`,
            `Zuletzt bei ${providerName(account.provider)} gesehen: ${when(installed.checked_at)}.`,
          )}{" "}
          {failedAt !== null &&
            t(
              `The check on ${when(failedAt)} failed, so the current state is unknown.`,
              `Die Prüfung am ${when(failedAt)} hat nicht geklappt, der jetzige Stand ist also unbekannt.`,
            )}
        </p>
      )}
      {lost && (
        <p>
          {t(
            "Mailroom no longer has access to your rules. Restore it in the settings to check or change this one.",
            "Mailroom hat keinen Zugang mehr zu deinen Regeln. Stell ihn in den Einstellungen wieder her, um diese zu prüfen oder zu ändern.",
          )}
        </p>
      )}
      {failed && (
        <p>
          {t(`Last attempt, ${when(failed.at)}:`, `Letzter Versuch, ${when(failed.at)}:`)}{" "}
          {named(ruleReasons[failed.reason][language](name))}
        </p>
      )}
      {unclearFolder && (
        <p>
          {t(
            `No clear answer came back about the new folder ${unclearFolder.name}. A check only reads your folders and rules.`,
            `Zum neuen Ordner ${unclearFolder.name} kam keine klare Antwort. Die Prüfung liest nur deine Ordner und Regeln.`,
          )}
        </p>
      )}
      {recorded && rule.manager === "user" && !steps && (
        <p className="help">
          {t(
            `Noted by you: ${when(recorded.at)}.`,
            `Von dir vermerkt: ${when(recorded.at)}.`,
          )}
        </p>
      )}
      {installed?.found.state === "edited" && (
        <Differences
          expected={installed.expected}
          found={installed.found.text}
          provider={providerName(account.provider)}
        />
      )}
      {guide && steps && <FilingSteps guide={guide} />}
      {first && <div className="cell-actions">{first}</div>}
      {files && (
        <FiledMail
          account={account}
          rule={rule}
          folder={files}
          about={tell}
        />
      )}
      {rule.arrivals && installed && <Arrivals rule={rule} />}
      {guide && status === "set_up_unverified" && <Match guide={guide} />}
      {more.length > 0 && (
        <Details title={t("Other options", "Andere Möglichkeiten")}>
          <div className="cell-actions">{more}</div>
        </Details>
      )}
      {rule.activity.length > 0 && (
        <Details title={t("Changes to this rule", "Änderungen an dieser Regel")}>
          <ul className="sub-history">
            {[...rule.activity].reverse().map((entry) => (
              <li key={entry.id}>
                <strong>{changeName(entry.method, entry.destination, t)}</strong>
                <p className="help">
                  {[
                    when(entry.at),
                    outcomeName(entry.outcome, t),
                    entry.folder && folderResult(entry.folder, t),
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </p>
              </li>
            ))}
          </ul>
        </Details>
      )}
    </>
  );
  const frame = {
    id: ruleElement(account.id, rule),
    tabIndex: -1,
    "data-filing": status,
  };
  if (settled)
    return (
      <div {...frame} className="sub-status filing-rule">
        <Icon size={16} aria-hidden="true" />
        <div>
          <p>{named(standing.title)}</p>
          {body}
        </div>
      </div>
    );
  return (
    <div {...frame} className="sub-need filing-rule">
      <h4>
        <Icon size={16} aria-hidden="true" />
        {named(standing.title)}
      </h4>
      {body}
    </div>
  );
}

/** Where the list's mail since the rule started is, as the last scan saw it. */
function Arrivals({ rule }: { rule: FilingRule }) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const { in_destination, unread_in_destination, in_inbox, newest } =
    rule.arrivals!;
  const n = (value: number) => formatNumber(value, language);
  const messages = (value: number) =>
    pluralCount(value, language, "message", "messages", "Mail", "Mails");
  const unread =
    in_destination > 0 &&
    t(
      `, ${n(unread_in_destination)} unread`,
      `, ${n(unread_in_destination)} ungelesen`,
    );
  return (
    <Details title={t("Mail since the rule started", "Mails seit dem Start der Regel")}>
      <dl className="filing-facts">
        <div>
          <dt>
            <bdi>{rule.installed!.destination}</bdi>
          </dt>
          <dd>
            {messages(in_destination)}
            {unread}
          </dd>
        </div>
        <div>
          <dt>{t("Inbox", "Posteingang")}</dt>
          <dd>{messages(in_inbox)}</dd>
        </div>
        {newest !== null && (
          <div>
            <dt>{t("Newest message", "Neueste Mail")}</dt>
            <dd>{formatDateTime(newest, language)}</dd>
          </div>
        )}
      </dl>
      <p className="help">
        {t(
          "As of your last scan. Mailroom sees where a message is, but not what moved it there.",
          "Stand der letzten Erfassung. Mailroom sieht, wo eine Mail liegt, aber nicht, wodurch sie dorthin kam.",
        )}
      </p>
    </Details>
  );
}

/** What the user's own filter should match and where it files. */
function Match({ guide }: { guide: FilingGuide }) {
  const t = useCopy();
  const facts: [string, string][] = [
    ...(guide.query
      ? [[t("Search text", "Suchtext"), guide.query] as [string, string]]
      : [
          [t("List-Id contains", "List-Id enthält"), guide.list_id] as [string, string],
          [t("Delivered-To contains", "Delivered-To enthält"), guide.recipient] as [string, string],
        ]),
    [
      guide.provider === "gmail" ? t("Label", "Label") : t("Folder", "Ordner"),
      guide.destination,
    ],
  ];
  return (
    <Details title={t("What the filter should do", "Was der Filter tun soll")}>
      <dl className="filing-facts">
        {facts.map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>
              <Exact>{value}</Exact>
            </dd>
          </div>
        ))}
      </dl>
    </Details>
  );
}

/** The lines of `a` that `b` lacks, each as often as it is missing. */
function without(a: string, b: string): string {
  const rest = b.split("\n").map((line) => line.trim());
  return a
    .split("\n")
    .filter((line) => {
      const at = rest.indexOf(line.trim());
      if (at >= 0) rest.splice(at, 1);
      return at < 0 && line.trim() !== "";
    })
    .join("\n");
}

function Differences({
  expected,
  found,
  provider,
}: {
  expected: string;
  found: string;
  provider: string;
}) {
  const t = useCopy();
  const ours = without(expected, found);
  const theirs = without(found, expected);
  return (
    <Details title={t("Differences", "Unterschiede")} defaultOpen>
      {!found.trim() ? (
        <p>
          {t(
            "Mailroom cannot read the changed rule.",
            "Mailroom kann die geänderte Regel nicht lesen.",
          )}
        </p>
      ) : !ours && !theirs ? (
        <p>
          {t(
            "Only the order or the spacing changed.",
            "Nur die Reihenfolge oder die Abstände haben sich geändert.",
          )}
        </p>
      ) : (
        <div className="filing-differences">
          {ours && (
            <div>
              <p>{t("Only in Mailroom's rule", "Nur in der Regel von Mailroom")}</p>
              <pre>{ours}</pre>
            </div>
          )}
          {theirs && (
            <div>
              <p>{t(`Only at ${provider}`, `Nur bei ${provider}`)}</p>
              <pre>{theirs}</pre>
            </div>
          )}
        </div>
      )}
    </Details>
  );
}
