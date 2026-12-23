import { useContext } from "react";
import type { ReadSkip, ReadSummary } from "../../backlog-api";
import { formatNumber } from "../format";
import { readSkipLabel } from "../status-labels";
import { LanguageContext, useCopy } from "../components";

/** Whether an Undo of the read state can still start. */
export function readUndoOpen(read: ReadSummary | undefined): boolean {
  return read !== undefined && read.undoable > 0 && !read.undo;
}

/** What became of the read state in one run. */
export function ReadStateLines({ read }: { read: ReadSummary | undefined }) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  if (!read) return null;
  const lost = t(
    "Answer lost, read state unknown",
    "Antwort verloren, Lesestatus unbekannt",
  );
  const lines: [string, number][] = [
    [t("Marked as read", "Als gelesen markiert"), read.marked],
    [t("Already read", "Bereits gelesen"), read.already_read],
    [
      t(
        "Not marked because it changed or moved",
        "Wegen Änderung oder Verschiebung nicht markiert",
      ),
      read.changed,
    ],
    [
      t("Not marked by the server", "Vom Server nicht markiert"),
      read.unapplied,
    ],
    [
      t(
        "Nothing proves that the run marked it",
        "Nichts belegt, dass der Lauf sie markiert hat",
      ),
      read.unproven,
    ],
    [t("Not marked as read", "Nicht als gelesen markiert"), read.pending],
    [lost, read.uncertain],
  ];
  if (read.undo_possible && !read.undo) {
    lines.push([
      t(
        "Undo leaves it read, because it may have changed right after the run marked it",
        "Bleibt bei einer Rücknahme gelesen, weil sie sich gleich nach dem Markieren geändert haben kann",
      ),
      read.marked - read.undoable,
    ]);
  }
  if (read.undo) {
    const { restored, skipped, pending, uncertain } = read.undo;
    lines.push(
      [t("Unread again", "Wieder ungelesen"), restored],
      [t("Not yet unread again", "Noch nicht wieder ungelesen"), pending],
      [lost, uncertain],
      ...Object.entries(skipped).map(([reason, count]): [string, number] => [
        `${t("Skipped", "Übersprungen")}. ${readSkipLabel(reason as ReadSkip, t)}`,
        count,
      ]),
    );
  }
  return (
    <>
      {lines
        .filter(([, count]) => count > 0)
        .map(([label, count]) => (
          <small key={label} className="muted">
            {label}: {formatNumber(count, language)}
          </small>
        ))}
      {!read.undo_possible && read.marked > 0 && (
        <small className="muted">
          {t(
            "The read state cannot be undone",
            "Der Lesestatus lässt sich nicht zurücknehmen",
          )}
        </small>
      )}
    </>
  );
}
