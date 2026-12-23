import { useContext, useEffect, useId, useMemo, useRef, useState } from "react";
import {
  Archive,
  ArrowRight,
  ChevronLeft,
  ChevronRight,
  FolderInput,
  MailOpen,
  ShieldAlert,
  Trash2,
} from "lucide-react";
import type { Account } from "../../api";
import { listMessages } from "../../backlog-api";
import type {
  BacklogOptions,
  BacklogPreview,
  ListMatches,
  ListMessage,
  ListPlacement,
  ListScope,
} from "../../backlog-api";
import { formatNumber, formatShortDate, pluralCount } from "../format";
import {
  listReasonLabel,
  listUnavailableLabel,
  localizedError,
} from "../status-labels";
import {
  Action,
  Busy,
  CheckField,
  Choice,
  Details,
  Empty,
  LanguageContext,
  Notice,
  useCopy,
} from "../components";
import { MessageTable, deliveredOf, subjectOf } from "./MessageTable";

const PAGE = 25;

type Plan = BacklogPreview["plan"];
type ReadFilter = "all" | "read" | "unread";
type Selection = ReadonlyMap<number, ListMessage>;

const byUid = (messages: ListMessage[]): Selection =>
  new Map(messages.map((m) => [m.uid, m]));

/** Local midnight of a date field's value, in Unix seconds. */
function dayStart(value: string, plusDays = 0): number | null {
  const [year, month, day] = value.split("-").map(Number);
  if (!year || !month || !day) return null;
  return new Date(year, month - 1, day + plusDays).getTime() / 1000;
}

