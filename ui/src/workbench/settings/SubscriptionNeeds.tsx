import { useContext, useEffect, useRef, useState } from "react";
import { ExternalLink, Send, ShieldAlert } from "lucide-react";
import {
  previewSendingTest,
  subscriptionSetup,
} from "../../subscription-setup-api";
import type {
  SetupAlias,
  SetupCommand,
  SetupNeed,
  SetupView,
  TestPreview,
} from "../../subscription-setup-api";
import type { Account, AccountStatus } from "../../api";
import { formatShortDate } from "../format";
import { localizedError } from "../status-labels";
import { dialogNote, dialogOpen } from "../subscription-wording";
import {
  SetupPlace,
  noVaultReason,
  providerName,
  useArrival,
} from "../SubscriptionSetup";
import type { SetupVisit } from "../SubscriptionSetup";
import {
  Action,
  Busy,
  CheckField,
  Details,
  LanguageContext,
  Modal,
  Notice,
  useCopy,
} from "../components";

/** What each subscription action needs in one account, its state and the fix. */
export function SubscriptionNeeds({
  id,
  connectionId,
  account,
  status,
  active,
  refresh,
  running,
  visit,
  onReturn,
  onScan,
  onGoRules,
  onOpenWriteMode,
}: {
  id: string;
  connectionId: string;
  account: Account;
  status: AccountStatus;
  active: boolean;
  refresh: number;
  running: boolean;
  visit: SetupVisit | null;
  onReturn: () => void;
  onScan: () => void;
  onGoRules: () => void;
  onOpenWriteMode: () => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const root = useRef<HTMLElement>(null);
  const [setup, setSetup] = useState<SetupView["setup"] | null>(null);
  const [key, setKey] = useState("");
  const [preview, setPreview] = useState<TestPreview | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const [disconnecting, setDisconnecting] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  useArrival(root, active ? visit : null, setup !== null);

  const provider = providerName(account.provider);
  const date = (at: number) => formatShortDate(at, language);

  async function work(task: () => Promise<void>) {
    setBusy(true);
    setError("");
    setMessage("");
    try {
      await task();
    } catch (err) {
      setError(
        localizedError(
          err,
          t,
          t(
            "That did not work. Try again.",
            "Das hat nicht geklappt. Versuche es noch einmal.",
          ),
        ),
      );
    } finally {
      setBusy(false);
    }
  }
  const run = (command: SetupCommand, after?: (view: SetupView) => void) =>
    work(async () => {
      const view = await subscriptionSetup(account.id, command);
      setSetup(view.setup);
      after?.(view);
    });

  useEffect(() => {
    if (active && !running) void run({ action: "open" });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [account.id, active, refresh, running]);

  function connect() {
    const entered = key.trim();
    setKey("");
    if (entered) void run({ action: "connect_alias_provider", key: entered });
  }
  function sendTest(plan: TestPreview) {
    void run(
      {
        action: "send_test",
        alias: plan.alias,
        code: plan.code,
        at: plan.at,
        receipt: plan.receipt,
      },
      ({ test }) =>
        test &&
        setMessage(
          {
            sent: t(
              "Test message sent. Check the mailbox to see whether it arrived.",
              "Testnachricht gesendet. Prüfe das Postfach, um zu sehen, ob sie angekommen ist.",
            ),
            no_reply: t(
              "The mail server did not confirm the message. Check the mailbox to see whether it arrived.",
              "Der Mailserver hat die Nachricht nicht bestätigt. Prüfe das Postfach, um zu sehen, ob sie angekommen ist.",
            ),
            sender_refused: t(
              `The mail server refused ${plan.alias} as sender.`,
              `Der Mailserver hat ${plan.alias} als Absender abgelehnt.`,
            ),
            not_sent: t(
              "The test message was not sent. Try again later.",
              "Die Testnachricht wurde nicht gesendet. Versuche es später noch einmal.",
            ),
          }[test],
        ),
    ).finally(() => setPreview(null));
  }

  const place = { visit: active ? visit : null, onReturn };
  const checks = (need: SetupNeed) => (
    <>
      {need.checked_at !== null && (
        <p className="help">
          {t("Last check", "Zuletzt geprüft")}: {date(need.checked_at)}
        </p>
      )}
      {need.succeeded_at !== null && need.state !== "ready" && (
        <p className="help">
          {t("Last successful check", "Zuletzt erfolgreich geprüft")}:{" "}
          {date(need.succeeded_at)}
        </p>
      )}
    </>
  );
  const reconnect = (
    <a className="button compact" href={`#${connectionId}`}>
      {t("Reconnect account", "Konto erneut verbinden")}
    </a>
  );
  const scan = (
    <Action size="compact" disabled={busy || running} onClick={onScan}>
      {running ? (
        <Busy>{t("Checking mailbox…", "Postfach wird geprüft…")}</Busy>
      ) : (
        t("Check mailbox", "Postfach prüfen")
      )}
    </Action>
  );
  const testable = (setup?.aliases ?? []).filter((a) => a.sending);
  const needs = setup?.needs;
  const noVault = needs?.alias_provider.state === "no_vault";

  function aliasRow(alias: SetupAlias) {
    const sending = alias.sending!;
    return (
      <SetupPlace
        key={alias.address}
        {...place}
        target={alias.address}
        title={alias.address}
        state={sending.state}
        actions={
          !noVault && (
            <>
              {sending.waiting_since !== null && scan}
              {sending.blocked === null && (
                <Action
                  size="compact"
                  disabled={busy || running}
                  aria-label={`${t("Send test message", "Testnachricht senden")}: ${alias.address}`}
                  onClick={() =>
                    void work(async () => {
                      setConfirmed(false);
                      setPreview(
                        await previewSendingTest(account.id, alias.address),
                      );
                    })
                  }
                >
                  <Send size={14} />
                  {t("Send test message", "Testnachricht senden")}
                </Action>
              )}
            </>
          )
        }
      >
        {!noVault && sending.blocked !== null && (
          <p className="help">
            {sending.blocked === "login"
              ? t(
                  "Mailroom cannot test this address, because it cannot write to this account's login.",
                  "Mailroom kann diese Adresse nicht testen, weil es an das Login dieses Kontos nicht schreiben kann.",
                )
              : t(
                  "Mailroom has no mail that arrived at this address, so it cannot be tested now.",
                  "Mailroom hat keine Mail, die an dieser Adresse angekommen ist. Deshalb lässt sie sich gerade nicht testen.",
                )}
          </p>
        )}
        {sending.proved_at !== null && (
          <p className="help">
            {t("Test arrived, sent on", "Test angekommen, gesendet am")}{" "}
            {date(sending.proved_at)}
          </p>
        )}
        {sending.refused_at !== null && (
          <p className="help">
            {t(
              `The mail server did not accept this sender on ${date(sending.refused_at)}.`,
              `Der Mailserver hat diesen Absender am ${date(sending.refused_at)} nicht akzeptiert.`,
            )}
          </p>
        )}
        {sending.waiting_since !== null && (
          <p className="help">
            {t(
              `Test sent on ${date(sending.waiting_since)}. Mailroom has not found it in the mailbox yet.`,
              `Test am ${date(sending.waiting_since)} gesendet. Mailroom hat ihn noch nicht im Postfach gefunden.`,
            )}
          </p>
        )}
      </SetupPlace>
    );
  }

  return (
    <section id={id} className="panel" ref={root}>
      <h2>{t("What subscriptions need", "Was Abonnements brauchen")}</h2>
      {error && <Notice error>{error}</Notice>}
      <div role="status">
        {message && <Notice tone="info">{message}</Notice>}
      </div>
      {!setup && !error && (
        <Busy>{t("Loading settings…", "Einstellungen werden geladen…")}</Busy>
      )}
      {needs && (
        <>
          {noVault && <p className="help">{noVaultReason(t)}</p>}
          <div className="row-list">
            <SetupPlace
              {...place}
              target="mailbox"
              title={t("Read the mailbox", "Postfach lesen")}
              state={needs.mailbox.state}
              actions={
                needs.mailbox.state === "expired" && !noVault
                  ? reconnect
                  : needs.mailbox.state !== "ready" && scan
              }
            >
              {checks(needs.mailbox)}
            </SetupPlace>
            <SetupPlace
              {...place}
              target="one_click"
              title={t("Automatic unsubscribe", "Automatische Abmeldung")}
              state={needs.one_click.state}
            >
              {needs.one_click.state === "unavailable" && (
                <p className="help">
                  {t(
                    `${provider} does not show Mailroom reliably who sent a newsletter. You can still unsubscribe with a browser link or by email.`,
                    `${provider} zeigt Mailroom nicht verlässlich, wer einen Newsletter verschickt hat. Du kannst dich weiter per Browser-Link oder E-Mail abmelden.`,
                  )}
                </p>
              )}
            </SetupPlace>
            <SetupPlace
              {...place}
              target="filing"
              title={t(
                "File newsletters on arrival",
                "Newsletter beim Eingang ablegen",
              )}
              state={needs.filing.state}
              actions={
                needs.filing.state === "expired"
                  ? reconnect
                  : (needs.filing.state === "not_set_up" ||
                      needs.filing.state === "unknown") && (
                      <Action size="compact" onClick={onGoRules}>
                        {t("Set up rules", "Regeln einrichten")}
                      </Action>
                    )
              }
            >
              {checks(needs.filing)}
              {account.provider === "gmail" && (
                <>
                  <p className="help">
                    {t(
                      "You add this filter in Gmail yourself. Choose “File it” for a list in Subscriptions, and Mailroom shows you the exact filter to enter.",
                      "Diesen Filter legst du selbst in Gmail an. Wähle bei einer Liste unter „Abonnements“ die Option „Ablegen“, dann zeigt dir Mailroom den genauen Filter zum Eintragen.",
                    )}
                  </p>
                  <div className="actions">
                    <a
                      className="button compact"
                      href="https://mail.google.com/mail/#settings/filters"
                      target="_blank"
                      rel="noreferrer"
                    >
                      <ExternalLink size={14} />
                      {t("Open Gmail filters", "Gmail-Filter öffnen")}
                    </a>
                  </div>
                </>
              )}
            </SetupPlace>
            <SetupPlace
              {...place}
              target="alias_provider"
              title={t(
                "Read where SimpleLogin aliases forward",
                "Weiterleitungen von SimpleLogin lesen",
              )}
              state={needs.alias_provider.state}
              actions={
                needs.alias_provider.state !== "not_set_up" &&
                !noVault && (
                  <>
                    <Action
                      size="compact"
                      disabled={busy || running}
                      onClick={() =>
                        void run({ action: "check_alias_provider" })
                      }
                    >
                      {t("Check forwarding", "Weiterleitungen prüfen")}
                    </Action>
                    <Action
                      size="compact"
                      disabled={busy || running}
                      onClick={() => setDisconnecting(true)}
                    >
                      {t("Disconnect SimpleLogin", "SimpleLogin trennen")}
                    </Action>
                  </>
                )
              }
            >
              {checks(needs.alias_provider)}
              {(needs.alias_provider.state === "not_set_up" ||
                needs.alias_provider.state === "expired") && (
                <form
                  className="settings-form"
                  onSubmit={(e) => {
                    e.preventDefault();
                    connect();
                  }}
                >
                  <label className="field">
                    {t("SimpleLogin API key", "API-Schlüssel von SimpleLogin")}
                    <input
                      type="password"
                      autoComplete="off"
                      required
                      value={key}
                      disabled={busy || running}
                      onChange={(e) => setKey(e.target.value)}
                      aria-describedby={`${id}-key-help`}
                    />
                  </label>
                  <p className="help" id={`${id}-key-help`}>
                    {t(
                      "This key could also change and delete aliases. Mailroom only uses it to read where they forward, and stores it with your account password.",
                      "Mit diesem Schlüssel lassen sich Aliasse auch ändern und löschen. Mailroom liest damit nur, wohin sie weiterleiten, und speichert ihn bei deinem Kontopasswort.",
                    )}
                  </p>
                  <Action type="submit" disabled={busy || running}>
                    {needs.alias_provider.state === "expired"
                      ? t(
                          "Reconnect SimpleLogin",
                          "SimpleLogin erneut verbinden",
                        )
                      : t("Connect SimpleLogin", "SimpleLogin verbinden")}
                  </Action>
                </form>
              )}
            </SetupPlace>
          </div>
          {testable.length > 0 && (
            <Details
              title={t(
                "Send unsubscribe emails from your aliases",
                "Abmelde-E-Mails von deinen Aliassen senden",
              )}
              count={String(testable.length)}
              defaultOpen={
                testable.length <= 5 ||
                testable.some((a) => a.address === place.visit?.target)
              }
            >
              {!noVault && (
                <p className="help">
                  {t(
                    "An unsubscribe email must come from the address that gets the newsletter. A test message to yourself shows whether your mail server allows that.",
                    "Eine Abmelde-E-Mail muss von der Adresse kommen, die den Newsletter bekommt. Eine Testnachricht an dich selbst zeigt, ob dein Mailserver das erlaubt.",
                  )}
                </p>
              )}
              <div className="row-list">{testable.map(aliasRow)}</div>
            </Details>
          )}
        </>
      )}
      <Modal
        open={disconnecting}
        onOpenChange={(open) => !open && setDisconnecting(false)}
        title={t("Disconnect SimpleLogin?", "SimpleLogin trennen?")}
        description={t(
          "This deletes the API key from Mailroom. Forwarding records stay.",
          "Löscht den API-Schlüssel aus Mailroom. Die bisherigen Weiterleitungen bleiben gespeichert.",
        )}
      >
        <div className="dialog-actions">
          <Action onClick={() => setDisconnecting(false)}>
            {t("Cancel", "Abbrechen")}
          </Action>
          <Action
            tone="danger"
            disabled={busy}
            onClick={() =>
              void run({ action: "disconnect_alias_provider" }).finally(() =>
                setDisconnecting(false),
              )
            }
          >
            {t("Disconnect SimpleLogin", "SimpleLogin trennen")}
          </Action>
        </div>
      </Modal>
      <Modal
        open={preview !== null}
        onOpenChange={(open) => !open && !busy && setPreview(null)}
        title={t("Send test message", "Testnachricht senden")}
      >
        {preview && (
          <div className="page-stack">
            {status.synthetic && (
              <p className="help">
                {t(
                  "This is a demo with made-up mail. Mailroom sends nothing.",
                  "Das ist eine Demo mit erfundenen Mails. Mailroom sendet nichts.",
                )}
              </p>
            )}
            <dl className="facts">
              <div>
                <dt>{t("From", "Von")}</dt>
                <dd>{preview.alias}</dd>
              </div>
              <div>
                <dt>{t("To", "An")}</dt>
                <dd>{preview.to}</dd>
              </div>
              <div>
                <dt>{t("Subject", "Betreff")}</dt>
                <dd>{preview.subject}</dd>
              </div>
            </dl>
            <pre>{preview.body}</pre>
            <Details
              title={t("Exact confirmation summary", "Bestätigungsdetails")}
            >
              <p>{preview.confirmation.display}</p>
            </Details>
            <CheckField checked={confirmed} onChange={setConfirmed}>
              {t(
                "I confirm sending this one message to myself.",
                "Ich bestätige, dass diese eine Nachricht an mich gesendet wird.",
              )}
            </CheckField>
            {preview.confirmation.summary && (
              <p className="help">{dialogNote(t)}</p>
            )}
            <div className="dialog-actions">
              <Action disabled={busy} onClick={() => setPreview(null)}>
                {t("Cancel", "Abbrechen")}
              </Action>
              {status.live_writes || status.synthetic ? (
                <Action
                  tone="warning"
                  disabled={busy || !confirmed}
                  onClick={() => sendTest(preview)}
                >
                  {busy ? (
                    <Busy>
                      {preview.confirmation.summary
                        ? dialogOpen(t)
                        : t("Sending…", "Wird gesendet…")}
                    </Busy>
                  ) : (
                    t("Send test message", "Testnachricht senden")
                  )}
                </Action>
              ) : (
                // A message is approved under the live writes it was shown with.
                <Action
                  tone="warning"
                  onClick={() => {
                    setPreview(null);
                    onOpenWriteMode();
                  }}
                >
                  <ShieldAlert size={15} />
                  {t(
                    "Enable live writes to send",
                    "Live-Schreibzugriff aktivieren",
                  )}
                </Action>
              )}
            </div>
          </div>
        )}
      </Modal>
    </section>
  );
}
