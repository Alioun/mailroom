import { useContext, useEffect, useId, useRef } from "react";
import type { ReactNode } from "react";
import { AlertTriangle, ArrowDown, ArrowRight, Ban, Info } from "lucide-react";
import type { Account, SubscriptionReason } from "../../api";
import type { SharedWithheld } from "../../subscriptions-api";
import type { ListScope } from "../../backlog-api";
import type { FilingChoice } from "../../subscriptions-api";
import { ListCleanupLink } from "../backlog/ListCleanupLink";
import { nextMailChosen, obstacleSentence } from "../filing-wording";
import { filingGap, requestGaps, SetupGap } from "../SubscriptionSetup";
import type { ListAccount, SetupVisit } from "../SubscriptionSetup";
import {
  Action,
  Details,
  LanguageContext,
  StatusBadge,
  useCopy,
} from "../components";
import { formatDateTime, formatShortDate } from "../format";
import {
  arrivedSentence,
  claimName,
  claimSentence,
  destinationAfter,
  forwardsNowhere,
  liftedKeepSentence,
  listed,
  reasonSentence,
  relayLinkSentence,
  sharedRequestSentence,
  sharedSentence,
  suggestionSentence,
  versionsSentence,
  withheldSentence,
} from "../subscription-wording";
import {
  addressOf,
  asksSender,
  blockedByEarlier,
  blockingKeeps,
  changesRule,
  forwardingUnknown,
  goalActions,
  goalOffered,
  hasChoice,
  isClosed,
  kept,
  liftedKeeps,
  mailIn,
  mayRepeat,
  offers,
  outdated,
  reached,
  recipients,
  requestBy,
  ruleIn,
  selectionsFor,
  stopMethods,
  withheld,
} from "./model";
import type { Choice, Goal, MailingList, StopMethod } from "./model";
import { FileChoice } from "./FileChoice";
import { accountNames, methodName, reachOf, sourceName } from "./labels";
import { Named } from "./Named";
import { NextMessage } from "./NextMessage";

