import { useContext, useEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import { AlertTriangle, ArrowLeft } from "lucide-react";
import type { SubscriptionReviewPreview } from "../../subscriptions-api";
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
  filingNote,
  limitSentence,
} from "../subscription-wording";
import type { Effect } from "../subscription-wording";
import { methodName } from "./labels";
import { asksSender, findList, isStop, mayRepeat } from "./model";
import type { MailingList } from "./model";
import { Exact, Named } from "./Named";
import { NextMessage } from "./NextMessage";

type PlannedAction =
  SubscriptionReviewPreview["previews"][number]["actions"][number];

/** The effects of the actions on one list, joined over the accounts they share. */
function effects(
  actions: PlannedAction[],
  list: MailingList | undefined,
  login: (account: string) => string,
): Effect[] {
  const found = new Map<string, Effect>();
  for (const act of actions) {
    const stop = isStop(act.method);
    const key = [act.method, act.destination, stop && act.subscription].join("|");
    const effect = found.get(key) ?? {
      method: act.method,
      accounts: stop ? (list?.accounts ?? [act.account]).map(login) : [],
      actions: 0,
      recipient: act.recipient,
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

  const actions = plan.previews.flatMap((p) => p.actions);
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
          <PlannedList key={key} {...entry} login={login} />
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
  login,
}: {
  list?: MailingList;
  actions: PlannedAction[];
  login: (account: string) => string;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const name = list?.name ?? actions[0].sender;
  const files = actions.some((a) => a.method === "mute");
  return (
    <li>
      <h3>
        <bdi>{name}</bdi>
      </h3>
      {effects(actions, list, login).map((effect) => (
        <p key={`${effect.method}:${effect.destination}`}>
          <Named names={[name]}>{effectSentence(effect, name, language)}</Named>
        </p>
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
      {files && <p className="help">{filingNote(t)}</p>}
      <Details
        title={t("Table and single actions", "Tabelle und einzelne Aktionen")}
        defaultOpen={actions.some((a) => a.method === "local_mail")}
      >
        {list && (
          <NextMessage
            list={list}
            accounts={list.accounts}
            login={login}
            after={(account) => {
              const act =
                actions.find((a) => isStop(a.method)) ??
                actions.find((a) => a.account === account);
              return act
                ? destinationAfter(act.method, name, act.destination ?? "", t)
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
  const card = act.copy_card;
  const facts: [string, string | null | undefined][] = [
    [t("Account", "Konto"), login(act.account)],
    [t("Sender", "Absender"), act.sender],
    [
      t("Receiving address", "Empfängeradresse"),
      act.recipient || t("unknown address", "unbekannte Adresse"),
    ],
    [t("List", "Liste"), act.list_id && identifier(act.list_id)],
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
      <dl>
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
      <p className="help">{limitSentence(act.method, t)}</p>
    </div>
  );
}
