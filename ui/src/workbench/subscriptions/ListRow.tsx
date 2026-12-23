import { useContext } from "react";
import type { ReactNode } from "react";
import { AlertTriangle, Check, CheckCircle2, Clock } from "lucide-react";
import type { Account, SubscriptionReason } from "../../api";
import { ForwardingNote } from "../SubscriptionSetup";
import type { ListAccount, SetupVisit } from "../SubscriptionSetup";
import {
  Action,
  CheckField,
  Details,
  LanguageContext,
  StatusBadge,
  useCopy,
} from "../components";
import {
  claimSentence,
  doneSentence,
  followUpSentence,
  question,
  readSentence,
  sharedRequestSentence,
  sharedSentence,
  suggestionSentence,
  versionsSentence,
} from "../subscription-wording";
import {
  asksSender,
  filed,
  hasChoice,
  isWaiting,
  mailIn,
  mayRepeat,
  needs,
  offers,
  requestBlocked,
  ruleIn,
  standing,
} from "./model";
import type { Choice, MailingList, Need, StopMethod } from "./model";
import { accountNames, reachOf } from "./labels";
import { FilingRuleStatus } from "./FilingRuleStatus";
import type { RuleActions } from "./FilingRuleStatus";
import { Named } from "./Named";

export interface RowActions {
  resolve: (need: Need, outcome: "sent" | "not_sent") => void;
  dismiss: (need: Need) => void;
  clearKeep: (account: string, record: string) => void;
  /** Opens a review of this one request, about the mail of `earlier` where it can.
   * The other choices stay. */
  request: (list: MailingList, method: StopMethod, earlier?: Need) => void;
  /** Opens the card at the choice for each account. */
  decide: (list: MailingList) => void;
  visit: (visit: SetupVisit) => void;
  rules: RuleActions;
}

