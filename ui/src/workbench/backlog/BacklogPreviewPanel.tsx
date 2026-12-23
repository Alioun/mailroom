import { useContext } from "react";
import {
  Archive,
  ArrowRight,
  FolderSync,
  Play,
  RefreshCw,
  ShieldAlert,
} from "lucide-react";
import type {
  BacklogOptions,
  BacklogPreview,
  GmailPreview,
} from "../../backlog-api";
import type { LabelPreview } from "../../folder-provisioning-api";
import { formatNumber } from "../format";
import { backlogExclusionLabel } from "../status-labels";
import {
  Action,
  Busy,
  CheckField,
  Choice,
  LanguageContext,
  Notice,
  Stat,
  useCopy,
} from "../components";
import type { BacklogWorkflowState } from "./useBacklogWorkflow";

type FilingPlan = BacklogPreview["plan"];

export function BacklogPreviewPanel({
  isGmail,
  workflow,
  activePlan,
  gmailPreview,
  scope,
  protectFlagged,
  archiveUnmatched,
  needsRulesFirst,
  hasRunningRun,
  busy,
  liveWrites,
  syntheticOnly,
  groupFilter,
  confirmed,
  labelPreview,
  labelConfirmed,
  onScopeChange,
  onProtectFlaggedChange,
  onArchiveUnmatchedChange,
  onGroupFilterChange,
  onConfirmedChange,
  onLabelConfirmedChange,
  onCancelLabelPreview,
  onGoRules,
  onRefresh,
  onPreview,
  onConfirm,
  onClearPreviews,
  onPreviewMissingLabels,
  onConfirmMissingLabels,
  onOpenWriteMode,
}: {
  isGmail: boolean;
  workflow: BacklogWorkflowState;
  activePlan: FilingPlan | null;
  gmailPreview: GmailPreview | null;
  scope: BacklogOptions["scope"];
  protectFlagged: boolean;
  archiveUnmatched: boolean;
  needsRulesFirst: boolean;
  hasRunningRun: boolean;
  busy: boolean;
  liveWrites: boolean;
  syntheticOnly: boolean;
  groupFilter: string;
  confirmed: boolean;
  labelPreview: LabelPreview | null;
  labelConfirmed: boolean;
  onScopeChange: (value: BacklogOptions["scope"]) => void;
  onProtectFlaggedChange: (value: boolean) => void;
  onArchiveUnmatchedChange: (value: boolean) => void;
  onGroupFilterChange: (value: string) => void;
  onConfirmedChange: (value: boolean) => void;
  onLabelConfirmedChange: (value: boolean) => void;
  onCancelLabelPreview: () => void;
  onGoRules?: () => void;
  onRefresh: () => void;
  onPreview: () => void;
  onConfirm: () => void;
  onClearPreviews: () => void;
  onPreviewMissingLabels: () => void;
  onConfirmMissingLabels: () => void;
  onOpenWriteMode: () => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);

  const excludedEntries = activePlan
    ? Object.entries(activePlan.excluded).filter(([, n]) => n > 0)
    : [];

  return (
    <section className="panel">
      <div className="section-heading">
        <div>
          <h2>
            {isGmail
              ? t("Sort existing Gmail backlog", "Gmail-Bestand sortieren")
              : t(
                  "Sort existing mailbox.org backlog",
                  "mailbox.org-Bestand sortieren",
                )}
          </h2>
          <p className="muted">
            {t(
              "Preview every planned move before anything changes. Flagged mail stays protected, every run is reversible, and Sent, Drafts, Spam, and Trash are never touched.",
              "Prüfe jede geplante Änderung vorab. Markierte Nachrichten bleiben geschützt, jeder Lauf ist umkehrbar, und Gesendet, Entwürfe, Spam sowie Papierkorb bleiben unberührt.",
            )}
          </p>
        </div>
        <Action onClick={onRefresh} disabled={busy}>
          <RefreshCw size={15} />
          {t("Refresh", "Aktualisieren")}
        </Action>
      </div>
      {needsRulesFirst && (
        <Notice tone="info">
          <span>
            {t(
              "Create local rules first to sort existing mail by rules, or switch Mode to archive unmatched mail.",
              "Erstelle zuerst lokale Regeln, um vorhandene Mails nach Regeln zu sortieren, oder wechsle den Modus auf Archivieren.",
            )}
          </span>
          {onGoRules && (
            <Action size="compact" onClick={onGoRules}>
              {t("Create local rules", "Lokale Regeln anlegen")}
              <ArrowRight size={14} />
            </Action>
          )}
        </Notice>
      )}
      <div className="toolbar">
        <Choice
          label={t("Mode", "Modus")}
          fieldLabel={t("Mode", "Modus")}
          value={archiveUnmatched ? "archive_unmatched" : "sort"}
          onChange={(value) => {
            onArchiveUnmatchedChange(value === "archive_unmatched");
            onClearPreviews();
          }}
          options={[
            {
              value: "sort",
              label: t(
                "Sort matched mail by rules",
                "Zugeordnete Mails nach Regeln sortieren",
              ),
            },
            {
              value: "archive_unmatched",
              label: t(
                "Archive unmatched mail (>12 months) into Archive/<year>",
                "Nicht zugeordnete Mails (>12 Monate) in Archive/<Jahr>",
              ),
            },
          ]}
        />
        <Choice
          label={t("Scope", "Bereich")}
          fieldLabel={t("Scope", "Bereich")}
          value={scope}
          onChange={(value) => {
            if (
              value === "inbox_unfiled" ||
              value === "inbox" ||
              value === "every_folder"
            ) {
              onScopeChange(value);
              onClearPreviews();
            }
          }}
          options={[
            {
              value: "inbox_unfiled",
              label: t("Inbox + unfiled mail", "Posteingang + unsortiert"),
            },
            {
              value: "inbox",
              label: t("Inbox only", "Nur Posteingang"),
            },
            {
              value: "every_folder",
              label: t(
                "Every folder (advanced)",
                "Alle Ordner (erweitert)",
              ),
            },
          ]}
        />
        <CheckField
          checked={protectFlagged}
          onChange={(next) => {
            onProtectFlaggedChange(next);
            onClearPreviews();
          }}
        >
          {t(
            "Keep flagged/starred messages",
            "Markierte Nachrichten schützen",
          )}
        </CheckField>
        <Action
          primary
          onClick={onPreview}
          disabled={
            busy ||
            hasRunningRun ||
            needsRulesFirst ||
            workflow.kind === "loading"
          }
        >
          {busy ? (
            <Busy>{t("Computing preview…", "Vorschau wird berechnet…")}</Busy>
          ) : (
            <>
              {archiveUnmatched ? (
                <Archive size={15} />
              ) : (
                <FolderSync size={15} />
              )}
              {archiveUnmatched
                ? t("Preview archive", "Archivierung prüfen")
                : t("Preview backlog sort", "Bestandssortierung prüfen")}
            </>
          )}
        </Action>
      </div>

      {gmailPreview && gmailPreview.missing_labels.length > 0 && (
        <Notice tone="warning">
          <div>
            <strong>
              {t(
                "Some target Gmail labels do not exist yet:",
                "Einige Ziel-Labels existieren in Gmail noch nicht:",
              )}
            </strong>
            <ul className="evidence-list">
              {gmailPreview.missing_labels.map((m) => (
                <li key={m.name}>
                  <code>{m.name}</code> ({formatNumber(m.messages, language)}{" "}
                  {t("messages", "Nachrichten")})
                  {m.blocked ? `: ${m.blocked}` : ""}
                </li>
              ))}
            </ul>
          </div>
          <Action
            size="compact"
            onClick={onPreviewMissingLabels}
            disabled={busy}
          >
            {t("Preview missing labels", "Fehlende Labels prüfen")}
          </Action>
        </Notice>
      )}

      {labelPreview && (
        <div className="subpanel">
          <h3>
            {t(
              "Create missing Gmail labels",
              "Fehlende Gmail-Labels anlegen",
            )}
          </h3>
          <ul className="evidence-list">
            {labelPreview.operation.plan.entries.map((entry) => (
              <li key={entry.name.wire}>
                <code>{entry.name.decoded}</code>
              </li>
            ))}
          </ul>
          <CheckField checked={labelConfirmed} onChange={onLabelConfirmedChange}>
            {t(
              "Create these exact Gmail labels on my account.",
              "Diese genauen Gmail-Labels in meinem Konto anlegen.",
            )}
          </CheckField>
          <div className="actions">
            <Action onClick={onCancelLabelPreview} disabled={busy}>
              {t("Cancel", "Abbrechen")}
            </Action>
            {!liveWrites ? (
              <Action tone="warning" onClick={onOpenWriteMode}>
                <ShieldAlert size={15} />
                {t(
                  "Enable live writes to create",
                  "Live-Schreibzugriff aktivieren",
                )}
              </Action>
            ) : (
              <Action
                primary
                disabled={!labelConfirmed || busy}
                onClick={onConfirmMissingLabels}
              >
                {t("Create labels", "Labels anlegen")}
              </Action>
            )}
          </div>
        </div>
      )}

      {activePlan && (
        <div className="subpanel">
          <h3>
            {t("Backlog sort preview", "Vorschau der Bestandssortierung")}
          </h3>
          <div className="stats compact">
            <Stat
              label={t("Planned moves/labels", "Geplante Änderungen")}
              value={formatNumber(activePlan.changes.length, language)}
            />
            <Stat
              label={t("Unmatched (stay)", "Nicht zugeordnet")}
              value={formatNumber(activePlan.unmatched, language)}
            />
            <Stat
              label={t("Held for review", "Zur Prüfung behalten")}
              value={formatNumber(activePlan.review, language)}
            />
            <Stat
              label={t("Destinations", "Zielordner")}
              value={formatNumber(Object.keys(activePlan.groups).length, language)}
            />
          </div>
          {(excludedEntries.length > 0 ||
            activePlan.stopped_folders.length > 0) && (
            <p className="help">
              {excludedEntries.length > 0 && (
                <>
                  {t("Held back / excluded", "Ausgenommen")}:{" "}
                  {excludedEntries
                    .map(
                      ([k, v]) =>
                        `${backlogExclusionLabel(k, t)} (${formatNumber(v, language)})`,
                    )
                    .join(", ")}
                  .{" "}
                </>
              )}
              {activePlan.stopped_folders.length > 0 && (
                <>
                  {t("Stopped folders skipped", "Übersprungene Ordner")}:{" "}
                  {activePlan.stopped_folders.join(", ")}.
                </>
              )}
            </p>
          )}
          {Object.keys(activePlan.groups).length > 1 && (
            <div className="toolbar">
              <input
                type="search"
                aria-label={t(
                  "Filter destinations or top senders",
                  "Ziele oder häufigste Absender filtern",
                )}
                placeholder={t(
                  "Filter destinations or senders…",
                  "Ziele oder Absender filtern…",
                )}
                value={groupFilter}
                onChange={(e) => onGroupFilterChange(e.target.value)}
              />
            </div>
          )}
          {Object.keys(activePlan.groups).length > 0 && (
            <div className="table-scroll" tabIndex={0}>
              <table className="stacked">
                <thead>
                  <tr>
                    <th scope="col">{t("Destination", "Ziel")}</th>
                    <th scope="col" className="numeric">{t("Messages", "Nachrichten")}</th>
                    <th scope="col">{t("Top senders", "Häufigste Absender")}</th>
                  </tr>
                </thead>
                <tbody>
                  {Object.entries(activePlan.groups)
                    .filter(([dest, group]) => {
                      const q = groupFilter.trim().toLowerCase();
                      if (!q) return true;
                      return (
                        dest.toLowerCase().includes(q) ||
                        group.top_senders.some(([s]) =>
                          s.toLowerCase().includes(q),
                        )
                      );
                    })
                    .map(([dest, group]) => (
                      <tr key={dest}>
                        <th scope="row">{dest}</th>
                        <td
                          data-label={t("Messages", "Nachrichten")}
                          className="numeric"
                        >
                          {formatNumber(group.count, language)}
                        </td>
                        <td data-label={t("Top senders", "Häufigste Absender")}>
                          {group.top_senders
                            .slice(0, 3)
                            .map(([s, n]) => `${s} (${formatNumber(n, language)})`)
                            .join(", ")}
                        </td>
                      </tr>
                    ))}
                </tbody>
              </table>
            </div>
          )}
          {activePlan.changes.length > 0 ? (
            <>
              <CheckField checked={confirmed} onChange={onConfirmedChange}>
                {t(
                  "I reviewed the planned destinations and counts above and want to run this journaled backlog sort.",
                  "Ich habe die geplanten Ziele und Zahlen oben geprüft und möchte diese protokollierte Bestandssortierung starten.",
                )}
              </CheckField>
              <div className="actions">
                <Action onClick={onClearPreviews} disabled={busy}>
                  {t("Cancel", "Abbrechen")}
                </Action>
                {!liveWrites && !syntheticOnly ? (
                  <Action tone="warning" onClick={onOpenWriteMode}>
                    <ShieldAlert size={15} />
                    {t(
                      "Enable live writes to start",
                      "Live-Schreibzugriff aktivieren",
                    )}
                  </Action>
                ) : (
                  <Action
                    primary
                    disabled={!confirmed || busy}
                    onClick={onConfirm}
                  >
                    <Play size={15} />
                    {t("Start backlog sort", "Sortierung starten")}
                  </Action>
                )}
              </div>
            </>
          ) : (
            <p className="muted">
              {t(
                "No messages need moving under the selected scope and saved rules.",
                "Unter dem gewählten Bereich und den gespeicherten Regeln müssen keine Nachrichten verschoben werden.",
              )}
            </p>
          )}
        </div>
      )}
    </section>
  );
}