/** Asks what the user wants for one list, and shows what that would change. */
export function ListCard({
  list,
  places,
  scope,
  accountOf,
  login,
  choice,
  held,
  hidesAccounts,
  busy,
  refused,
  next,
  aliasSetting,
  onCheckRules,
  onChoose,
  onRelease,
  onClearKeep,
  onNext,
  onCleanUp,
  onVisit,
}: {
  list: MailingList;
  /** The rows of the list, with the setup of their accounts. */
  places: ListAccount[];
  scope: Set<string>;
  accountOf: (account: string) => Account;
  login: (account: string) => string;
  choice?: Choice;
  held: boolean;
  /** Whether the choice is on hold because the page hides one of its accounts. */
  hidesAccounts: boolean;
  busy: boolean;
  refused: SubscriptionReason | null;
  next?: MailingList;
  /** The account whose alias provider can change that a request is withheld. */
  aliasSetting: (code: SharedWithheld) => string | undefined;
  onCheckRules: (account: string) => void;
  onChoose: (choice: Choice | null) => void;
  onRelease: () => void;
  onClearKeep: (account: string, record: string) => void;
  onNext: () => void;
  onCleanUp: (account: string, scope: ListScope) => void;
  onVisit: (visit: SetupVisit) => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const id = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus(), []);

  const withMail = [...new Set(list.rows.map((r) => r.account))];
  // A saved rule can still be removed once the mail of its list is gone.
  const accounts = [
    ...new Set([
      ...withMail,
      ...[...list.rules, ...list.filings].map((r) => r.account),
    ]),
  ];
  const shown = accounts.filter((a) => scope.has(a));
  const keeps = kept(list);
  const several = accounts.length > 1;
  const stoppable = stopMethods.filter((m) => offers(list, m));
  const blocking = blockingKeeps(list);
  const earlier = blockedByEarlier(list);
  const covered = reached(list);
  const stopsFor = recipients(list.reach, list.accounts);
  const lifted = liftedKeeps(list);
  // A Keep and an earlier request have their own text, with what settles them.
  const none = withheld(list);
  const missingRequest =
    none && none.code !== "kept" && none.code !== "earlier_request" ? none : null;
  const setting = missingRequest && aliasSetting(missingRequest.code);
  const offer = list.shared?.withheld === null ? list.shared : undefined;
  const relayLinkOnly =
    list.rows.some(({ row }) => row.relay_link_only) &&
    !stoppable.includes("browser_preparation");
  const subject = { sender: list.name, recipient: list.recipient };
  const chosen = choice ? selectionsFor(list, choice) : [];
  const lost = choice ? outdated(list, choice) : [];
  const stop = choice?.kind === "stop" && lost.length === 0 ? choice : null;
  const each =
    choice?.kind === "each"
      ? choice.selections
      : withMail.length === 0
        ? []
        : null;
  const goalIn = (account: string): Goal | null =>
    lost.some((s) => s.account === account)
      ? null
      : ((each?.find((s) => s.account === account)?.method as Goal) ?? "leave");
  const missing =
    none && !none.ownLeft ? [] : requestGaps(places, offer?.methods ?? [], t);
  const filing = new Map(
    places.flatMap(({ account, setup }) => {
      const there = list.filingIn[account.id];
      // Gmail never lets Mailroom change filters, and the choice says so itself.
      const gap =
        (there?.access.mode === "user" || there?.access_ended) &&
        account.provider !== "gmail"
          ? filingGap(account, setup, t)
          : null;
      return gap ? [[account.id, gap] as const] : [];
    }),
  );
  const aliases = places.filter(
    ({ account, row }, i) =>
      row.alias &&
      scope.has(account.id) &&
      places.findIndex(
        (p) => scope.has(p.account.id) && p.row.alias === row.alias,
      ) === i,
  );
  const headers = withMail.flatMap((account) => {
    const row = list.rows.find((r) => r.account === account && r.row.list_id);
    return row
      ? [{ account, listId: row.row.list_id, recipient: row.row.recipient }]
      : [];
  });

  const noMail = (
    <h4 ref={heading} tabIndex={-1}>
      {t(
        "This list has no mail in your last scan.",
        "Bei der letzten Erfassung gab es keine Mails dieser Liste.",
      )}
    </h4>
  );
  const warning = mayRepeat(list) && (
    <p className="sub-why">
      <AlertTriangle size={16} aria-hidden="true" />
      <Named names={[list.name]}>
        {claimSentence("marked_not_sent", subject, t)}
      </Named>
    </p>
  );
  if (!hasChoice(list))
    return (
      <div className="sub-card">
        {noMail}
        {warning}
        <Evidence list={list} accounts={[]} login={login} />
      </div>
    );
  return (
    <div className="sub-card">
      {(missing.length > 0 || missingRequest) && (
        <div className="sub-gaps">
          {missingRequest && (
            <div className="sub-gap">
              <div>
                <p>
                  <strong>
                    {missingRequest.ownLeft
                      ? t(
                          "No shared request for all accounts",
                          "Keine gemeinsame Anfrage für alle Konten",
                        )
                      : t("No request for now", "Zurzeit keine Anfrage")}
                  </strong>
                </p>
                <p className="help">
                  {withheldSentence(
                    missingRequest.code,
                    list.recipient,
                    language,
                  )}
                </p>
              </div>
              {setting && (
                <Action
                  size="compact"
                  aria-label={`${t("Open setting", "Einstellung öffnen")}: SimpleLogin, ${list.name}`}
                  onClick={() =>
                    onVisit({
                      account: setting,
                      page: "settings",
                      target: "alias_provider",
                    })
                  }
                >
                  {t("Open setting", "Einstellung öffnen")}
                  <ArrowRight size={13} aria-hidden="true" />
                </Action>
              )}
            </div>
          )}
          {missing.map((gap) => (
            <SetupGap
              key={gap.method}
              gap={gap}
              list={list.name}
              login={several ? login(gap.account.id) : undefined}
              onVisit={onVisit}
            />
          ))}
        </div>
      )}
      {held && (
        <div className="sub-inset">
          <p>
            <strong>
              {t("This choice is on hold.", "Diese Auswahl ist zurückgestellt.")}
            </strong>{" "}
            {hidesAccounts
              ? t(
                  "It also changes an account that this page hides.",
                  "Sie ändert auch ein Konto, das hier ausgeblendet ist.",
                )
              : t(
                  "Mailroom leaves it out until you use it again.",
                  "Mailroom lässt sie weg, bis du sie wieder verwendest.",
                )}
          </p>
          <Action size="compact" onClick={onRelease}>
            {hidesAccounts
              ? t(
                  "Show all accounts and use it",
                  "Alle Konten anzeigen und Auswahl verwenden",
                )
              : t("Use this choice", "Auswahl verwenden")}
          </Action>
        </div>
      )}
      {lost.length > 0 && (
        <div className="sub-inset">
          <p>
            <strong>
              {t("Your choice no longer fits.", "Deine Auswahl passt nicht mehr.")}
            </strong>{" "}
            {t(
              "This list changed after you chose. Choose again.",
              "Diese Liste hat sich seit deiner Auswahl geändert. Wähle neu.",
            )}
          </p>
        </div>
      )}
      {withMail.length === 0 ? (
        noMail
      ) : (
        <fieldset disabled={busy}>
          <legend>
            <h4 ref={heading} tabIndex={-1}>
              <Named names={[list.name]}>
                {t(
                  `What do you want for ${list.name}?`,
                  `Was möchtest du mit ${list.name} machen?`,
                )}
              </Named>
            </h4>
          </legend>
          <div className="sub-picks">
            {stoppable.length > 0 && (
              <Pick
                name={`${id}-goal`}
                checked={stop !== null}
                disabled={blocking.size > 0 || (earlier && !offers(list, "browser_preparation"))}
                onPick={() => onChoose({ kind: "stop", request: null })}
                title={t("Stop it", "Abmelden")}
                detail={
                  offer
                    ? sharedSentence(
                        reachOf(offer, list.reach?.other_mailboxes ?? [], login),
                        language,
                      )
                    : covered.length > 0 && forwardingUnknown(list.reach, list)
                      ? arrivedSentence(covered.map(login), language)
                      : covered.length > 1
                        ? t(
                            `In ${listed(covered.map(login), language)} together, because they share one address.`,
                            `In ${listed(covered.map(login), language)} zugleich, denn sie teilen sich eine Adresse.`,
                          )
                        : stopsFor.length === 0
                          ? forwardsNowhere(list.recipient, t)
                          : undefined
                }
              />
            )}
            <Pick
              name={`${id}-goal`}
              checked={choice?.kind === "each"}
              onPick={() => onChoose({ kind: "each", selections: [] })}
              title={
                several
                  ? t("Decide for each account", "Für jedes Konto entscheiden")
                  : t("File it or keep it", "Ablegen oder behalten")
              }
              detail={t("The sender keeps writing.", "Der Absender schreibt weiter.")}
            />
          </div>
        </fieldset>
      )}
      {withMail.length > 0 && stoppable.length === 0 && !none && !relayLinkOnly && (
        <p className="sub-why">
          <Ban size={16} aria-hidden="true" />
          {t(
            "This mail offers no way to unsubscribe that Mailroom can check.",
            "Diese Mails nennen keinen Weg zum Abmelden, den Mailroom prüfen kann.",
          )}
        </p>
      )}
      {relayLinkOnly && (
        <p className="sub-why">
          <Ban size={16} aria-hidden="true" />
          {relayLinkSentence(list.recipient, t)}
        </p>
      )}
      {stoppable.length > 0 && blocking.size === 0 && lifted.length > 0 && (
        <p className="sub-why">
          <Info size={16} aria-hidden="true" />
          {liftedKeepSentence(
            lifted.map(login),
            list.recipient,
            language,
          )}
        </p>
      )}
      {(stoppable.length > 0 || none?.code === "kept") && blocking.size > 0 && (
        <div className="sub-why">
          <Ban size={16} aria-hidden="true" />
          <div>
            <Named names={[list.name]}>{reasonSentence("kept", subject, t)}</Named>
            <div className="cell-actions">
              {[...blocking].map(([account, record]) => (
                <Action
                  key={account}
                  size="compact"
                  disabled={busy}
                  onClick={() => onClearKeep(account, record)}
                >
                  {t(
                    `Clear Keep in ${login(account)}`,
                    `Behalten in ${login(account)} aufheben`,
                  )}
                </Action>
              ))}
            </div>
          </div>
        </div>
      )}
      {earlier && (
        <p className="sub-why">
          <Ban size={16} aria-hidden="true" />
          <Named names={[list.name]}>
            {reasonSentence("earlier_request", subject, t)}
          </Named>
        </p>
      )}
      {warning}

      {stop && (
        <fieldset disabled={busy} className="sub-section">
          <legend>
            <h4>
              <Named names={[list.name]}>
                {t(
                  `How should Mailroom ask ${list.name}?`,
                  `Wie soll Mailroom bei ${list.name} anfragen?`,
                )}
              </Named>
            </h4>
          </legend>
          <div className="sub-options">
            {stoppable.map((method) => (
              <Option
                key={method}
                name={`${id}-method`}
                checked={stop.request?.method === method}
                disabled={asksSender(method) && (refused !== null || earlier)}
                onPick={() =>
                  onChoose({ kind: "stop", request: requestBy(list, method) })
                }
              >
                {stopLabel(method, t)}
              </Option>
            ))}
          </div>
        </fieldset>
      )}

      {each && (
        <div className="sub-section">
          {shown.map((account) => (
            <EachAccount
              key={account}
              list={list}
              account={accountOf(account)}
              login={login(account)}
              name={`${id}-${account}`}
              goal={goalIn(account)}
              keep={keeps.get(account)}
              gap={
                filing.has(account) && (
                  <SetupGap
                    gap={filing.get(account)!}
                    list={`${list.name}, ${login(account)}`}
                    onVisit={onVisit}
                  />
                )
              }
              busy={busy}
              file={each.find((s) => s.account === account)?.filing}
              onFile={(filing) =>
                onChoose({
                  kind: "each",
                  selections: each.map((s) =>
                    s.account === account && s.method === "file"
                      ? { ...s, filing }
                      : s,
                  ),
                })
              }
              onCheckRules={() => onCheckRules(account)}
              onClearKeep={onClearKeep}
              onGoal={(goal) =>
                onChoose({
                  kind: "each",
                  selections: [
                    ...each.filter(
                      (s) => s.account !== account && accounts.includes(s.account),
                    ),
                    ...goalActions(list, account, goal),
                  ],
                })
              }
            />
          ))}
        </div>
      )}

      <NextMessage
        list={list}
        reach={list.reach}
        accounts={stop ? [...new Set([...withMail, ...stopsFor])] : shown}
        login={login}
        after={(account, known) => {
          // A request reaches the list once, whichever account names it.
          const act =
            stop
              ? stopsFor.includes(account) && chosen[0]
              : chosen.find((s) => s.account === account);
          if (!act) return null;
          return changesRule(act.method)
            ? nextMailChosen(
                known,
                act.filing?.destination,
                ruleIn(list, account),
                accountOf(account).provider,
                t,
                language,
              )
            : destinationAfter(
                act.method,
                list.name,
                "",
                known.arrives === "unproven",
                t,
              );
        }}
      />

      <Evidence list={list} accounts={shown} login={login} />

      <div className="sub-links">
        {choice && (
          <Action size="compact" onClick={() => onChoose(null)}>
            {t("Undo this choice", "Auswahl zurücknehmen")}
          </Action>
        )}
        {headers
          .filter(({ account }) => scope.has(account))
          .map(({ account, listId, recipient }) => (
            <ListCleanupLink
              key={account}
              account={account}
              listId={listId}
              recipient={recipient}
              login={several ? login(account) : undefined}
              onOpen={onCleanUp}
            />
          ))}
        {aliases.map(({ account, row }) => (
          <Action
            key={row.alias}
            size="compact"
            aria-label={`${t("Show alias", "Alias anzeigen")}: ${row.alias}, ${list.name}`}
            onClick={() =>
              onVisit({
                account: account.id,
                page: "addresses",
                target: row.alias!,
              })
            }
          >
            {t("Show alias", "Alias anzeigen")}
          </Action>
        ))}
        {next && (
          <Action size="compact" className="sub-next" onClick={onNext}>
            <ArrowDown size={14} aria-hidden="true" />
            <Named names={[next.name]}>
              {t(`Next: ${next.name}`, `Weiter: ${next.name}`)}
            </Named>
          </Action>
        )}
      </div>
    </div>
  );
}