export function ListCleanupPanel({
  account,
  scope,
  version,
  plan,
  needsRulesFirst,
  blocked,
  busy,
  confirmed,
  readUndo,
  withoutUndo,
  liveWrites,
  syntheticOnly,
  onLeave,
  onPreview,
  onConfirm,
  onConfirmedChange,
  onWithoutUndoChange,
  onClearPreview,
  onGoRules,
  onOpenWriteMode,
}: {
  account: Account;
  scope: ListScope;
  /** Changes when a scan or a run may have changed the inbox. */
  version: string;
  plan: Plan | null;
  needsRulesFirst: boolean;
  blocked: boolean;
  busy: boolean;
  confirmed: boolean;
  /** Whether Undo can make the marked messages unread again. */
  readUndo: boolean | null;
  withoutUndo: boolean;
  liveWrites: boolean;
  syntheticOnly: boolean;
  onLeave: () => void;
  onPreview: (options: BacklogOptions) => void;
  /** Answers whether the run has started. */
  onConfirm: () => Promise<boolean>;
  onConfirmedChange: (value: boolean) => void;
  onWithoutUndoChange: (value: boolean) => void;
  onClearPreview: () => void;
  onGoRules?: () => void;
  onOpenWriteMode: () => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const reasonsId = useId();
  const [matches, setMatches] = useState<ListMatches | null>(null);
  const [error, setError] = useState("");
  const [from, setFrom] = useState("");
  const [until, setUntil] = useState("");
  const [read, setRead] = useState<ReadFilter>("all");
  const [page, setPage] = useState(0);
  // Each message stays as it was when selected, so the preview can tell what
  // has changed since, even after a reload.
  const [selected, setSelected] = useState<Selection>(new Map());
  const latest = useRef({ selected, matches });
  latest.current = { selected, matches };
  const [folder, setFolder] = useState("");
  const [alsoRead, setAlsoRead] = useState(false);

  useEffect(() => {
    let current = true;
    listMessages(account.id, scope).then(
      (next) => {
        if (!current) return;
        setMatches(next);
        setError("");
        const { selected, matches } = latest.current;
        const listed = new Set(
          matches?.uidvalidity === next.uidvalidity
            ? next.messages.map((m) => m.uid)
            : [],
        );
        const kept = [...selected].filter(([uid]) => listed.has(uid));
        if (kept.length < selected.size) {
          setSelected(new Map(kept));
          onClearPreview();
        }
      },
      (err) => {
        if (!current) return;
        setError(
          localizedError(
            err,
            t,
            t(
              "The messages of this list could not be loaded.",
              "Die Nachrichten dieser Liste konnten nicht geladen werden.",
            ),
          ),
        );
      },
    );
    return () => {
      current = false;
    };
  }, [account.id, scope, version, t, onClearPreview]);

  const filtered = useMemo(() => {
    const start = dayStart(from);
    const end = dayStart(until, 1);
    return (matches?.messages ?? []).filter((m) => {
      if ((start !== null || end !== null) && m.delivered === null)
        return false;
      if (start !== null && (m.delivered ?? 0) < start) return false;
      if (end !== null && (m.delivered ?? 0) >= end) return false;
      return read === "all" || (m.read_known && m.read === (read === "read"));
    });
  }, [matches, from, until, read]);

  function select(next: Selection) {
    setSelected(next);
    onClearPreview();
  }
  function filter(change: () => void) {
    change();
    setPage(0);
    select(new Map());
  }

  const provider = account.provider === "gmail" ? "Gmail" : "mailbox.org";
  const total = matches?.messages.length ?? 0;
  const pages = Math.max(1, Math.ceil(filtered.length / PAGE));
  const currentPage = Math.min(page, pages - 1);
  const rows = filtered.slice(currentPage * PAGE, (currentPage + 1) * PAGE);
  const limit = matches?.limit ?? 0;
  const bulkOnPage = rows.filter((m) => m.bulk);
  const bulk = filtered.filter((m) => m.bulk);
  const actions = matches?.actions;
  const actionable =
    selected.size > 0 &&
    selected.size <= limit &&
    !busy &&
    !blocked &&
    !needsRulesFirst;

  function preview(placement: ListPlacement) {
    if (!matches) return;
    onPreview({
      scope: "inbox",
      protect_flagged: false,
      selected: null,
      intent: {
        clean_up_list: {
          scope: matches.scope,
          placement,
          mark_read:
            placement.kind === "keep" ||
            (placement.kind !== "trash" && alsoRead),
          uidvalidity: matches.uidvalidity,
          messages: [...selected.values()].map(
            ({ uid, state, read, flagged }) => ({ uid, state, read, flagged }),
          ),
        },
      },
    });
  }

  /** Messages that stay in the inbox keep no selection from before the run. */
  async function confirm() {
    if (await onConfirm()) setSelected(new Map());
  }

  const messages = (count: number) =>
    pluralCount(
      count,
      language,
      "message",
      "messages",
      "Nachricht",
      "Nachrichten",
    );
  const reasons = actions
    ? (["archive", "file", "mark_read", "trash"] as const).flatMap((name) => {
        const reason = actions[name];
        return reason ? [{ name, reason }] : [];
      })
    : [];
  const actionLabel = {
    archive: t("Archive", "Archivieren"),
    file: t("File", "Ablegen"),
    mark_read: t("Mark as read", "Als gelesen markieren"),
    trash: t("Move to Trash", "In den Papierkorb verschieben"),
  };

  return (
    <section className="panel list-cleanup">
      <div className="section-heading">
        <div>
          <h2>
            {t(
              `Clean up ${scope.list_id} at ${scope.recipient}`,
              `${scope.list_id} an ${scope.recipient} aufräumen`,
            )}
          </h2>
          <p className="muted">
            {t(
              `Only the inbox of ${account.login}. Copies in other folders and accounts stay as they are.`,
              `Nur der Posteingang von ${account.login}. Kopien in anderen Ordnern und Konten bleiben unverändert.`,
            )}
            {matches?.scanned_at
              ? ` ${t("Last scan:", "Letzte Erfassung:")} ${formatShortDate(matches.scanned_at, language)}.`
              : ""}
          </p>
        </div>
        <Action onClick={onLeave}>
          {t("Show whole backlog", "Ganzen Bestand anzeigen")}
        </Action>
      </div>

      {error && <Notice error>{error}</Notice>}
      {needsRulesFirst && (
        <Notice tone="info">
          <span>
            {t(
              "Backlog needs saved local rules before it can change messages.",
              "Der Bestand braucht gespeicherte lokale Regeln, bevor er Nachrichten ändern kann.",
            )}
          </span>
          {onGoRules && (
            <Action size="compact" onClick={onGoRules}>
              {t("Create local rules", "Lokale Regeln anlegen")}
              <ArrowRight size={13} />
            </Action>
          )}
        </Notice>
      )}
      {!matches && !error && (
        <Busy>
          {t("Loading messages…", "Nachrichten werden geladen…")}
        </Busy>
      )}

      {matches && total === 0 && (
        <Empty
          headingLevel={3}
          title={t(
            "No matching messages in the inbox",
            "Keine passenden Nachrichten im Posteingang",
          )}
        />
      )}
      {matches && total > 0 && (
        <>
          <div className="toolbar">
            <label className="field">
              {t("Delivered from", "Zugestellt ab")}
              <input
                type="date"
                value={from}
                max={until || undefined}
                onChange={(e) => filter(() => setFrom(e.target.value))}
              />
            </label>
            <label className="field">
              {t("Delivered until", "Zugestellt bis")}
              <input
                type="date"
                value={until}
                min={from || undefined}
                onChange={(e) => filter(() => setUntil(e.target.value))}
              />
            </label>
            <Choice
              label={t("Read state", "Lesestatus")}
              fieldLabel={t("Read state", "Lesestatus")}
              value={read}
              onChange={(value) => filter(() => setRead(value as ReadFilter))}
              options={[
                { value: "all", label: t("Read and unread", "Gelesen und ungelesen") },
                { value: "unread", label: t("Unread", "Ungelesen") },
                { value: "read", label: t("Read", "Gelesen") },
              ]}
            />
          </div>

          <div className="list-cleanup-selection">
            <strong role="status">
              {t(
                `${formatNumber(selected.size, language)} of ${messages(filtered.length)} selected`,
                `${formatNumber(selected.size, language)} von ${messages(filtered.length)} ausgewählt`,
              )}
            </strong>
            <div className="actions">
              <Action
                size="compact"
                disabled={bulkOnPage.length === 0}
                onClick={() =>
                  select(new Map([...selected, ...byUid(bulkOnPage)]))
                }
              >
                {t(
                  `Select page (${formatNumber(bulkOnPage.length, language)})`,
                  `Seite auswählen (${formatNumber(bulkOnPage.length, language)})`,
                )}
              </Action>
              {pages > 1 && bulk.length > 0 && (
                <Action
                  size="compact"
                  onClick={() =>
                    select(byUid(bulk.slice(0, limit)))
                  }
                >
                  {bulk.length > limit
                    ? t(
                        `Select the newest ${formatNumber(limit, language)} of ${formatNumber(bulk.length, language)} on all pages`,
                        `Die neuesten ${formatNumber(limit, language)} von ${formatNumber(bulk.length, language)} auf allen Seiten auswählen`,
                      )
                    : t(
                        `Select all ${formatNumber(bulk.length, language)} on all pages`,
                        `Alle ${formatNumber(bulk.length, language)} auf allen Seiten auswählen`,
                      )}
                </Action>
              )}
              <Action
                size="compact"
                disabled={selected.size === 0}
                onClick={() => select(new Map())}
              >
                {t("Clear selection", "Auswahl leeren")}
              </Action>
            </div>
          </div>
          {bulk.length < filtered.length && (
            <p className="help">
              {t(
                "Select starred messages and messages with an unknown date one by one.",
                "Markierte Nachrichten und Nachrichten mit unbekanntem Datum wählst du einzeln aus.",
              )}
            </p>
          )}

          {filtered.length === 0 ? (
            <Empty
              headingLevel={3}
              title={t(
                "No messages match these filters",
                "Keine Nachricht passt zu diesen Filtern",
              )}
              action={
                <Action
                  size="compact"
                  onClick={() =>
                    filter(() => {
                      setFrom("");
                      setUntil("");
                      setRead("all");
                    })
                  }
                >
                  {t("Clear filters", "Filter leeren")}
                </Action>
              }
            />
          ) : (
            <div className="table-scroll" tabIndex={0}>
              <table className="subscriptions-table">
                <thead>
                  <tr>
                    <th scope="col">{t("Select", "Wahl")}</th>
                    <th scope="col">{t("Message", "Nachricht")}</th>
                    <th scope="col">{t("Delivered", "Zugestellt")}</th>
                    <th scope="col">{t("State", "Zustand")}</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map((m) => (
                    <tr
                      key={m.uid}
                      className={selected.has(m.uid) ? "row-selected" : undefined}
                    >
                      <td className="sub-check">
                        <CheckField
                          checked={selected.has(m.uid)}
                          onChange={(checked) => {
                            const next = new Map(selected);
                            if (checked) next.set(m.uid, m);
                            else next.delete(m.uid);
                            select(next);
                          }}
                        >
                          <span className="sr-only">
                            {subjectOf(m, t)}, {deliveredOf(m, language, t)}
                          </span>
                        </CheckField>
                      </td>
                      <td className="sub-sender">
                        <strong>{subjectOf(m, t)}</strong>
                        <small className="muted">{m.sender}</small>
                      </td>
                      <td
                        className="sub-count"
                        data-label={t("Delivered", "Zugestellt")}
                      >
                        {deliveredOf(m, language, t)}
                      </td>
                      <td
                        className="sub-count"
                        data-label={t("State", "Zustand")}
                      >
                        {!m.read_known
                          ? t("Unknown", "Unbekannt")
                          : m.read
                            ? t("Read", "Gelesen")
                            : t("Unread", "Ungelesen")}
                        {m.flagged && ` · ${t("Starred", "Markiert")}`}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          {pages > 1 && (
            <div className="pagination">
              <span className="muted">
                {formatNumber(currentPage + 1, language)} /{" "}
                {formatNumber(pages, language)}
              </span>
              <div>
                <Action
                  size="compact"
                  aria-label={t("Previous page", "Vorherige Seite")}
                  disabled={currentPage === 0}
                  onClick={() => setPage(currentPage - 1)}
                >
                  <ChevronLeft size={16} />
                </Action>
                <Action
                  size="compact"
                  aria-label={t("Next page", "Nächste Seite")}
                  disabled={currentPage + 1 >= pages}
                  onClick={() => setPage(currentPage + 1)}
                >
                  <ChevronRight size={16} />
                </Action>
              </div>
            </div>
          )}

          <div className="subpanel">
            <h3>
              {t(
                "Change the selected messages",
                "Ausgewählte Nachrichten ändern",
              )}
            </h3>
            {selected.size > limit && (
              <Notice tone="warning">
                {t(
                  `One cleanup takes at most ${formatNumber(limit, language)} messages.`,
                  `Ein Aufräumen umfasst höchstens ${formatNumber(limit, language)} Nachrichten.`,
                )}
              </Notice>
            )}
            <CheckField
              checked={alsoRead}
              disabled={Boolean(actions?.mark_read)}
              onChange={(checked) => {
                setAlsoRead(checked);
                onClearPreview();
              }}
            >
              {t(
                "Also mark as read when archiving or filing",
                "Beim Archivieren oder Ablegen auch als gelesen markieren",
              )}
            </CheckField>
            <div
              className="list-cleanup-actions"
              role="group"
              aria-label={t(
                "Actions for the selected messages",
                "Aktionen für die ausgewählten Nachrichten",
              )}
              aria-describedby={reasons.length > 0 ? reasonsId : undefined}
            >
              <Action
                disabled={!actionable || Boolean(actions?.archive)}
                onClick={() => preview({ kind: "archive" })}
              >
                <Archive size={15} />
                {actionLabel.archive}
              </Action>
              <div className="actions">
                <Choice
                  label={t("Folder or label", "Ordner oder Label")}
                  value={folder}
                  disabled={Boolean(actions?.file)}
                  onChange={(value) => {
                    setFolder(value);
                    onClearPreview();
                  }}
                  options={[
                    {
                      value: "",
                      label: t("Choose a folder…", "Ordner auswählen…"),
                    },
                    ...(actions?.folders ?? []).map((name) => ({
                      value: name,
                      label: name,
                    })),
                  ]}
                />
                <Action
                  disabled={!actionable || !folder || Boolean(actions?.file)}
                  onClick={() => preview({ kind: "file", folder })}
                >
                  <FolderInput size={15} />
                  {actionLabel.file}
                </Action>
              </div>
              <Action
                disabled={!actionable || Boolean(actions?.mark_read)}
                onClick={() => preview({ kind: "keep" })}
              >
                <MailOpen size={15} />
                {actionLabel.mark_read}
              </Action>
              <Action
                tone="danger-outline"
                disabled={!actionable || Boolean(actions?.trash)}
                onClick={() => preview({ kind: "trash" })}
              >
                <Trash2 size={15} />
                {actionLabel.trash}
              </Action>
            </div>
            {reasons.length > 0 && (
              <ul id={reasonsId} className="help list-cleanup-reasons">
                {reasons.map(({ name, reason }) => (
                  <li key={name}>
                    {actionLabel[name]}: {listUnavailableLabel(reason, t)}
                  </li>
                ))}
              </ul>
            )}
            {busy && !plan && (
              <Busy>
                {t(
                  "Checking the selected messages…",
                  "Ausgewählte Nachrichten werden geprüft…",
                )}
              </Busy>
            )}
          </div>

          {plan && (
            <CleanupPreview
              plan={plan}
              known={selected}
              provider={provider}
              busy={busy}
              confirmed={confirmed}
              readUndo={readUndo}
              withoutUndo={withoutUndo}
              liveWrites={liveWrites || syntheticOnly}
              onCancel={onClearPreview}
              onConfirm={() => void confirm()}
              onConfirmedChange={onConfirmedChange}
              onWithoutUndoChange={onWithoutUndoChange}
              onOpenWriteMode={onOpenWriteMode}
            />
          )}
        </>
      )}

      {matches && matches.left_out.length > 0 && (
        <Details
          title={`${t("Left out", "Ausgelassen")} · ${messages(matches.left_out.length)}`}
        >
          <MessageTable
            column={t("Reason", "Grund")}
            rows={matches.left_out.map((m) => ({
              key: m.uid,
              subject: subjectOf(m, t),
              detail: `${m.sender} · ${deliveredOf(m, language, t)}`,
              value: listReasonLabel(m.reason, t),
            }))}
          />
        </Details>
      )}
    </section>
  );
}

function CleanupPreview({
  plan,
  known,
  provider,
  busy,
  confirmed,
  readUndo,
  withoutUndo,
  liveWrites,
  onCancel,
  onConfirm,
  onConfirmedChange,
  onWithoutUndoChange,
  onOpenWriteMode,
}: {
  plan: Plan;
  known: Selection;
  provider: string;
  busy: boolean;
  confirmed: boolean;
  readUndo: boolean | null;
  withoutUndo: boolean;
  liveWrites: boolean;
  onCancel: () => void;
  onConfirm: () => void;
  onConfirmedChange: (value: boolean) => void;
  onWithoutUndoChange: (value: boolean) => void;
  onOpenWriteMode: () => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const intent = plan.options.intent;
  if (typeof intent !== "object") return null;
  const { placement, mark_read } = intent.clean_up_list;
  const files = placement.kind === "archive" || placement.kind === "file";
  const gmailTrash = placement.kind === "trash" && plan.provider === "gmail";
  const messages = (n: number) =>
    pluralCount(
      n,
      language,
      "message",
      "messages",
      "Nachricht",
      "Nachrichten",
    );
  const amount = messages(plan.changes.length);
  const action =
    placement.kind === "archive"
      ? t(`Archive ${amount}`, `${amount} archivieren`)
      : placement.kind === "file"
        ? t(
            `File ${amount} in ${placement.folder}`,
            `${amount} in ${placement.folder} ablegen`,
          )
        : placement.kind === "trash"
          ? t(
              `Move ${amount} to Trash`,
              `${amount} in den Papierkorb verschieben`,
            )
          : t(`Mark ${amount} as read`, `${amount} als gelesen markieren`);
  const summary =
    files && mark_read
      ? t(`${action} and mark as read`, `${action} und als gelesen markieren`)
      : action;
  const undoHelp = !mark_read
    ? gmailTrash
      ? t(
          "The read state and other labels stay as they are.",
          "Lesestatus und andere Labels bleiben unverändert.",
        )
      : t(
          "The read state and other labels stay as they are. You can undo the cleanup for 90 days.",
          "Lesestatus und andere Labels bleiben unverändert. 90 Tage lang kannst du das Aufräumen rückgängig machen.",
        )
    : [
        files &&
          (readUndo
            ? t(
                "Other labels stay as they are. For 90 days you can undo the filing and the read state separately. If you want to undo both, start with the read state.",
                "Andere Labels bleiben unverändert. 90 Tage lang kannst du Ablage und Lesestatus getrennt zurücknehmen. Willst du beides zurücknehmen, beginne mit dem Lesestatus.",
              )
            : t(
                "Other labels stay as they are. You can undo the filing for 90 days.",
                "Andere Labels bleiben unverändert. Die Ablage kannst du 90 Tage lang zurücknehmen.",
              )),
        !files &&
          readUndo &&
          t(
            "The messages stay in the inbox. For 90 days you can make them unread again.",
            "Die Nachrichten bleiben im Posteingang. 90 Tage lang kannst du sie wieder als ungelesen markieren.",
          ),
        readUndo &&
          t(
            "A message that changes later stays read.",
            "Eine Nachricht, die sich später ändert, bleibt gelesen.",
          ),
        !files &&
          !readUndo &&
          t(
            "The messages stay in the inbox.",
            "Die Nachrichten bleiben im Posteingang.",
          ),
      ]
        .filter(Boolean)
        .join(" ");

  return (
    <div className="subpanel">
      <h3>
        {plan.changes.length > 0
          ? summary
          : t("Nothing left to change", "Nichts mehr zu ändern")}
      </h3>
      {plan.changes.length > 0 && (
        <Details
          title={t("Show each change", "Jede Änderung anzeigen")}
          defaultOpen={plan.changes.length <= 10}
        >
          <MessageTable
            column={
              placement.kind === "keep"
                ? t("Stays in", "Bleibt in")
                : t("Destination", "Ziel")
            }
            rows={plan.changes.map((change) => ({
              key: change.source.uid,
              subject: subjectOf(known.get(change.source.uid), t),
              detail: change.sender,
              value: change.destination,
            }))}
          />
        </Details>
      )}
      {plan.set_aside.length > 0 && (
        <Details
          title={`${t("Set aside", "Zurückgestellt")} · ${messages(plan.set_aside.length)}`}
          defaultOpen
        >
          <MessageTable
            column={t("Reason", "Grund")}
            rows={plan.set_aside.map((m) => ({
              key: m.uid,
              subject: subjectOf(known.get(m.uid), t),
              detail: m.sender,
              value: listReasonLabel(m.reason, t),
            }))}
          />
        </Details>
      )}
      {plan.changes.length > 0 && placement.kind === "trash" && (
        <Notice tone="warning">
          <ShieldAlert size={16} />
          <span>
            {gmailTrash
              ? t(
                  "Gmail deletes messages in Trash for good after 30 days. Until then you can undo the move, as long as they are still there. Mailroom never empties Trash.",
                  "Gmail löscht Nachrichten im Papierkorb nach 30 Tagen endgültig. Bis dahin kannst du das Verschieben rückgängig machen, solange sie noch dort liegen. Mailroom leert den Papierkorb nie.",
                )
              : t(
                  `${provider} may delete messages in Trash for good, and Mailroom does not know when. Undo works only while they are still there. Mailroom never empties Trash.`,
                  `${provider} löscht Nachrichten im Papierkorb eventuell endgültig, und Mailroom kennt die Frist nicht. Rückgängig machen kannst du nur, solange sie dort liegen. Mailroom leert den Papierkorb nie.`,
                )}
          </span>
        </Notice>
      )}
      {plan.changes.length > 0 && readUndo === false && (
        <Notice tone="warning">
          <ShieldAlert size={16} />
          <span>
            {t(
              `${provider} does not tell Mailroom whether somebody changes the read state later. That is why Mailroom cannot make these messages unread again.`,
              `${provider} teilt Mailroom nicht mit, ob jemand den Lesestatus später ändert. Darum kann Mailroom diese Nachrichten nicht wieder als ungelesen markieren.`,
            )}
          </span>
        </Notice>
      )}
      {plan.changes.length > 0 ? (
        <>
          <p className="help">{undoHelp}</p>
          <CheckField checked={confirmed} onChange={onConfirmedChange}>
            {t(
              `I checked the messages: ${summary}.`,
              `Ich habe die Nachrichten geprüft: ${summary}.`,
            )}
          </CheckField>
          {readUndo === false && (
            <CheckField checked={withoutUndo} onChange={onWithoutUndoChange}>
              {t(
                "Mark as read, although this cannot be undone.",
                "Als gelesen markieren, obwohl sich das nicht rückgängig machen lässt.",
              )}
            </CheckField>
          )}
          <div className="actions">
            <Action onClick={onCancel} disabled={busy}>
              {t("Cancel", "Abbrechen")}
            </Action>
            {!liveWrites ? (
              <Action tone="warning" onClick={onOpenWriteMode}>
                <ShieldAlert size={15} />
                {t(
                  "Enable live writes to start",
                  "Live-Schreibzugriff aktivieren",
                )}
              </Action>
            ) : (
              <Action
                tone={placement.kind === "trash" ? "danger" : "primary"}
                disabled={
                  !confirmed || (readUndo === false && !withoutUndo) || busy
                }
                onClick={onConfirm}
              >
                {busy ? (
                  <Busy>{t("Cleaning up…", "Wird aufgeräumt…")}</Busy>
                ) : (
                  summary
                )}
              </Action>
            )}
          </div>
        </>
      ) : (
        <div className="actions">
          <Action onClick={onCancel}>{t("Close", "Schließen")}</Action>
        </div>
      )}
    </div>
  );
}