/** One list with its question to the user, its status and its card. */
export function ListRow({
  list,
  places,
  scope,
  accountOf,
  login,
  choice,
  ready,
  outdated,
  held,
  ticked,
  open,
  busy,
  refused,
  inBatch,
  actions,
  onTick,
  onToggle,
  children,
}: {
  list: MailingList;
  /** The rows of the list, with the setup of their accounts. */
  places: ListAccount[];
  /** The accounts the page shows. */
  scope: Set<string>;
  accountOf: (account: string) => Account;
  login: (account: string) => string;
  choice?: Choice;
  ready: boolean;
  /** Whether the choice no longer fits, so the user has to choose again. */
  outdated: boolean;
  held: boolean;
  ticked: boolean;
  open: boolean;
  busy: boolean;
  refused: SubscriptionReason | null;
  inBatch: Set<string>;
  actions: RowActions;
  onTick: (on: boolean) => void;
  onToggle: () => void;
  children?: ReactNode;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const accounts = list.accounts.filter((a) => scope.has(a));
  const several = scope.size > 1 || list.accounts.length > 1;
  const asked = needs(list, inBatch);
  const now = standing(list).filter(
    ({ record }) => !asked.some((need) => need.record.id === record.id),
  );
  const mail = accounts
    .filter((a) => list.rows.some((r) => r.account === a))
    .map((account) => ({ account, ...mailIn(list, account) }));
  const suggestions = [
    ...new Set(
      mail.flatMap(({ suggestion }) =>
        suggestion?.state === "suggested"
          ? [suggestionSentence(suggestion, language)]
          : [],
      ),
    ),
  ];
  const where = [
    list.detail,
    list.recipient && t(`to ${list.recipient}`, `an ${list.recipient}`),
  ].filter(Boolean);
  // Without a list identity two accounts can show the same words.
  const label = [
    list.name,
    ...where,
    ...(several && list.accounts.length === 1
      ? list.accounts.map(login)
      : []),
  ].join(", ");
  const moved = new Map(
    places.flatMap(({ account, row, setup }) => {
      const forwarding = setup?.aliases.find(
        (a) => a.address === row.alias,
      )?.forwarding;
      return forwarding?.changed && scope.has(account.id)
        ? [[row.alias, forwarding] as const]
        : [];
    }),
  );
  const pending = list.records.some(({ record }) => inBatch.has(record.id));
  // A request that stands says whom it covers. Before that, the offer says it.
  const request = list.records.find(
    ({ record }) =>
      record.shared &&
      (inBatch.has(record.id) ||
        [...asked, ...now].some((shown) => shown.record.id === record.id)),
  )?.record;
  const reach = request?.shared
    ? sharedRequestSentence(
        reachOf(request.shared, request.reaches?.other_mailboxes ?? [], login),
        language,
      )
    : list.shared?.withheld === null && !open
      ? sharedSentence(
          reachOf(list.shared, list.reach?.other_mailboxes ?? [], login),
          language,
        )
      : null;
  const rules = list.filings.filter(({ account }) => scope.has(account));
  const showsSuggestion =
    !pending && !asked.length && !now.length && !rules.length;

  return (
    <li className={`sub-list ${open ? "open" : ""}`} data-list={list.key}>
      <div className="sub-tick">
        {list.rows.length > 0 && (
          <CheckField checked={ticked} onChange={onTick} disabled={busy}>
            <span className="sr-only">
              {t(`Select ${label}`, `${label} auswählen`)}
            </span>
          </CheckField>
        )}
      </div>
      <div className="sub-main">
        <div className="sub-name">
          <h3>
            <bdi>{list.name}</bdi>
          </h3>
          <RowBadge
            choice={choice}
            ready={ready}
            outdated={outdated}
            held={held}
            pending={pending}
          />
        </div>
        <p className="help sub-where">
          <Named names={list.detail.split(", ")}>{where.join(" · ")}</Named>
        </p>
        {mail.map(({ account, ...rest }) => (
          <p className="help" key={account}>
            {several && `${login(account)}: `}
            {readSentence(rest, language)}
          </p>
        ))}
        {reach && <p className="help">{reach}</p>}
        {[...moved].map(([alias, forwarding]) => (
          <ForwardingNote key={alias} forwarding={forwarding} />
        ))}
        {showsSuggestion &&
          suggestions.map((sentence) => <p key={sentence}>{sentence}</p>)}
        {asked.map((need) => (
          <NeedBlock
            key={`${need.account}:${need.record.id}`}
            need={need}
            list={list}
            account={several ? login(need.account) : null}
            login={several ? login : null}
            nameOf={login}
            busy={busy}
            refused={refused}
            actions={actions}
          />
        ))}
        {now.map(({ account, record }) => (
          <div className="sub-status" key={record.id}>
            {isWaiting(record.claim) ? (
              <Clock size={16} aria-hidden="true" />
            ) : (
              <Check size={16} aria-hidden="true" />
            )}
            <div>
              <p>
                {several && !asksSender(record.method) && `${login(account)}: `}
                <Named names={[list.name]}>
                  {claimSentence(
                    record.claim,
                    { sender: list.name, recipient: list.recipient },
                    t,
                  )}
                </Named>
              </p>
              {isWaiting(record.claim) && <Outlook list={list} id={record.id} />}
              {record.claim === "kept" && !record.earlier && (
                <Action
                  size="compact"
                  disabled={busy}
                  onClick={() => actions.clearKeep(account, record.id)}
                  aria-label={
                    several
                      ? t(
                          `Clear Keep for ${list.name} in ${login(account)}`,
                          `Behalten für ${list.name} in ${login(account)} aufheben`,
                        )
                      : t(
                          `Clear Keep for ${list.name}`,
                          `Behalten für ${list.name} aufheben`,
                        )
                  }
                >
                  {t("Clear Keep", "Behalten aufheben")}
                </Action>
              )}
            </div>
          </div>
        ))}
        {rules.map(({ account, rule }) => (
          <FilingRuleStatus
            key={`${account}:${rule.id}`}
            list={list}
            account={accountOf(account)}
            rule={rule}
            filing={list.filingIn[account]}
            login={several ? login(account) : null}
            busy={busy}
            actions={actions.rules}
            onVisit={actions.visit}
          />
        ))}
        {/* The open card says it beside the ways to ask again. */}
        {mayRepeat(list) && !open && (
          <div className="sub-status">
            <AlertTriangle size={16} aria-hidden="true" />
            <p>
              <Named names={[list.name]}>
                {claimSentence(
                  "marked_not_sent",
                  { sender: list.name, recipient: list.recipient },
                  t,
                )}
              </Named>
            </p>
          </div>
        )}
      </div>
      <Action
        id={`choose-${list.key}`}
        className="sub-toggle"
        size="compact"
        aria-expanded={open}
        aria-label={
          open
            ? t(`Close ${label}`, `${label} schließen`)
            : hasChoice(list)
              ? t(`Choose for ${label}`, `Für ${label} wählen`)
              : t(`Show ${label}`, `${label} anzeigen`)
        }
        onClick={onToggle}
      >
        {open
          ? t("Close", "Schließen")
          : hasChoice(list)
            ? t("Choose", "Wählen")
            : t("Show", "Anzeigen")}
      </Action>
      {children}
    </li>
  );
}

function RowBadge({
  choice,
  ready,
  outdated,
  held,
  pending,
}: {
  choice?: Choice;
  ready: boolean;
  outdated: boolean;
  held: boolean;
  pending: boolean;
}) {
  const t = useCopy();
  if (pending)
    return (
      <StatusBadge
        status="review"
        label={t("Not finished, see above", "Noch offen, siehe oben")}
      />
    );
  if (!choice) return null;
  if (outdated)
    return (
      <StatusBadge
        status="review"
        label={t("Choose again", "Neu wählen")}
      />
    );
  if (held)
    return (
      <StatusBadge status="review" label={t("On hold", "Zurückgestellt")} />
    );
  if (!ready)
    return (
      <StatusBadge
        status="review"
        tone="subtle"
        label={t("Not decided yet", "Noch nicht entschieden")}
      />
    );
  return (
    <StatusBadge
      status="review"
      tone="info"
      label={
        choice.kind === "stop"
          ? t("Stop it", "Abmelden")
          : t("Decided for each account", "Je Konto entschieden")
      }
    />
  );
}

/** What the mail since an accepted request says, and that nothing is left to do. */
function Outlook({ list, id }: { list: MailingList; id: string }) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const row = list.rows.find(({ row }) => row.follow_up_request === id)?.row;
  return (
    <>
      {row && (
        <p>
          <Named names={[list.name]}>
            {followUpSentence(
              row.follow_up,
              { sender: list.name, recipient: list.recipient },
              t,
            )}
          </Named>
        </p>
      )}
      {/* A Keep ends the follow-up, so later mail asks for nothing. */}
      {row?.follow_up !== "kept" && (
        <p className="sub-done">
          <CheckCircle2 size={16} aria-hidden="true" />
          <strong>
            {doneSentence(
              row?.follow_up_from ?? null,
              list.accounts.every(
                (a) => filed(list, a) || ruleIn(list, a)?.installed,
              ),
              list.rows.length === 0,
              language,
            )}
          </strong>
        </p>
      )}
    </>
  );
}

