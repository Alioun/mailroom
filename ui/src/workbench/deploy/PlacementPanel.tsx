import { useContext, useState } from "react";
import type { AccountView } from "../../api";
import {
  Empty,
  LanguageContext,
  Stat,
  StatusBadge,
  useCopy,
  Pagination,
} from "../components";
import { formatNumber } from "../format";

export function PlacementPanel({ view }: { view: AccountView | null }) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const [page, setPage] = useState(0);
  if (!view) {
    return (
      <Empty
        title={t(
          "No saved census yet",
          "Noch keine gespeicherte Erfassung",
        )}
      />
    );
  }
  const landing = view.landing;
  if (landing.kind !== "compared") {
    return (
      <Empty
        title={t(
          "No recorded deployment to compare",
          "Keine gespeicherte Bereitstellung zum Vergleichen",
        )}
      >
        {t(
          "Once you publish rules to mailbox.org and run a fresh mailbox scan, Mailroom compares observed folders against your published rules here.",
          "Sobald du Regeln bei mailbox.org veröffentlichst und das Postfach erneut erfasst, vergleicht Mailroom hier die tatsächlichen Ordner mit deinen veröffentlichten Regeln.",
        )}
      </Empty>
    );
  }
  const perPage = 50;
  const rows = landing.rows;
  const slice = rows.slice(page * perPage, (page + 1) * perPage);
  return (
    <div className="page-stack">
      <section className="panel">
        <div className="section-heading">
          <div>
            <h2>
              {t("Placement comparison", "Ablagevergleich")}{" "}
              <span className="count">
                {formatNumber(rows.length, language)}
              </span>
            </h2>
            <p className="muted">
              {t(
                "Compares observed folders in your saved census with the last recorded deployment. Old mail and manual moves are included. Matching folders do not prove initial delivery.",
                "Vergleicht die beobachteten Ordner deiner gespeicherten Erfassung mit der letzten Bereitstellung. Alte Mails und manuelle Verschiebungen sind enthalten. Übereinstimmende Ordner beweisen keine Erstzustellung.",
              )}
            </p>
          </div>
        </div>
        <div className="stats compact">
          <Stat
            label={t("Matched", "Übereinstimmend")}
            value={formatNumber(landing.counts.matches, language)}
          />
          <Stat
            label={t("Elsewhere", "Woanders")}
            value={formatNumber(landing.counts.elsewhere, language)}
          />
          <Stat
            label={t("Additional folders", "Zusätzliche Ordner")}
            value={formatNumber(landing.counts.additional_folders, language)}
          />
          <Stat
            label={t("Uncheckable", "Nicht prüfbar")}
            value={formatNumber(landing.counts.uncheckable, language)}
          />
        </div>
        <div className="table-scroll" tabIndex={0}>
          <table className="stacked">
            <thead>
              <tr>
                <th scope="col">{t("From", "Absender")}</th>
                <th scope="col">{t("Subject", "Betreff")}</th>
                <th scope="col">{t("Predicted", "Erwartet")}</th>
                <th scope="col">{t("Observed", "Beobachtet")}</th>
                <th scope="col">{t("Status", "Status")}</th>
              </tr>
            </thead>
            <tbody>
              {slice.map((row) => {
                const predicted =
                  row.prediction.kind === "folder"
                    ? row.prediction.destination.kind === "inbox"
                      ? "INBOX"
                      : row.prediction.destination.name
                    : "—";
                const status =
                  row.prediction.kind === "folder"
                    ? row.prediction.comparison
                    : row.prediction.reason;
                return (
                  <tr key={row.id}>
                    <td>{row.from}</td>
                    <td data-label={t("Subject", "Betreff")}>{row.subject}</td>
                    <td data-label={t("Predicted", "Erwartet")}>{predicted}</td>
                    <td data-label={t("Observed", "Beobachtet")}>
                      {row.observed.join(", ") || "—"}
                    </td>
                    <td data-label={t("Status", "Status")}>
                      <StatusBadge status={status} />
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
        <Pagination
          page={page}
          perPage={perPage}
          total={rows.length}
          onPage={setPage}
        />
      </section>
    </div>
  );
}
