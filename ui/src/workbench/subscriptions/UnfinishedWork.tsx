import { useContext, useEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  CircleDashed,
  LoaderCircle,
} from "lucide-react";
import type { SubscriptionBatch } from "../../subscriptions-api";
import { Action, LanguageContext, Notice, useCopy } from "../components";
import type { Language } from "../components";
import { changeName, folderResult, outcomeName } from "../filing-wording";
import { formatNumber } from "../format";
import {
  batchTitle,
  changedSentence,
  claimName,
  listed,
  openBatchSentence,
  reasonSentence,
} from "../subscription-wording";
import { accountNames, methodName } from "./labels";
import { batchItems, ruleIn } from "./model";
import type { BatchItem, MailingList } from "./model";
import { Named } from "./Named";

function sorted(batch: SubscriptionBatch, items: BatchItem[]) {
  const open = items.filter((i) => i.action.open);
  const unsent = items.filter(
    (i) =>
      i.action.open ||
      i.action.state === "not_sent" ||
      i.action.state === "waiting",
  );
  const ended = items.filter((i) => !unsent.includes(i));
  const problems = batch.running
    ? []
    : ended.filter((i) =>
        i.record
          ? i.record.needs_attention
          : i.action.filing
            ? i.action.filing.outcome === "no_answer" ||
              // The user still has steps to do at the provider.
              (i.action.filing.outcome === "saved" &&
                i.list !== undefined &&
                ruleIn(i.list, i.action.account)?.needs_attention)
            : i.action.state === "started",
      );
  return { open, unsent, ended, problems };
}

/** Why this action did not go out, unless the text about the whole batch says it. */
function whyUnsent({
  reason,
  changed,
}: BatchItem["action"]) {
  const said =
    reason === "cancelled" || reason === "approval_expired" || reason === changed;
  return said ? undefined : reason;
}

/** The title says how far the batch is, so a screen reader hears the same words. */
export function titleOf(
  batch: SubscriptionBatch,
  lists: MailingList[],
  language: Language,
): string {
  const items = batchItems(batch, lists);
  const { open, ended, problems } = sorted(batch, items);
  const handled = ended.filter((i) => !batch.running || i.action.state === "done");
  return batchTitle(
    {
      running: batch.running,
      total: items.length,
      ended: handled.length,
      problems: problems.length,
      left: open.length,
    },
    language,
  );
}

