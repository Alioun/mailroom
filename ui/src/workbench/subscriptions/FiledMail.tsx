import { useContext, useEffect, useState } from "react";
import type { Account } from "../../api";
import { listMessages } from "../../backlog-api";
import type { ListMatches } from "../../backlog-api";
import type { FilingRule } from "../../subscriptions-api";
import { identifier } from "../backlog/ListCleanupLink";
import {
  MessageTable,
  deliveredOf,
  subjectOf,
} from "../backlog/MessageTable";
import { Action, Busy, LanguageContext, Notice, useCopy } from "../components";
import { formatShortDate, pluralCount } from "../format";
import { localizedError } from "../status-labels";

const PAGE = 10;

/** Finds the list's mail in the folder that its rule files into, as the last scan
 * saw it. It uses the same search as the inbox cleanup and changes nothing. */
export function FiledMail({
  account,
  rule,
  folder,
  about,
}: {
  account: Account;
  rule: FilingRule;
  folder: string;
  /** Adds the list and the account to a label, for a screen reader. */
  about: (label: string) => string;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const [open, setOpen] = useState(false);
  const [found, setFound] = useState<ListMatches | null>(null);
  const [error, setError] = useState("");
  const [shown, setShown] = useState(PAGE);

  // The page replaces `rule` whenever it loads again, such as after a scan.
  useEffect(() => {
    if (!open) return;
    let current = true;
    const scope = {
      list_id: identifier(rule.list_id),
      recipient: rule.recipient,
    };
    listMessages(account.id, scope, folder).then(
      (next) => {
        if (!current) return;
        setFound(next);
        setError("");
      },
      (err) => {
        if (!current) return;
        setFound(null);
        setError(
          localizedError(
            err,
            t,
            t(
              "The mail in this folder could not be loaded. Try again.",
              "Die Mails in diesem Ordner konnten nicht geladen werden. Versuche es noch einmal.",
            ),
          ),
        );
      },
    );
    return () => {
      current = false;
    };
  }, [open, account.id, rule, folder, t]);

  const label = open
    ? t(`Hide mail in ${folder}`, `Mails in ${folder} ausblenden`)
    : t(`Show mail in ${folder}`, `Mails in ${folder} anzeigen`);
  const messages = found?.messages ?? [];
  return (
    <div className="filed-mail">
      <Action
        size="compact"
        aria-expanded={open}
        aria-label={about(label)}
        onClick={() => {
          setOpen(!open);
          setShown(PAGE);
        }}
      >
        {label}
      </Action>
      {open && error && <Notice error>{error}</Notice>}
      {open && !error && !found && (
        <Busy>{t("Loading messages…", "Nachrichten werden geladen…")}</Busy>
      )}
      {open && found && (
        <>
          <p className="help">
            {messages.length === 0
              ? t(
                  `No mail of this list to ${found.scope.recipient} in this folder.`,
                  `Keine Mails dieser Liste an ${found.scope.recipient} in diesem Ordner.`,
                )
              : t(
                  `${pluralCount(messages.length, language, "message", "messages", "Mail", "Mails")} of this list to ${found.scope.recipient}.`,
                  `${pluralCount(messages.length, language, "message", "messages", "Mail", "Mails")} dieser Liste an ${found.scope.recipient}.`,
                )}{" "}
            {found.scanned_at !== null &&
              `${t("Last scan:", "Letzte Erfassung:")} ${formatShortDate(found.scanned_at, language)}.`}
          </p>
          {messages.length > 0 && (
            <MessageTable
              column={t("Delivered", "Zugestellt")}
              rows={messages.slice(0, shown).map((m) => ({
                key: m.uid,
                subject: subjectOf(m, t),
                detail: [
                  m.sender,
                  m.read_known &&
                    (m.read ? t("read", "gelesen") : t("unread", "ungelesen")),
                ]
                  .filter(Boolean)
                  .join(" · "),
                value: deliveredOf(m, language, t),
              }))}
            />
          )}
          {messages.length > shown && (
            <Action
              size="compact"
              aria-label={about(t("Show more mail", "Mehr Mails anzeigen"))}
              onClick={() => setShown(shown + PAGE)}
            >
              {t("Show more", "Mehr anzeigen")}
            </Action>
          )}
        </>
      )}
    </div>
  );
}
