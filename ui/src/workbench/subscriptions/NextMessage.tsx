import { useCopy } from "../components";
import { destinationNow } from "../subscription-wording";
import { filed, mailIn } from "./model";
import type { MailingList } from "./model";
import { Named } from "./Named";

/** Where the next message of a list goes in each account, now and after approval. */
export function NextMessage({
  list,
  accounts,
  login,
  after,
}: {
  list: MailingList;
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
            const next = after(account);
            const now = filed(list, account)
              ? "filed"
              : mailIn(list, account).inbox
                ? "inbox"
                : "unknown";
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