/** One approved batch: what is done, what needs the user and what did not go out. */
export function UnfinishedWork({
  batch,
  lists,
  login,
  busy,
  focus,
  onStop,
  onContinue,
  onCheck,
  onLeave,
  onRemoveLeftovers,
  onClose,
}: {
  batch: SubscriptionBatch;
  lists: MailingList[];
  login: (account: string) => string;
  busy: boolean;
  /** Whether the user just started this batch. */
  focus: boolean;
  onStop: () => void;
  onContinue: () => void;
  onCheck: (open: BatchItem[]) => void;
  onLeave: (open: BatchItem[]) => void;
  onRemoveLeftovers: () => void;
  onClose: () => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (focus) heading.current?.focus();
  }, [focus]);
  const [ended, setEnded] = useState(false);
  const endsIn = batch.approval_ends_at * 1000 - Date.now();
  useEffect(() => {
    setEnded(endsIn <= 0);
    if (endsIn <= 0) return;
    const timer = window.setTimeout(() => setEnded(true), endsIn);
    return () => window.clearTimeout(timer);
  }, [batch.approval_ends_at]);
  const items = batchItems(batch, lists);
  const { open, unsent, ended: over, problems } = sorted(batch, items);
  // What changed since the approval needs a new one. The rest goes out as it is.
  const going = ended ? [] : open.filter((i) => i.action.can_continue);
  const again = open.filter((i) => !going.includes(i));
  const n = (some: BatchItem[]) => formatNumber(some.length, language);
  const nameOf = ({ list, record }: BatchItem) =>
    list?.name ?? record?.sender_key ?? "";
  const changes = open.flatMap((item) =>
    item.action.changed
      ? [
          {
            reason: item.action.changed,
            subject: {
              sender: nameOf(item),
              recipient: item.list?.recipient,
              rule: Boolean(item.action.filing),
            },
          },
        ]
      : [],
  );
  const section = (
    title: string,
    icon: ReactNode,
    entries: BatchItem[],
    status = true,
  ) =>
    entries.length > 0 && (
      <div className="sub-part">
        <h3>
          {icon}
          {title}
        </h3>
        <ul>
          {entries.map((item) => {
            const { action, list, record } = item;
            const reason = whyUnsent(action);
            const where = record?.shared
              ? listed(accountNames(record.shared.accounts, login), language)
              : listed(item.accounts.map(login), language);
            const { filing } = action;
            return (
              <li key={action.entry}>
                <strong>
                  <bdi>{nameOf(item) || where}</bdi>
                </strong>
                <span className="help">
                  {[
                    where,
                    record && methodName(record.method, t),
                    filing && changeName(filing.method, filing.destination, t),
                    status && filing?.outcome && outcomeName(filing.outcome, t),
                    status && filing?.folder && folderResult(filing.folder, t),
                    status && record && claimName(record.claim, t),
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
                {reason && (
                  <span className="help">
                    <Named names={[nameOf(item)]}>
                      {reasonSentence(
                        reason,
                        {
                          sender: nameOf(item),
                          recipient: list?.recipient,
                          rule: Boolean(filing),
                        },
                        t,
                      )}
                    </Named>
                  </span>
                )}
              </li>
            );
          })}
        </ul>
      </div>
    );

  return (
    <section
      className="panel sub-batch"
      aria-labelledby={`batch-${batch.id}`}
      data-running={batch.running}
    >
      <h2 id={`batch-${batch.id}`} ref={heading} tabIndex={-1}>
        {titleOf(batch, lists, language)}
      </h2>
      {batch.leftovers && (
        <Notice tone="warning">
          <span>
            {t(
              "Mailroom could not save every approval, so it carried out nothing. Some notes and folder choices from it are still in your accounts.",
              "Mailroom konnte nicht jede Freigabe speichern und hat deshalb nichts ausgeführt. Einige Notizen und Ordnerwahlen dazu stehen noch in deinen Konten.",
            )}
          </span>
          <Action size="compact" disabled={busy} onClick={onRemoveLeftovers}>
            {t("Remove the leftovers", "Reste entfernen")}
          </Action>
        </Notice>
      )}
      {!batch.running && open.length > 0 && (
        <p>
          {openBatchSentence(
            {
              approvedAt: batch.approved_at,
              approvalEndsAt: batch.approval_ends_at,
              cancelled: batch.cancelled,
              open: open.length,
              going: going.length,
            },
            language,
          )}{" "}
          <Named names={open.map(nameOf)}>
            {changedSentence(changes, language, t)}
          </Named>
        </p>
      )}
      <div className="sub-parts">
        {batch.running ? (
          <>
            {section(
              t("Handled so far", "Bisher bearbeitet"),
              <CheckCircle2 size={16} aria-hidden="true" />,
              over.filter((i) => i.action.state === "done"),
              false,
            )}
            {section(
              t("Working on it now", "Gerade in Arbeit"),
              <LoaderCircle size={16} className="spin" aria-hidden="true" />,
              over.filter((i) => i.action.state === "started"),
              false,
            )}
            {section(
              batch.cancelled
                ? t("Does not go out", "Geht nicht raus")
                : t("Next", "Als Nächstes"),
              <CircleDashed size={16} aria-hidden="true" />,
              unsent,
              false,
            )}
          </>
        ) : (
          <>
            {section(
              t("Done", "Erledigt"),
              <CheckCircle2 size={16} aria-hidden="true" />,
              over.filter((i) => !problems.includes(i)),
            )}
            {section(
              t("Needs you, see below", "Braucht dich, siehe unten"),
              <AlertTriangle size={16} aria-hidden="true" />,
              problems,
            )}
            {section(
              t("Did not go out", "Nicht rausgegangen"),
              <CircleDashed size={16} aria-hidden="true" />,
              unsent,
            )}
          </>
        )}
      </div>
      <div className="actions">
        {batch.running ? (
          batch.cancelled ? (
            <p>
              {t(
                "Mailroom stops after the current request.",
                "Mailroom hält nach der laufenden Anfrage an.",
              )}
            </p>
          ) : (
            <Action onClick={onStop}>{t("Stop here", "Hier anhalten")}</Action>
          )
        ) : open.length > 0 ? (
          <>
            {going.length > 0 ? (
              <>
                <Action primary disabled={busy} onClick={onContinue}>
                  {t(
                    `Continue with ${n(going)}`,
                    `Mit ${n(going)} weitermachen`,
                  )}
                </Action>
                {again.length > 0 && (
                  <Action disabled={busy} onClick={() => onCheck(again)}>
                    {t(
                      `Check ${n(again)} again`,
                      `${n(again)} noch einmal prüfen`,
                    )}
                  </Action>
                )}
              </>
            ) : (
              <>
                <Action primary disabled={busy} onClick={() => onCheck(again)}>
                  {t(
                    `Check ${n(again)} and continue`,
                    `${n(again)} prüfen und weitermachen`,
                  )}
                </Action>
                <Action disabled={busy} onClick={() => onLeave(open)}>
                  {t("Leave the rest", "Rest weglassen")}
                </Action>
              </>
            )}
          </>
        ) : (
          !batch.leftovers && (
            <Action onClick={onClose}>{t("Close", "Schließen")}</Action>
          )
        )}
      </div>
    </section>
  );
}
