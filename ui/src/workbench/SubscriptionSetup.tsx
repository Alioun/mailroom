/** Explains what a subscription choice still needs and leads to its setting. */
import { useContext, useEffect, useState } from "react";
import type { ReactNode, RefObject } from "react";
import { ArrowLeft, ArrowRight } from "lucide-react";
import { subscriptionSetup } from "../subscription-setup-api";
import type {
  SetupForwarding,
  SetupState,
  SetupView,
} from "../subscription-setup-api";
import type { SubscriptionRow, UnsubscribeMethod } from "../subscriptions-api";
import type { Account } from "../api";
import { formatShortDate } from "./format";
import {
  Action,
  LanguageContext,
  Notice,
  StatusBadge,
  useCopy,
} from "./components";
import { methodName } from "./subscriptions/labels";

type Copy = ReturnType<typeof useCopy>;

/** One place a subscription leads to: a need in the settings, or an alias. */
export interface SetupVisit {
  account: string;
  page: "settings" | "addresses";
  /** A need, or the address of an alias. */
  target: string;
}

export const providerName = (provider: Account["provider"]) =>
  provider === "gmail" ? "Gmail" : "mailbox.org";

export function setupStateName(state: SetupState, t: Copy): string {
  return {
    ready: t("Ready", "Bereit"),
    not_set_up: t("Not set up", "Nicht eingerichtet"),
    expired: t("Access expired", "Zugang abgelaufen"),
    unavailable: t(
      "Not available from this provider",
      "Bei diesem Anbieter nicht verfügbar",
    ),
    no_vault: t(
      "Not available for this account",
      "Für dieses Konto nicht verfügbar",
    ),
    unknown: t("Unknown", "Unbekannt"),
  }[state];
}
/** Why an account outside the vault offers no setup. */
export function noVaultReason(t: Copy): string {
  return t(
    "This account is not in Mailroom's encrypted vault, for example because it uses the installed macOS setup. Mailroom can only read its mail. To send, sort or change the password here, the account must be in the vault.",
    "Dieses Konto liegt nicht im verschlüsselten Tresor von Mailroom, zum Beispiel weil es die installierte macOS-Einrichtung nutzt. Mailroom kann nur die Mails lesen. Zum Senden, Sortieren oder Ändern des Passworts muss das Konto im Tresor liegen.",
  );
}
export function SetupBadge({ state }: { state: SetupState }) {
  const t = useCopy();
  return (
    <StatusBadge
      status={state}
      tone={
        state === "ready"
          ? "success"
          : state === "expired" || state === "unknown"
            ? "warning"
            : "info"
      }
      label={setupStateName(state, t)}
    />
  );
}

/** The setup of each account, read again whenever `stamp` changes. Without accounts it forgets what it read. */
export function useSubscriptionSetups(ids: string[], stamp: unknown) {
  const [setups, setSetups] = useState<Record<string, SetupView["setup"]>>({});
  const key = ids.join(" ");
  useEffect(() => {
    let live = true;
    if (!key) setSetups({});
    for (const id of key.split(" ").filter(Boolean)) {
      // Without an answer the list stays usable and only the explanation is missing.
      subscriptionSetup(id, { action: "open" }).then(
        ({ setup }) => live && setSetups((prev) => ({ ...prev, [id]: setup })),
        () => undefined,
      );
    }
    return () => {
      live = false;
    };
  }, [key, stamp]);
  return setups;
}

/** Brings the visited setting or alias into view once it is on the page. */
export function useArrival(
  root: RefObject<HTMLElement | null>,
  visit: SetupVisit | null | undefined,
  ready: boolean,
) {
  useEffect(() => {
    if (!visit || !ready) return;
    // The page change focuses the heading in an earlier frame callback.
    const frame = requestAnimationFrame(() => {
      const place = root.current?.querySelector<HTMLElement>(
        `[data-setup-target="${CSS.escape(visit.target)}"]`,
      );
      place?.focus({ preventScroll: true });
      place?.scrollIntoView({ block: "center" });
    });
    return () => cancelAnimationFrame(frame);
  }, [root, visit, ready]);
}

