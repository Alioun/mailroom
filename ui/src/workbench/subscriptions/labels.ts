import type {
  ActionMethod,
  SubscriptionRecord,
} from "../../subscriptions-api";
import type { CopyFn } from "../status-labels";
import type { SharedReach } from "../subscription-wording";
import type { Group } from "./model";

export function methodName(method: ActionMethod, t: CopyFn): string {
  return {
    one_click: t("One-click request", "Anfrage mit einem Klick"),
    local_mail: t("Request by email", "Anfrage per E-Mail"),
    mail_app_preparation: t("Draft in the mail app", "Entwurf in der Mail-App"),
    browser_preparation: t("Unsubscribe link", "Abmeldelink"),
    retirement_preparation: t("Note to give up the address", "Vormerkung, die Adresse aufzugeben"),
    mute: t("Filing rule", "Regel zum Ablegen"),
    remove_mute: t("Filing rule removed", "Regel entfernt"),
    keep: t("Keep", "Behalten"),
    file: t("File new mail", "Neue Mails ablegen"),
    stop_filing: t("Stop filing", "Nicht mehr ablegen"),
  }[method];
}

/** Names accounts as the page does. A removed one keeps the login it had. */
export const accountNames = (
  accounts: { account: string; login: string }[],
  login: (account: string) => string,
) =>
  accounts.map(({ account, login: saved }) => {
    const known = login(account);
    return known === account ? saved : known;
  });
/** Everyone that one request for a shared address reaches. */
export const reachOf = (
  shared: { alias: string; accounts: { account: string; login: string }[] },
  others: string[],
  login: (account: string) => string,
): SharedReach => ({
  alias: shared.alias,
  accounts: accountNames(shared.accounts, login),
  others,
});

/** Who made the newest observation about a record. */
export function sourceName(record: SubscriptionRecord, t: CopyFn): string {
  const source = record.events.at(-1)?.source;
  if (!source) return t("Source unknown", "Quelle unbekannt");
  return {
    mailroom: t("Noted by Mailroom", "Von Mailroom festgehalten"),
    provider: t("Reported by your mail server", "Von deinem Mailserver gemeldet"),
    list_operator: t("Reported by the sender", "Vom Absender gemeldet"),
    user: t("Noted by you", "Von dir vermerkt"),
  }[source];
}

export function groupName(group: Group, t: CopyFn): string {
  return {
    attention: t("Needs attention", "Braucht dich"),
    choices: t("Your choices", "Deine Auswahl"),
    review: t("Worth reviewing", "Lohnt einen Blick"),
    progress: t("In progress or done", "In Arbeit oder erledigt"),
    rest: t("Everything else", "Alles andere"),
  }[group];
}
