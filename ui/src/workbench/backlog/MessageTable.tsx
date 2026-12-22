import { formatShortDate } from "../format";
import type { Language } from "../components";
import type { CopyFn } from "../status-labels";
import { useCopy } from "../components";

export function subjectOf(m: { subject: string } | undefined, t: CopyFn) {
  return m?.subject || t("No subject", "Kein Betreff");
}
export function deliveredOf(
  m: { delivered: number | null },
  language: Language,
  t: CopyFn,
) {
  return m.delivered === null
    ? t("Unknown date", "Unbekanntes Datum")
    : formatShortDate(m.delivered, language);
}

export function MessageTable({
  column,
  rows,
}: {
  column: string;
  rows: { key: number; subject: string; detail: string; value: string }[];
}) {
  const t = useCopy();
  return (
    <div className="table-scroll list-cleanup-table" tabIndex={0}>
      <table>
        <thead>
          <tr>
            <th scope="col">{t("Message", "Nachricht")}</th>
            <th scope="col">{column}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.key}>
              <td>
                {row.subject}
                <small className="muted">{row.detail}</small>
              </td>
              <td>{row.value}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