/** One need or alias, with the way back when a subscription led here. */
export function SetupPlace({
  target,
  visit,
  onReturn,
  title,
  state,
  children,
  actions,
}: {
  target: string;
  visit?: SetupVisit | null;
  onReturn?: () => void;
  title: string;
  state?: SetupState;
  children?: ReactNode;
  actions?: ReactNode;
}) {
  const t = useCopy();
  return (
    <div
      className="proposal-card setup-place"
      role="group"
      aria-label={title}
      data-setup-target={target}
      tabIndex={-1}
    >
      <div>
        <div className="setup-title">
          <strong>{title}</strong>
          {state && <SetupBadge state={state} />}
        </div>
        {children}
      </div>
      <div className="actions">
        {actions}
        {visit?.target === target && (
          <Action size="compact" onClick={onReturn}>
            <ArrowLeft size={14} />
            {t("Back to subscriptions", "Zurück zu den Abonnements")}
          </Action>
        )}
      </div>
    </div>
  );
}

function places(forwardsTo: string[], t: Copy) {
  return forwardsTo.length > 0
    ? forwardsTo.join(", ")
    : t("nowhere", "nirgendwohin");
}
/** Where an alias forwards, and where it forwarded before a change. */
export function ForwardingNote({
  forwarding,
}: {
  forwarding: SetupForwarding;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const last = forwarding.records[forwarding.records.length - 1];
  const before = forwarding.records[forwarding.records.length - 2];
  const noticed = formatShortDate(last.noticed_at, language);
  const checked = formatShortDate(last.checked_at, language);
  return (
    <>
      {before && (
        <p className="help">
          {t(
            `Forwarding changed. Mailroom noticed it on ${noticed}. Before: ${places(before.forwards_to, t)}. After: ${places(last.forwards_to, t)}.`,
            `Die Weiterleitung hat sich geändert. Mailroom hat das am ${noticed} bemerkt. Vorher: ${places(before.forwards_to, t)}. Danach: ${places(last.forwards_to, t)}.`,
          )}
        </p>
      )}
      {forwarding.current ? (
        !before && (
          <p className="help">
            {t(
              `Forwards to: ${places(last.forwards_to, t)}. Last check: ${checked}.`,
              `Leitet weiter an: ${places(last.forwards_to, t)}. Zuletzt geprüft: ${checked}.`,
            )}
          </p>
        )
      ) : (
        <p className="help">
          {t(
            `Current forwarding: unknown. On ${checked} it was: ${places(last.forwards_to, t)}.`,
            `Aktuelle Weiterleitung: unbekannt. Stand am ${checked}: ${places(last.forwards_to, t)}.`,
          )}
        </p>
      )}
    </>
  );
}

/** One way to act on a list that an account's setup rules out. */
interface Gap {
  method: UnsubscribeMethod;
  account: Account;
  state: SetupState;
  target: string;
  reason: string;
}
/** The user can still add the filter at a provider that Mailroom cannot reach. */
const fixable = ({ method, state }: Gap) =>
  state !== "no_vault" && (state !== "unavailable" || method === "mute");
/** One account that gets a list, with its setup once Mailroom has read it. */
export interface ListAccount {
  account: Account;
  row: SubscriptionRow;
  setup?: SetupView["setup"];
}
/** The ways to ask a sender that the list lacks because of its accounts' setup.
 * One account is enough to send a request, so each way is named once. */
export function requestGaps(
  places: ListAccount[],
  /** The ways that one request for all accounts offers instead of the rows. */
  shared: UnsubscribeMethod[],
  t: Copy,
): Gap[] {
  const offered = new Set([
    ...places.flatMap(({ row }) => row.methods),
    ...shared,
  ]);
  const others =
    offered.has("browser_preparation") || offered.has("mail_app_preparation")
      ? ` ${t("The other ways still work.", "Die anderen Wege funktionieren weiter.")}`
      : "";
  const found = new Map<UnsubscribeMethod, Gap>();
  const add = (gap: Gap) => {
    const known = found.get(gap.method);
    if (!known || (!fixable(known) && fixable(gap))) found.set(gap.method, gap);
  };
  for (const { account, row, setup } of places) {
    if (!setup) continue;
    const provider = providerName(account.provider);
    const sending = setup.aliases.find(
      (a) => a.address === row.recipient,
    )?.sending;
    if (
      sending &&
      row.needs_sender_proof &&
      offered.has("mail_app_preparation") &&
      !offered.has("local_mail")
    )
      add({
        method: "local_mail",
        account,
        state: sending.state,
        target: row.recipient,
        reason:
          sending.state === "no_vault"
            ? noVaultReason(t)
            : t(
                `Mailroom can send this once a test message from ${row.recipient} has arrived.`,
                `Mailroom kann diese E-Mail senden, sobald eine Testnachricht von ${row.recipient} angekommen ist.`,
              ),
      });
    if (
      row.authentication === "unknown_provider_authserv_id" &&
      setup.needs.one_click.state !== "ready" &&
      !offered.has("one_click")
    )
      add({
        method: "one_click",
        account,
        state: setup.needs.one_click.state,
        target: "one_click",
        reason:
          t(
            `${provider} does not show Mailroom reliably who sent this newsletter.`,
            `${provider} zeigt Mailroom nicht verlässlich, wer diesen Newsletter verschickt hat.`,
          ) + others,
      });
  }
  return [...found.values()];
}
/** What an account still needs before a filing rule sorts its mail. */
export function filingGap(
  account: Account,
  setup: SetupView["setup"] | undefined,
  t: Copy,
): Gap | null {
  const state = setup?.needs.filing.state;
  if (!state || state === "ready") return null;
  const provider = providerName(account.provider);
  return {
    method: "mute",
    account,
    state,
    target: "filing",
    reason:
      state === "no_vault"
        ? noVaultReason(t)
        : state === "unavailable"
          ? t(
              `You set up filters in ${provider} yourself. Mailroom shows you the steps.`,
              `Filter richtest du in ${provider} selbst ein. Mailroom zeigt dir die Schritte.`,
            )
          : t(
              `Mailroom can set up the rule for you once it has access to your rules at ${provider}.`,
              `Mailroom kann die Regel für dich einrichten, sobald es Zugang zu deinen Regeln bei ${provider} hat.`,
            ),
  };
}

/** What a method still needs. It links to the setting unless the account can
 * never use the method. */
export function SetupGap({
  gap,
  list,
  login,
  onVisit,
}: {
  gap: Gap;
  /** Names the list for a screen reader, to tell equal links apart. */
  list: string;
  /** Names the account when the text around the gap does not. */
  login?: string;
  onVisit: (visit: SetupVisit) => void;
}) {
  const t = useCopy();
  const { method, state } = gap;
  const name = [methodName(method, t), login].filter(Boolean).join(", ");
  return (
    <div className="sub-gap">
      <div>
        <p>
          <strong>
            {name}: {setupStateName(state, t)}
          </strong>
        </p>
        <p className="help">{gap.reason}</p>
      </div>
      {fixable(gap) && (
        <Action
          size="compact"
          aria-label={`${t("Open setting", "Einstellung öffnen")}: ${name}, ${list}`}
          onClick={() =>
            onVisit({
              account: gap.account.id,
              page: "settings",
              target: gap.target,
            })
          }
        >
          {t("Open setting", "Einstellung öffnen")}
          <ArrowRight size={14} aria-hidden="true" />
        </Action>
      )}
    </div>
  );
}

/** Above the list: accounts Mailroom can no longer sign in to. */
export function ExpiredAccounts({
  accounts,
  setups,
  login,
  onVisit,
}: {
  accounts: Account[];
  setups: Record<string, SetupView["setup"]>;
  login: (account: string) => string;
  onVisit: (visit: SetupVisit) => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  return accounts
    .filter((a) => setups[a.id]?.needs.mailbox.state === "expired")
    .map((a) => {
      const last = setups[a.id].needs.mailbox.succeeded_at;
      return (
        <Notice key={a.id} tone="warning">
          <span>
            {t(
              `Access to ${login(a.id)} expired. The current state is unknown.`,
              `Der Zugang zu ${login(a.id)} ist abgelaufen. Der aktuelle Stand ist unbekannt.`,
            )}{" "}
            {last &&
              `${t("Last successful check", "Zuletzt erfolgreich geprüft")}: ${formatShortDate(last, language)}.`}
          </span>
          <Action
            size="compact"
            onClick={() =>
              onVisit({ account: a.id, page: "settings", target: "mailbox" })
            }
          >
            {t("Open setting", "Einstellung öffnen")}
            <ArrowRight size={14} />
          </Action>
        </Notice>
      );
    });
}