function NeedBlock({
  need,
  list,
  account,
  login,
  nameOf,
  busy,
  refused,
  actions,
}: {
  need: Need;
  list: MailingList;
  account: string | null;
  /** Names an account when the page shows several. */
  login: ((account: string) => string) | null;
  nameOf: (account: string) => string;
  busy: boolean;
  refused: SubscriptionReason | null;
  actions: RowActions;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const { about, record } = need;
  const asked = question(about, list.name, language);
  const blocked = refused !== null || requestBlocked(list);
  const canAsk = (method: StopMethod) =>
    offers(list, method) && !(blocked && asksSender(method));
  const finish = canAsk("browser_preparation") && (
    <Action
      key="finish"
      tone={about === "outcome_unknown" ? "default" : "primary"}
      size="compact"
      disabled={busy}
      onClick={() => actions.request(list, "browser_preparation")}
    >
      <Named names={[list.name]}>
        {t(
          `Finish on the site of ${list.name}`,
          `Auf der Seite von ${list.name} abmelden`,
        )}
      </Named>
    </Action>
  );
  // The sender accepted this request, so only the mail since then is left to settle.
  const accepted = about === "late" || about === "reached_inbox";
  const again = (["one_click", "local_mail"] as const).find(
    (m) => canAsk(m) && (accepted || m !== record.method),
  );
  const dismiss = !accepted && (
    <Action
      key="dismiss"
      size="compact"
      disabled={busy}
      aria-label={t(
        `Dismiss for ${list.name}`,
        `Für ${list.name} als erledigt vermerken`,
      )}
      onClick={() => actions.dismiss(need)}
    >
      {t("Dismiss", "Als erledigt vermerken")}
    </Action>
  );
  const askAgain = again && (
    <Action
      key="again"
      size="compact"
      disabled={busy}
      onClick={() => actions.request(list, again)}
    >
      {again === "one_click"
        ? t("Send a one-click request", "Mit einem Klick anfragen")
        : t("Ask by email", "Per E-Mail anfragen")}
    </Action>
  );
  const decide = hasChoice(list) && (
    <Action
      key="decide"
      size="compact"
      disabled={busy}
      onClick={() => actions.decide(list)}
    >
      {t("File it or keep it", "Ablegen oder behalten")}
    </Action>
  );
  const retry = record.method as StopMethod;

  let first: ReactNode;
  let others: ReactNode[];
  if (about === "reached_inbox") {
    first = list.accounts
      .filter((a) => filed(list, a) || ruleIn(list, a)?.installed)
      .map((a) => (
        <Action
          key={a}
          size="compact"
          disabled={busy}
          onClick={() =>
            ruleIn(list, a)?.installed
              ? actions.rules.check(list, a)
              : actions.visit({ account: a, page: "settings", target: "filing" })
          }
        >
          {login
            ? t(`Check the rule in ${login(a)}`, `Regel in ${login(a)} prüfen`)
            : t("Check the rule", "Regel prüfen")}
        </Action>
      ));
    others = [finish, askAgain, decide];
  } else if (
    about === "outcome_unknown" &&
    (record.method === "one_click" || record.method === "local_mail")
  ) {
    first = (
      <>
        <Action
          size="compact"
          disabled={busy}
          onClick={() => actions.resolve(need, "sent")}
        >
          {t("Yes, mark sent", "Ja, als gesendet vermerken")}
        </Action>
        <Action
          size="compact"
          disabled={busy}
          onClick={() => actions.resolve(need, "not_sent")}
        >
          {t("No, mark not sent", "Nein, als nicht gesendet vermerken")}
        </Action>
      </>
    );
    others = [finish];
  } else if (
    about === "link_prepared" ||
    about === "draft_prepared" ||
    about === "draft_opened"
  ) {
    first = dismiss;
    others = [
      canAsk(retry) && (
        <Action
          key="retry"
          size="compact"
          disabled={busy}
          onClick={() => actions.request(list, retry, need)}
        >
          {about === "link_prepared"
            ? t("Show the link again", "Link noch einmal anzeigen")
            : t("Prepare the draft again", "Entwurf noch einmal vorbereiten")}
        </Action>
      ),
      decide,
    ];
  } else if (
    about === "not_sent" ||
    about === "mail_rejected" ||
    about === "sign_in_failed"
  ) {
    const check = canAsk(retry) && (
      <Action
        key="check"
        size="compact"
        tone="primary"
        disabled={busy}
        onClick={() => actions.request(list, retry, need)}
      >
        {t("Check the request again", "Anfrage noch einmal prüfen")}
      </Action>
    );
    first = check || finish || dismiss;
    others = [check && finish, askAgain, decide, (check || finish) && dismiss];
  } else {
    first = finish || askAgain || dismiss || decide;
    others = [finish && askAgain, decide, first !== dismiss && dismiss];
  }
  const more = others.filter((o) => o && o !== first);

  return (
    <div className="sub-need">
      <h4>
        <AlertTriangle size={16} aria-hidden="true" />
        <Named names={[list.name]}>
          {asked?.title ??
            claimSentence(
              record.claim,
              { sender: list.name, recipient: list.recipient },
              t,
            )}
        </Named>
      </h4>
      {asked && (
        <p>
          <Named names={[list.name]}>{asked.advice}</Named>
        </p>
      )}
      {record.versions && (
        <p>
          {versionsSentence(
            accountNames(record.versions, nameOf).map((account, i) => ({
              account,
              claim: record.versions![i].claim,
            })),
            t,
          )}
        </p>
      )}
      {account && !asksSender(record.method) && <p className="help">{account}</p>}
      <div className="cell-actions">{first}</div>
      {more.length > 0 && (
        <Details title={t("Other options", "Andere Möglichkeiten")}>
          <div className="cell-actions">{more}</div>
        </Details>
      )}
    </div>
  );
}