function stopLabel(method: StopMethod, t: ReturnType<typeof useCopy>): string {
  return {
    one_click: t("One-click request, simplest", "Mit einem Klick, am einfachsten"),
    local_mail: t("Email", "E-Mail"),
    browser_preparation: t(
      "Get the link and do it myself",
      "Link anzeigen und selbst abmelden",
    ),
    mail_app_preparation: t(
      "Open a draft in my mail app",
      "Entwurf in meiner Mail-App öffnen",
    ),
  }[method];
}

function Pick({
  name,
  checked,
  disabled = false,
  onPick,
  title,
  detail,
}: {
  name: string;
  checked: boolean;
  disabled?: boolean;
  onPick: () => void;
  title: string;
  detail?: string;
}) {
  return (
    <label className="sub-pick">
      <input
        type="radio"
        name={name}
        checked={checked}
        disabled={disabled}
        onChange={onPick}
      />
      <span>
        <strong>{title}</strong>
        {detail && <small>{detail}</small>}
      </span>
    </label>
  );
}

function Option({
  name,
  checked,
  disabled = false,
  onPick,
  children,
}: {
  name: string;
  checked: boolean;
  disabled?: boolean;
  onPick: () => void;
  children: string;
}) {
  return (
    <label className="sub-option">
      <input
        type="radio"
        name={name}
        checked={checked}
        disabled={disabled}
        onChange={onPick}
      />
      <span>{children}</span>
    </label>
  );
}

