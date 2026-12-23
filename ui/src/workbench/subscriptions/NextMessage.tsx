import { useContext } from "react";
import { LanguageContext, useCopy } from "../components";
import { nextMailNow } from "../filing-wording";
import { outlook } from "./model";
import type { MailingList, Outlook } from "./model";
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
  after: (account: string, known: Outlook) => string | null;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  return (
    <div className="table-scroll">
      <table className="sub-effect stacked">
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
            const known = outlook(list, account, reach);
            const next = known.arrives === "no" ? null : after(account, known);
            return (
              <tr key={account}>
                <th scope="row">{login(account)}</th>
                <td data-label={t("Now", "Jetzt")}>
                  {nextMailNow(known, t, language)}
                </td>
                <td data-label={t("After you approve", "Nach deiner Freigabe")}>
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
