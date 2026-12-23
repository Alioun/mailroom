import { useCopy } from "../components";
import { destinationNow } from "../subscription-wording";
import { filed, forwardingUnknown, mailIn, recipients } from "./model";
import type { MailingList } from "./model";
import { Named } from "./Named";

/** Where the next message of a list goes in each account, now and after approval. */
export function NextMessage({
  list,
  reach,
  accounts,
  login,
  after,
}: {
  list: MailingList;
  /** Who gets the mail now, as far as a current check proves it. */
  reach: MailingList["reach"];
  accounts: string[];
  login: (account: string) => string;
  /** Nothing when the approval changes nothing in the account. */
  after: (account: string) => string | null;
}) {
  const t = useCopy();
  return (
    <div className="table-scroll">
      <table className="sub-effect">
        <caption>
          {t("Where the next message goes", "Wohin die nächste Mail geht")}
        </caption>
        <thead>
          <tr>
            <th scope="col">{t("Account", "Konto")}</th>
            <th scope="col">{t("Now", "Jetzt")}</th>
            <th scope="col">{t("After you approve", "Nach deiner Freigabe")}</th>
          </tr>
        </thead>
        <tbody>
          {accounts.map((account) => {
            // Mail from before the address moved says nothing about the next message.
            const now = !recipients(reach, accounts).includes(account)
              ? "gone"
              : filed(list, account)
                ? "filed"
                : !mailIn(list, account).inbox
                  ? "unknown"
                  : forwardingUnknown(reach, list)
                    ? "earlier"
                    : "inbox";
            const next = now === "gone" ? null : after(account);
            return (
              <tr key={account}>
                <th scope="row">{login(account)}</th>
                <td>{destinationNow(now, t)}</td>
                <td>
                  {next ? (
                    <strong>
                      <Named names={[list.name]}>{next}</Named>
                    </strong>
                  ) : (
                    <span className="muted">
                      {t("No change", "Keine Änderung")}
                    </span>
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
