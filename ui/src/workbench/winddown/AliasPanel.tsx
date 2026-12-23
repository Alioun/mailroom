import { useContext, useRef } from "react";
import { ExternalLink } from "lucide-react";
import type { Account } from "../../api";
import { formatNumber, pluralCount } from "../format";
import {
  ForwardingNote,
  SetupPlace,
  providerName,
  useArrival,
  useSubscriptionSetups,
} from "../SubscriptionSetup";
import type { SetupVisit } from "../SubscriptionSetup";
import { Empty, LanguageContext, useCopy } from "../components";

/** The account's aliases: known use, forwarding and the provider's site. */
export function AliasPanel({
  account,
  active,
  refresh,
  visit,
  onReturn,
}: {
  account: Account;
  active: boolean;
  refresh: number;
  visit?: SetupVisit | null;
  onReturn?: () => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const root = useRef<HTMLElement>(null);
  // Settings can change the provider while this panel stays mounted, so it reads
  // the aliases again each time it comes into view.
  const setup = useSubscriptionSetups(
    active ? [account.id] : [],
    visit ?? refresh,
  )[account.id];
  useArrival(root, visit, setup !== undefined);
  const site = {
    gmail: "https://mail.google.com/mail/#settings/accounts",
    mailbox_org: "https://mailbox.org/",
  }[account.provider];
  return (
    <section className="panel" ref={root}>
      <div className="section-heading">
        <div>
          <h2>
            {t("Aliases that receive mail", "Aliasse, die Mails bekommen")}
          </h2>
          <p className="muted">
            {t(
              "Mailroom shows what it found and never changes an alias. Manage it at its provider.",
              "Mailroom zeigt, was es gefunden hat, und ändert keinen Alias. Verwalten kannst du ihn beim Anbieter.",
            )}
          </p>
        </div>
      </div>
      {setup?.aliases.length === 0 && (
        <Empty
          headingLevel={3}
          title={t("No aliases found", "Keine Aliasse gefunden")}
        />
      )}
      {setup !== undefined && setup.aliases.length > 0 && (
        <div className="row-list">
          {setup.aliases.map((alias) => (
            <SetupPlace
              key={alias.address}
              target={alias.address}
              visit={visit}
              onReturn={onReturn}
              title={alias.address}
              actions={
                <a
                  className="button compact"
                  href={
                    alias.relayed
                      ? "https://app.simplelogin.io/dashboard/"
                      : site
                  }
                  target="_blank"
                  rel="noreferrer"
                  aria-label={`${t("Open", "Öffnen")}: ${alias.relayed ? "SimpleLogin" : providerName(account.provider)}, ${alias.address}`}
                >
                  <ExternalLink size={14} />
                  {alias.relayed
                    ? "SimpleLogin"
                    : providerName(account.provider)}
                </a>
              }
            >
              <p className="help">
                {alias.messages === 0
                  ? t("No mail found.", "Keine Mails gefunden.")
                  : `${pluralCount(alias.messages, language, "message", "messages", "Mail", "Mails")}: ${alias.senders
                      .map(
                        (s) =>
                          `${s.sender} (${formatNumber(s.messages, language)})`,
                      )
                      .join(", ")}`}
              </p>
              {alias.forwarding && (
                <ForwardingNote forwarding={alias.forwarding} />
              )}
            </SetupPlace>
          ))}
        </div>
      )}
    </section>
  );
}
