/** Explains what a subscription choice still needs and leads to its setting. */
import { useContext, useEffect, useState } from "react";
import type { ReactNode, RefObject } from "react";
import { ArrowLeft, ArrowRight } from "lucide-react";
import { subscriptionSetup } from "../subscription-setup-api";
import type {
  SetupAlias,
  SetupForwarding,
  SetupState,
  SetupView,
} from "../subscription-setup-api";
import type {
  SubscriptionReviewView,
  UnsubscribeMethod,
} from "../subscriptions-api";
import type { Account } from "../api";
import { formatShortDate } from "./format";
import {
  Action,
  Details,
  LanguageContext,
  Notice,
  StatusBadge,
  useCopy,
} from "./components";

type Copy = ReturnType<typeof useCopy>;
type Row = SubscriptionReviewView["accounts"][number]["report"]["rows"][number];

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
        <strong>{title}</strong> {state && <SetupBadge state={state} />}
        {children}
      </div>
      <div className="actions">
        {actions}
        {visit?.target === target && (
          <Action size="compact" onClick={onReturn}>
            <ArrowLeft size={13} />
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

interface Gap {
  method: UnsubscribeMethod;
  state: SetupState;
  target: string;
  reason: string;
}
/** The choices this subscription lacks because the account is not set up for them. */
function gaps(
  row: Row,
  chosen: UnsubscribeMethod | undefined,
  setup: SetupView["setup"],
  account: Account,
  t: Copy,
): Gap[] {
  const found: Gap[] = [];
  const provider = providerName(account.provider);
  const sending = setup.aliases.find(
    (a) => a.address === row.recipient,
  )?.sending;
  if (
    sending &&
    row.needs_sender_proof &&
    row.methods.includes("mail_app_preparation")
  )
    found.push({
      method: "local_mail",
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
  if (row.authentication === "unknown_provider_authserv_id")
    found.push({
      method: "one_click",
      state: setup.needs.one_click.state,
      target: "one_click",
      reason: t(
        `${provider} does not show Mailroom reliably who sent this newsletter. The choices in the list above still work.`,
        `${provider} zeigt Mailroom nicht verlässlich, wer diesen Newsletter verschickt hat. Die Methoden in der Liste oben funktionieren weiter.`,
      ),
    });
  if (chosen === "mute" && setup.needs.filing.state !== "ready")
    found.push({
      method: "mute",
      state: setup.needs.filing.state,
      target: "filing",
      reason:
        setup.needs.filing.state === "no_vault"
          ? noVaultReason(t)
          : setup.needs.filing.state === "unavailable"
            ? t(
                `This is a guided setup. Mailroom saves the rule, and you add the filter in ${provider} yourself.`,
                `Hier hilft dir eine Anleitung. Mailroom speichert die Regel, und du legst den Filter in ${provider} selbst an.`,
              )
            : t(
                `Mailroom saves the rule. New mail is sorted once your rules run on ${provider}.`,
                `Mailroom speichert die Regel. Neue Mails werden sortiert, sobald deine Regeln bei ${provider} laufen.`,
              ),
    });
  return found;
}

/** Below a subscription's choices: what is missing, and forwarding that changed. */
export function SetupGap({
  row,
  chosen,
  setup,
  account,
  methodLabel,
  onVisit,
}: {
  row: Row;
  chosen?: UnsubscribeMethod;
  setup?: SetupView["setup"];
  account?: Account;
  methodLabel: (method: UnsubscribeMethod) => string;
  onVisit: (visit: SetupVisit) => void;
}) {
  const t = useCopy();
  if (!setup || !account) return null;
  const missing = gaps(row, chosen, setup, account, t);
  const forwarding = setup.aliases.find(
    (a: SetupAlias) => a.address === row.alias,
  )?.forwarding;
  return (
    <>
      {missing.length > 0 && (
        <Details
          title={missing
            .map((g) => `${methodLabel(g.method)}: ${setupStateName(g.state, t)}`)
            .join(" · ")}
        >
          {missing.map((g) => (
            <div key={g.method}>
              <p className="help">{g.reason}</p>
              {g.state !== "no_vault" && (
                <Action
                  size="compact"
                  aria-label={`${t("Open setting", "Einstellung öffnen")}: ${methodLabel(g.method)}, ${row.sender}`}
                  onClick={() =>
                    onVisit({
                      account: account.id,
                      page: "settings",
                      target: g.target,
                    })
                  }
                >
                  {t("Open setting", "Einstellung öffnen")}
                  <ArrowRight size={13} />
                </Action>
              )}
            </div>
          ))}
        </Details>
      )}
      {forwarding?.changed && <ForwardingNote forwarding={forwarding} />}
    </>
  );
}

/** Above the list: accounts Mailroom can no longer sign in to. */
export function ExpiredAccounts({
  accounts,
  setups,
  onVisit,
}: {
  accounts: Account[];
  setups: Record<string, SetupView["setup"]>;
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
              `Access to ${a.login} expired. The current state is unknown.`,
              `Der Zugang zu ${a.login} ist abgelaufen. Der aktuelle Stand ist unbekannt.`,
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
            <ArrowRight size={13} />
          </Action>
        </Notice>
      );
    });
}
