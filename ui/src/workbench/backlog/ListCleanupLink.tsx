import { Inbox } from "lucide-react";
import type { ListScope } from "../../backlog-api";
import { Action, useCopy } from "../components";

/** The identifier in a `List-Id` header, without the name shown before it, or
 * nothing when the header names several lists. */
export function identifier(header: string): string {
  // Quoted text is part of a name, never an identifier.
  const plain = header.replace(/"(?:\\.|[^"\\])*"/g, "quoted name");
  if (/["<>]/.test(plain)) {
    // Text after the identifier can name another list, and so can text before
    // a comma that no name follows or that looks like an identifier itself.
    const found = [...plain.matchAll(/<([^<>]*)>/g)];
    const before = plain.slice(0, found[0]?.index).split(",");
    const name = before.pop()?.trim();
    const alone =
      found.length === 1 &&
      !plain.includes('"') &&
      plain.trim().endsWith(found[0][0]) &&
      !before.some((text) => !name || /^\S*\.\S*$/.test(text.trim()));
    return alone ? found[0][1].trim() : "";
  }
  return header.includes(",") ? "" : header.trim();
}

/** Opens Backlog for one list at one address, when the message names both. */
export function ListCleanupLink({
  account,
  listId,
  recipient,
  login,
  onOpen,
}: {
  account: string;
  listId: string | null;
  recipient: string;
  /** Names the account when the page offers the list in several. */
  login?: string;
  onOpen: (accountId: string, scope: ListScope) => void;
}) {
  const t = useCopy();
  const list = identifier(listId ?? "");
  if (!list || !recipient) return null;
  const where = login ? ` (${login})` : "";
  return (
    <Action
      size="compact"
      aria-label={t(
        `Clean up inbox: ${list} at ${recipient}${where}`,
        `Posteingang aufräumen: ${list} an ${recipient}${where}`,
      )}
      onClick={() => onOpen(account, { list_id: list, recipient })}
    >
      <Inbox size={14} />
      {t("Clean up inbox", "Posteingang aufräumen")}
      {login && `, ${login}`}
    </Action>
  );
}
