import { useId, useState } from "react";
import type { ReactNode } from "react";
import { RefreshCw } from "lucide-react";
import type { AccountFiling, FilingChoice } from "../../subscriptions-api";
import type { Account } from "../../api";
import { Action, Choice, useCopy } from "../components";
import { providerName } from "../SubscriptionSetup";
import { fileInto } from "./model";

/** No folder can have this name, because no provider allows a control character. */
const NEW = "\u0000";

/** Asks where one account files the list, and says what the choice can do there. */
export function FileChoice({
  account,
  login,
  filing,
  chosen,
  busy,
  gap,
  onFile,
  onCheckRules,
}: {
  account: Account;
  login: string;
  filing: AccountFiling;
  chosen: FilingChoice;
  busy: boolean;
  /** What keeps Mailroom from changing the rules of this account. */
  gap: ReactNode;
  onFile: (choice: FilingChoice) => void;
  onCheckRules: () => void;
}) {
  const t = useCopy();
  const id = useId();
  const { folders, suggested, access } = filing;
  const { destination } = chosen;
  const known = folders.includes(destination) || destination === suggested;
  const [own, setOwn] = useState(!known);
  const [left, setLeft] = useState(false);
  const label = account.provider === "gmail";
  const at = providerName(account.provider);
  const missing = own && left && destination.trim() === "";
  return (
    <div className="filing-choice">
      <Choice
        value={own ? NEW : destination}
        disabled={busy}
        label={t(`Destination in ${login}`, `Ziel in ${login}`)}
        fieldLabel={label ? t("Label", "Label") : t("Folder", "Ordner")}
        options={[
          ...(folders.includes(suggested)
            ? []
            : [
                {
                  value: suggested,
                  label: t(`${suggested} (new)`, `${suggested} (neu)`),
                },
              ]),
          ...folders.map((folder) => ({ value: folder, label: folder })),
          {
            value: NEW,
            label: label
              ? t("Another new label…", "Anderes neues Label…")
              : t("Another new folder…", "Anderer neuer Ordner…"),
          },
        ]}
        onChange={(value) => {
          setOwn(value === NEW);
          setLeft(false);
          onFile(fileInto(filing, value === NEW ? "" : value));
        }}
      />
      {own && (
        <div className="field">
          <label htmlFor={`${id}-name`}>
            {label
              ? t("Name of the new label", "Name des neuen Labels")
              : t("Name of the new folder", "Name des neuen Ordners")}
          </label>
          <input
            id={`${id}-name`}
            value={destination}
            disabled={busy}
            aria-invalid={missing}
            aria-describedby={missing ? `${id}-missing` : undefined}
            onBlur={() => setLeft(true)}
            onChange={(e) => onFile(fileInto(filing, e.target.value))}
          />
          {missing && (
            <p className="sub-missing" id={`${id}-missing`}>
              {t("Enter a name first.", "Gib zuerst einen Namen ein.")}
            </p>
          )}
        </div>
      )}
      {access.mode === "user" && (
        <p className="help">
          {t(
            `You set up the filter in ${at} yourself. After you approve, Mailroom shows you the exact steps.`,
            `Den Filter richtest du in ${at} selbst ein. Nach deiner Freigabe zeigt dir Mailroom die genauen Schritte.`,
          )}
        </p>
      )}
      {access.mode === "mailroom" && !access.live_writes && (
        <p className="help">
          {t(
            `For now Mailroom only saves your choice. Nothing changes at ${at}.`,
            `Mailroom speichert deine Auswahl vorerst nur. Bei ${at} ändert sich nichts.`,
          )}
        </p>
      )}
      {access.mode === "mailroom" && !access.rules_current && (
        <div className="filing-unchecked">
          <p className="help">
            {t(
              "Mailroom has to read your current rules first, so that it changes none of them by mistake.",
              "Mailroom muss zuerst deine aktuellen Regeln lesen, damit es keine davon versehentlich ändert.",
            )}
          </p>
          <Action
            size="compact"
            disabled={busy}
            aria-label={t(
              `Check the rules in ${login}`,
              `Regeln in ${login} prüfen`,
            )}
            onClick={onCheckRules}
          >
            <RefreshCw size={14} aria-hidden="true" />
            {t("Check the rules", "Regeln prüfen")}
          </Action>
        </div>
      )}
      {gap}
    </div>
  );
}