function EachAccount({
  list,
  account,
  login,
  name,
  goal,
  keep,
  file,
  gap,
  busy,
  onFile,
  onCheckRules,
  onClearKeep,
  onGoal,
}: {
  list: MailingList;
  account: Account;
  login: string;
  name: string;
  /** Nothing when the choice for this account no longer fits. */
  goal: Goal | null;
  /** The saved Keep, when there is one. */
  keep?: string;
  /** Where the user wants the mail, when they chose to file it. */
  file?: FilingChoice;
  /** What the account still needs before Mailroom can change its rules. */
  gap: ReactNode;
  busy: boolean;
  onFile: (choice: FilingChoice) => void;
  onCheckRules: () => void;
  onClearKeep: (account: string, record: string) => void;
  onGoal: (goal: Goal) => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const rule = ruleIn(list, account.id);
  const filing = list.filingIn[account.id];
  const mail = list.rows.filter((r) => r.account === account.id);
  // Why this account offers no filing although it has mail of the list.
  const obstacle = isClosed(rule)
    ? rule?.status === "edited"
      ? "edited"
      : "outcome_unknown"
    : mail.length === 0 || mail.some(({ row }) => row.can_file)
      ? null
      : mail.some(({ row }) => row.relayed)
        ? "relayed"
        : mail.some(({ row }) => row.list_id)
          ? "recipient_unknown"
          : "list_unknown";
  const labels: [Goal, string][] = [
    ["leave", t("Leave as is", "So lassen")],
    [
      "file",
      rule
        ? t("Change the folder", "Ordner ändern")
        : t("File it", "Ablegen"),
    ],
    ["stop_filing", t("Stop filing", "Nicht mehr ablegen")],
    [
      "remove_mute",
      t(
        "Stop the older rule that marks mail read",
        "Ältere Regel beenden, die Mails als gelesen markiert",
      ),
    ],
    ["keep", t("Keep", "Behalten")],
    [
      "retirement_preparation",
      t("Note that I give up this address", "Vormerken, dass ich diese Adresse aufgebe"),
    ],
  ];
  return (
    <fieldset disabled={busy} className="sub-account">
      <legend>{login}</legend>
      <div className="sub-options">
        {labels
          .filter(
            ([value]) =>
              goalOffered(list, account.id, value) &&
              !(value === "keep" && keep),
          )
          .map(([value, label]) => (
            <Option
              key={value}
              name={name}
              checked={goal === value}
              onPick={() => onGoal(value)}
            >
              {label}
            </Option>
          ))}
        {keep && (
          <Action
            size="compact"
            onClick={() => onClearKeep(account.id, keep)}
            aria-label={t(
              `Clear Keep in ${login}`,
              `Behalten in ${login} aufheben`,
            )}
          >
            {t("Clear Keep", "Behalten aufheben")}
          </Action>
        )}
      </div>
      {goal === "file" && file && filing && (
        <FileChoice
          account={account}
          login={login}
          filing={filing}
          chosen={file}
          busy={busy}
          gap={gap}
          onFile={onFile}
          onCheckRules={onCheckRules}
        />
      )}
      {obstacle && filing && (
        <p className="help">
          <Named names={[list.name]}>
            {obstacleSentence(
              { code: obstacle },
              { name: list.name, folder: "" },
              language,
            )}
          </Named>
        </p>
      )}
    </fieldset>
  );
}

/** Why the list is suggested or not, and everything recorded about it. */
function Evidence({
  list,
  accounts,
  login,
}: {
  list: MailingList;
  accounts: string[];
  login: (account: string) => string;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  return (
    <div className="sub-evidence">
      {accounts.map((account) => {
        const { suggestion } = mailIn(list, account);
        if (!suggestion) return null;
        const dates = suggestion.dates.map((day) =>
          formatShortDate(Date.parse(`${day}T12:00`) / 1000, language),
        );
        return (
          <Details
            key={account}
            title={
              accounts.length > 1
                ? t(
                    `Suggestion and delivery dates in ${login(account)}`,
                    `Vorschlag und Ankunftstage in ${login(account)}`,
                  )
                : t("Suggestion and delivery dates", "Vorschlag und Ankunftstage")
            }
          >
            <p>{suggestionSentence(suggestion, language)}</p>
            {dates.length > 0 && <p>{dates.join(" · ")}</p>}
          </Details>
        );
      })}
      {list.records.length > 0 && (
        <Details title={t("History", "Verlauf")}>
          <ul className="sub-history">
            {list.records.map(({ account, record }) => (
              <li key={`${account}:${record.id}`}>
                <div className="sub-name">
                  <strong>{claimName(record.claim, t)}</strong>
                  {record.earlier && (
                    <StatusBadge
                      status="review"
                      tone="subtle"
                      label={t("Earlier record", "Früherer Eintrag")}
                    />
                  )}
                </div>
                <p>
                  {claimSentence(
                    record.claim,
                    {
                      sender: record.sender_key,
                      recipient: addressOf(record),
                    },
                    t,
                  )}
                </p>
                {record.versions && (
                  <p>
                    {versionsSentence(
                      accountNames(record.versions, login).map((account, i) => ({
                        account,
                        claim: record.versions![i].claim,
                      })),
                      t,
                    )}
                  </p>
                )}
                {record.shared && (
                  <p className="help">
                    {sharedRequestSentence(
                      reachOf(
                        record.shared,
                        record.reaches?.other_mailboxes ?? [],
                        login,
                      ),
                      language,
                    )}
                  </p>
                )}
                <p className="help">
                  {[
                    !record.shared && login(account),
                    formatDateTime(record.time, language),
                    methodName(record.method, t),
                    record.http_status && `HTTP ${record.http_status}`,
                    sourceName(record, t),
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </p>
              </li>
            ))}
          </ul>
        </Details>
      )}
    </div>
  );
}
