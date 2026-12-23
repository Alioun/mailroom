import { useContext, useEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import { AlertTriangle, ArrowLeft } from "lucide-react";
import type { Account } from "../../api";
import type {
  FilingPlan,
  SubscriptionReviewPreview,
  UnsubscribeMethod,
} from "../../subscriptions-api";
import {
  Action,
  Busy,
  CheckField,
  Details,
  LanguageContext,
  Notice,
  useCopy,
} from "../components";
import { identifier } from "../backlog/ListCleanupLink";
import { pluralCount } from "../format";
import {
  claimSentence,
  destinationAfter,
  dialogNote,
  dialogOpen,
  effectSentence,
  liftedKeepSentence,
  limitSentence,
  listed,
} from "../subscription-wording";
import type { Effect } from "../subscription-wording";
import { nextMailAfter } from "../filing-wording";
import { accountNames, methodName } from "./labels";
import {
  asksSender,
  changesRule,
  findList,
  forwardingUnknown,
  outlook,
  isStop,
  mayRepeat,
  oncePerRequest,
  recipients,
  withoutRules,
} from "./model";
import type { MailingList } from "./model";
import { Exact, Named } from "./Named";
import { NextMessage } from "./NextMessage";
import { PlannedRule, PlannedRuleLimits } from "./PlannedRule";

type PlannedAction =
  SubscriptionReviewPreview["previews"][number]["actions"][number];

type RuleChange = PlannedAction & { filing: FilingPlan };
type OtherAction = PlannedAction & { method: UnsubscribeMethod };
const isRuleChange = (act: PlannedAction): act is RuleChange =>
  changesRule(act.method) && Boolean(act.filing);
const isOther = (act: PlannedAction): act is OtherAction =>
  !changesRule(act.method);

/** The effects of the actions on one list, joined over the accounts they share. */
function effects(
  actions: OtherAction[],
  list: MailingList | undefined,
  login: (account: string) => string,
): Effect[] {
  const found = new Map<string, Effect>();
  for (const act of actions) {
    const stop = isStop(act.method);
    const key = [act.method, act.destination, stop && act.subscription].join("|");
    const named = act.reaches && accountNames(act.reaches.accounts, login);
    const others = act.reaches?.other_mailboxes ?? [];
    const own = stop ? (list?.accounts ?? [act.account]).map(login) : [];
    const effect = found.get(key) ?? {
      method: act.method,
      // An alias can have left every connected account.
      accounts: named?.length === 0 ? others : (named ?? own),
      unproven: Boolean(stop && list && forwardingUnknown(act.reaches, list)),
      actions: 0,
      others: named?.length === 0 ? [] : others,
      recipient: act.shared?.alias ?? act.relayed?.alias ?? act.recipient,
      destination: act.destination,
      from: act.copy_card?.from ?? null,
    };
    effect.actions += 1;
    if (!stop && !effect.accounts.includes(login(act.account)))
      effect.accounts.push(login(act.account));
    found.set(key, effect);
  }
  return [...found.values()];
}

/** Shows exactly what Mailroom does after the approval, and asks for it. */
export function Review({
  plan,
  changed,
  setAside,
  held,
  lists,
  accountOf,
  login,
  synthetic,
  busy,
  error,
  onBack,
  onApprove,
}: {
  plan: SubscriptionReviewPreview;
  /** Whether a fact changed, so this review replaced the one the user approved. */
  changed: boolean;
  /** Why each action stays out, in one sentence. */
  setAside: ReactNode[];
  held: string[];
  lists: MailingList[];
  accountOf: (account: string) => Account;
  login: (account: string) => string;
  synthetic: boolean;
  busy: boolean;
  error: ReactNode;
  onBack: () => void;
  onApprove: () => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const heading = useRef<HTMLHeadingElement>(null);
  const notice = useRef<HTMLDivElement>(null);
  const mail = useRef<HTMLDivElement>(null);
  const [mailConfirmed, setMailConfirmed] = useState(false);
  const [missing, setMissing] = useState(false);
  useEffect(() => {
    (changed ? notice : heading).current?.focus();
    setMailConfirmed(false);
    setMissing(false);
  }, [plan, changed]);

  // Every account approves its copy of a shared request, but it goes out once.
  const actions = oncePerRequest(plan.previews.flatMap((p) => p.actions));
  const byList = new Map<string, { list?: MailingList; actions: PlannedAction[] }>();
  for (const act of actions) {
    const list = findList(lists, act.account, act.subscription);
    const key = list?.key ?? `${act.account}:${act.subscription}`;
    const entry = byList.get(key) ?? { list, actions: [] };
    entry.actions.push(act);
    byList.set(key, entry);
  }
  const count = pluralCount(
    actions.length,
    language,
    "action",
    "actions",
    "Aktion",
    "Aktionen",
  );

  function approve() {
    if (busy) return;
    if (plan.local_mail_confirmation && !mailConfirmed) {
      setMissing(true);
      mail.current?.querySelector<HTMLElement>('[role="checkbox"]')?.focus();
      return;
    }
    onApprove();
  }

  return (
    <section className="panel sub-review" aria-labelledby="review-title">
      <Action size="compact" onClick={onBack} disabled={busy}>
        <ArrowLeft size={14} aria-hidden="true" />
        {t("Back to Subscriptions", "Zurück zu Abonnements")}
      </Action>
      <h2 id="review-title" ref={heading} tabIndex={-1}>
        {t(`Check ${count}`, `${count} prüfen`)}
      </h2>
      {changed && (
        <div
          ref={notice}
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
      {synthetic && (
        <Notice tone="info">
          {t(
            "This is a demo with made-up mail. Mailroom contacts no one and opens nothing.",
            "Das ist eine Demo mit erfundenen Mails. Mailroom kontaktiert niemanden und öffnet nichts.",
          )}
        </Notice>
      )}
      <ul className="sub-plan">
        {[...byList].map(([key, entry]) => (
          <PlannedList
            key={key}
            {...entry}
            accountOf={accountOf}
            login={login}
          />
        ))}
      </ul>
      {(setAside.length > 0 || held.length > 0) && (
        <div>
          <h3>{t("Not in this review", "Nicht in dieser Prüfung")}</h3>
          <ul>
            {setAside.map((why, i) => (
              <li key={i}>{why}</li>
            ))}
            {held.map((name, i) => (
              <li key={i}>
                <Named names={[name]}>
                  {t(`${name} is on hold.`, `${name} ist zurückgestellt.`)}
                </Named>
              </li>
            ))}
          </ul>
        </div>
      )}
      <p>
        {t(
          "Mail you already have stays where it is. Your approval lasts 5 minutes, because mail and rules can change.",
          "Mails, die du schon hast, bleiben, wo sie sind. Deine Freigabe gilt 5 Minuten, weil sich Mails und Regeln ändern können.",
        )}
      </p>
      <Details title={t("Exact confirmation summary", "Bestätigungsdetails")}>
        <p lang="en">{plan.confirmation.display}</p>
      </Details>
      {plan.local_mail_confirmation && (
        <div ref={mail}>
          <CheckField
            checked={mailConfirmed}
            disabled={busy}
            onChange={(next) => {
              setMailConfirmed(next);
              setMissing(false);
            }}
          >
            {t(
              "Send the listed emails from the receiving addresses shown. Sent mail cannot be undone.",
              "Die aufgeführten E-Mails von den angezeigten Empfängeradressen senden. Gesendete E-Mails lassen sich nicht zurücknehmen.",
            )}
          </CheckField>
          <div role="alert">
            {missing && (
              <p className="sub-missing">
                {t(
                  "Confirm the emails first, because sent mail cannot be undone.",
                  "Bestätige zuerst die E-Mails, denn gesendete Mails lassen sich nicht zurücknehmen.",
                )}
              </p>
            )}
          </div>
        </div>
      )}
      {plan.confirmation.summary && <p className="help">{dialogNote(t)}</p>}
      {error && <Notice error>{error}</Notice>}
      <div className="actions">
        <Action primary aria-disabled={busy} onClick={approve}>
          {busy ? (
            <Busy>
              {plan.confirmation.summary
                ? dialogOpen(t)
                : t("Starting…", "Wird gestartet…")}
            </Busy>
          ) : (
            t(`Approve ${count}`, `${count} freigeben`)
          )}
        </Action>
      </div>
    </section>
  );
}

function PlannedList({
  list,
  actions,
  accountOf,
  login,
}: {
  list?: MailingList;
  actions: PlannedAction[];
  accountOf: (account: string) => Account;
  login: (account: string) => string;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const name = list?.name ?? actions[0].sender;
  const request = actions.find((a) => isStop(a.method));
  // The plan names who gets the mail, and mail from before can be in other accounts.
  const stopsFor = request ? recipients(request.reaches, list?.accounts ?? []) : [];
  const reach = request ? request.reaches : list?.reach;
  // The review checked the rules again, so it knows more than the list.
  const current =
    list &&
    withoutRules(
      list,
      actions
        .filter((a) => isRuleChange(a) && a.filing.step === "discard")
        .map((a) => a.account),
    );
  const lifted = actions.find((a) => a.lifted_keeps?.length);
  return (
    <li>
      <h3>
        <bdi>{name}</bdi>
      </h3>
      {effects(actions.filter(isOther), list, login).map((effect) => (
        <p key={`${effect.method}:${effect.destination}`}>
          <Named names={[name]}>{effectSentence(effect, name, language)}</Named>
        </p>
      ))}
      {lifted && (
        <p className="sub-why">
          <AlertTriangle size={16} aria-hidden="true" />
          {liftedKeepSentence(
            accountNames(lifted.lifted_keeps!, login),
            lifted.shared?.alias ?? lifted.recipient,
            language,
          )}
        </p>
      )}
      {actions.filter(isRuleChange).map((act) => (
        <PlannedRule
          key={act.account}
          plan={act.filing}
          name={name}
          recipient={act.recipient}
          login={login(act.account)}
          provider={accountOf(act.account).provider}
          arrives={list ? outlook(list, act.account, reach).arrives : "unproven"}
        />
      ))}
      {list && mayRepeat(list) && actions.some((a) => asksSender(a.method)) && (
        <p className="sub-why">
          <AlertTriangle size={16} aria-hidden="true" />
          <Named names={[name]}>
            {claimSentence(
              "marked_not_sent",
              { sender: name, recipient: list.recipient },
              t,
            )}
          </Named>
        </p>
      )}
      <Details
        title={t("Table and single actions", "Tabelle und einzelne Aktionen")}
        defaultOpen={actions.some((a) => a.method === "local_mail")}
      >
        {current && (
          <NextMessage
            list={current}
            reach={reach}
            accounts={[...new Set([...current.accounts, ...stopsFor])]}
            login={login}
            after={(account, known) => {
              const act =
                (stopsFor.includes(account) && request) ||
                actions.find((a) => a.account === account && !isStop(a.method));
              if (!act) return null;
              if (isRuleChange(act))
                return nextMailAfter(
                  act.filing,
                  known,
                  accountOf(account).provider,
                  t,
                  language,
                );
              return isOther(act)
                ? destinationAfter(
                    act.method,
                    name,
                    act.destination ?? "",
                    known.arrives === "unproven",
                    t,
                  )
                : null;
            }}
          />
        )}
        {actions.map((act) => (
          <PlannedActionFacts
            key={`${act.account}:${act.subscription}:${act.method}`}
            act={act}
            login={login}
          />
        ))}
      </Details>
    </li>
  );
}

function PlannedActionFacts({
  act,
  login,
}: {
  act: PlannedAction;
  login: (account: string) => string;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const card = act.copy_card;
  const { shared, reaches } = act;
  const everyone = reaches && [
    ...accountNames(reaches.accounts, login),
    ...reaches.other_mailboxes,
  ];
  const own = login(act.account);
  // The mail with the request can lie in an account that gets no more of it.
  const elsewhere = everyone && !(everyone.length === 1 && everyone[0] === own);
  const facts: [string, string | null | undefined][] = [
    shared
      ? [
          t("Accounts", "Konten"),
          listed(accountNames(shared.accounts, login), language),
        ]
      : [
          elsewhere
            ? t("Uses mail from", "Nutzt Mail aus")
            : t("Account", "Konto"),
          own,
        ],
    [
      t("Counts for", "Gilt für"),
      elsewhere
        ? listed(everyone, language) || t("nobody", "niemanden")
        : null,
    ],
    [t("Sender", "Absender"), act.sender],
    [
      t("Receiving address", "Empfängeradresse"),
      (shared?.alias ?? act.relayed?.alias ?? act.recipient) ||
        t("unknown address", "unbekannte Adresse"),
    ],
    [
      t("List", "Liste"),
      identifier(shared?.list_id ?? act.relayed?.list_id ?? act.list_id ?? ""),
    ],
    [t("Folder", "Ordner"), act.destination],
    [t("Server", "Server"), act.host],
    [t("Link", "Link"), card?.uri],
    [t("To", "An"), card?.to],
    [t("From", "Von"), card?.from],
    [
      t("Subject", "Betreff"),
      card?.to ? card.subject || t("none", "keiner") : null,
    ],
    [t("Text", "Text"), card?.body],
  ];
  return (
    <div className="sub-facts">
      <h4>{methodName(act.method, t)}</h4>
      <dl className="facts">
        {facts
          .filter(([, value]) => value)
          .map(([label, value]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd>
                <Exact>{value!}</Exact>
              </dd>
            </div>
          ))}
      </dl>
      {isRuleChange(act) && <PlannedRuleLimits plan={act.filing} />}
      {isOther(act) && <p className="help">{limitSentence(act.method, t)}</p>}
    </div>
  );
}
