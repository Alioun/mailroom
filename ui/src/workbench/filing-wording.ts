/** Says in plain words what a filing rule does, where it stands and what stops it. */
import type { Account, SubscriptionReason } from "../api";
import type {
  FilingFolder,
  FilingGuide,
  FilingMethod,
  FilingObstacle,
  FilingOutcome,
  FilingPlan,
  FilingRule,
} from "../subscriptions-api";
import type { Language } from "./components";
import { formatNumber } from "./format";
import type { CopyFn } from "./status-labels";
import { destinationNow } from "./subscription-wording";
import type { Outlook } from "./subscriptions/model";
import { providerName } from "./SubscriptionSetup";

type Provider = Account["provider"];

function listed(items: string[], language: Language): string {
  return new Intl.ListFormat(language === "de" ? "de-DE" : "en-US").format(items);
}

/** Why a list cannot be filed as asked, and what the user can do. */
export function obstacleSentence(
  obstacle: FilingObstacle,
  {
    name,
    folder,
    guided = false,
  }: {
    name: string;
    folder: string;
    /** Whether the rule is a filter that Mailroom cannot see. */
    guided?: boolean;
  },
  language: Language,
): string {
  const de = language === "de";
  switch (obstacle.code) {
    case "list_unknown":
      return de
        ? "Diese Mails nennen keine eindeutige Liste, deshalb kann keine Regel sie erkennen. Lege in deinen Mail-Einstellungen eine Regel für den Absender an."
        : "These messages do not name one list, so no rule can recognize them. Add a rule for the sender in your mail settings.";
    case "relayed":
      return de
        ? "Mailroom kann Mails, die dein Alias-Dienst weiterleitet, noch nicht ablegen. Lege in deinen Mail-Einstellungen eine Regel für den Absender an."
        : "Mailroom cannot file mail that your alias service forwards yet. Add a rule for the sender in your mail settings.";
    case "recipient_unknown":
      return de
        ? `Mailroom weiß nicht sicher, welche deiner Adressen die Mails von ${name} bekommt. Erfasse das Konto nach der nächsten Mail noch einmal.`
        : `Mailroom cannot tell for sure which of your addresses gets the mail from ${name}. Scan the account again after the next message.`;
    case "receipts": {
      const count = formatNumber(obstacle.count, language);
      const one = obstacle.count === 1;
      return de
        ? `${count} ${one ? "Mail" : "Mails"} von ${name} ${one ? "sieht" : "sehen"} nach Rechnungen aus. Lass die Liste im Posteingang, damit du keine übersiehst.`
        : `${count} ${one ? "message" : "messages"} from ${name} ${one ? "looks" : "look"} like receipts. Leave the list in your inbox, so you do not miss one.`;
    }
    case "destination_invalid":
      return de
        ? "Hier kann Mailroom nicht ablegen. Wähle einen anderen Ordner oder gib einen anderen Namen ein."
        : "Mailroom cannot file mail there. Choose another folder or enter another name.";
    case "destination_missing":
      return de
        ? `Den Ordner ${folder} gibt es nicht mehr. Wähle einen anderen, oder lass ihn neu anlegen.`
        : `The folder ${folder} no longer exists. Choose another one or have it created again.`;
    case "already_active":
      if (guided)
        return de
          ? `Dein Filter sollte Mails von ${name} schon unter ${folder} ablegen. Wähle einen anderen Ordner, wenn du das ändern willst.`
          : `Your filter should already file mail from ${name} in ${folder}. Choose another folder if you want to change that.`;
      return de
        ? `Die Regel legt Mails von ${name} schon unter ${folder} ab. Wähle einen anderen Ordner, wenn du das ändern willst.`
        : `The rule already files mail from ${name} in ${folder}. Choose another folder if you want to change that.`;
    case "rules_unchecked":
      return de
        ? "Mailroom kennt deine aktuellen Regeln nicht. Lass sie prüfen und versuche es dann noch einmal."
        : "Mailroom does not know your current rules. Have them checked, then try again.";
    case "no_active_rules":
      return de
        ? "Bei deinem Anbieter läuft kein Regelskript, das Mailroom ergänzen kann. Lege in den Filterregeln deines Anbieters eine Regel an und lass die Regeln dann prüfen."
        : "Your provider runs no rule script that Mailroom can add to. Create a rule in your provider's filter settings, then have the rules checked.";
    case "rules_unsupported":
      return de
        ? "Die Regeln deines Anbieters können nicht prüfen, an wie viele Adressen eine Mail ging. Ohne das legt Mailroom nichts ab. Lege die Regel bei deinem Anbieter selbst an."
        : "Your provider's rules cannot check how many addresses a message went to, and Mailroom files nothing without that. Add the rule at your provider yourself.";
    case "edited":
      return de
        ? `Die Regel für ${name} hat sich bei deinem Anbieter geändert, und Mailroom überschreibt sie nicht. Sieh dir die Unterschiede in der Liste an.`
        : `The rule for ${name} changed at your provider, and Mailroom does not overwrite it. Look at the differences in the list.`;
    case "outcome_unknown":
      return de
        ? `Bei der letzten Änderung der Regel für ${name} kam keine Antwort. Lass die Regel erst prüfen.`
        : `The last change to the rule for ${name} got no answer. Have the rule checked first.`;
    case "nothing_to_stop":
      return de
        ? `Für ${name} gibt es keine Regel mehr, die du beenden kannst.`
        : `There is no rule for ${name} left to stop.`;
    case "already_filed":
      return de
        ? `Deine Regel „${obstacle.rule}“ legt diese Mails schon unter ${folder} ab. Du brauchst keine zweite.`
        : `Your rule “${obstacle.rule}” already files this mail in ${folder}. You need no second one.`;
    case "rule_elsewhere": {
      const place = obstacle.folder;
      if (de)
        return place
          ? `Deine Regel „${obstacle.rule}“ legt diese Mails unter ${place} ab. Mit einer Ausnahme landet nur diese Liste unter ${folder}.`
          : `Deine Regel „${obstacle.rule}“ behält diese Mails im Posteingang. Mit einer Ausnahme landet nur diese Liste unter ${folder}.`;
      return place
        ? `Your rule “${obstacle.rule}” files this mail in ${place}. An exception sends only this list to ${folder}.`
        : `Your rule “${obstacle.rule}” keeps this mail in the inbox. An exception sends only this list to ${folder}.`;
    }
    case "exception_blocked":
      return de
        ? "Eine deiner Regeln steht vor den Regeln von Mailroom, deshalb würde eine Ausnahme nicht sicher greifen. Schieb deine Regel in deinen Mail-Einstellungen hinter die von Mailroom und lass die Regeln dann prüfen."
        : "One of your rules stands before Mailroom's rules, so an exception might not take effect. Move your rule behind Mailroom's in your mail settings, then have the rules checked.";
    case "rule_behind": {
      const rules = listed(
        obstacle.rules.map((rule) => (de ? `„${rule}“` : `“${rule}”`)),
        language,
      );
      return de
        ? `Eine neue Regel könnte Mails von ${name} abfangen, für die du eigene Regeln hinter denen von Mailroom hast: ${rules}. Schieb sie in deinen Mail-Einstellungen vor die von Mailroom und lass die Regeln dann prüfen.`
        : `A new rule could take mail from ${name} that your own rules behind Mailroom's are for: ${rules}. Move them before Mailroom's in your mail settings, then have the rules checked.`;
    }
    case "unverifiable":
      if (obstacle.rule)
        return de
          ? `Mailroom kann nicht sicher sagen, was deine Regel „${obstacle.rule}“ mit diesen Mails macht. Vereinfache sie bei deinem Anbieter, oder lege die Liste dort selbst ab.`
          : `Mailroom cannot tell for sure what your rule “${obstacle.rule}” does with this mail. Simplify it at your provider, or file the list there yourself.`;
      return de
        ? "Mailroom versteht deine Regeln bei deinem Anbieter nicht vollständig und ändert deshalb nichts. Lege die Liste dort selbst ab."
        : "Mailroom does not fully understand your rules at your provider, so it changes nothing. File the list there yourself.";
  }
}

type RuleReason = Record<Language, (name: string) => string>;

/** Why a change to a filing rule did not run. */
export const ruleReasons: Record<SubscriptionReason, RuleReason> = {
  changed: {
    en: (name) =>
      `The rules or the mail from ${name} changed after your review. Check the rule again.`,
    de: (name) =>
      `Nach deiner Prüfung haben sich die Regeln oder die Mails von ${name} geändert. Prüfe die Regel noch einmal.`,
  },
  unavailable: {
    en: (name) =>
      `Mailroom could not change the rule for ${name}. Check your rules, then try again.`,
    de: (name) =>
      `Mailroom konnte die Regel für ${name} nicht ändern. Lass deine Regeln prüfen und versuche es dann noch einmal.`,
  },
  kept: {
    en: (name) => `You keep ${name}. Clear Keep before you file its mail.`,
    de: (name) =>
      `Du behältst ${name}. Hebe „Behalten“ auf, bevor du die Mails ablegst.`,
  },
  earlier_request: {
    en: (name) => `An earlier request to ${name} has no result yet. Settle it first.`,
    de: (name) =>
      `Eine frühere Anfrage an ${name} hat noch kein Ergebnis. Kläre sie zuerst.`,
  },
  same_list: {
    en: (name) => `Another action already changes the rule for ${name}.`,
    de: (name) => `Eine andere Aktion ändert die Regel für ${name} schon.`,
  },
  account_recovering: {
    en: (name) =>
      `Mailroom has to finish recovering the account before it can change the rule for ${name}.`,
    de: (name) =>
      `Mailroom muss das Konto erst fertig wiederherstellen, bevor es die Regel für ${name} ändern kann.`,
  },
  scan_incomplete: {
    en: (name) =>
      `Mailroom has not finished scanning the account with the mail from ${name}. Scan it again.`,
    de: (name) =>
      `Mailroom hat das Konto mit den Mails von ${name} noch nicht vollständig erfasst. Erfasse es noch einmal.`,
  },
  trial_pending: {
    en: () =>
      "Mailroom changes no real rule yet. That starts once these screens have been tried with invented mail.",
    de: () =>
      "Mailroom ändert noch keine echten Regeln. Das beginnt erst, wenn diese Ansicht mit erfundenen Mails erprobt ist.",
  },
  live_writes_off: {
    en: (name) =>
      `Live writes are off, so Mailroom does not change the rule for ${name}.`,
    de: (name) =>
      `Der Live-Schreibzugriff ist aus, daher ändert Mailroom die Regel für ${name} nicht.`,
  },
  sign_in_failed: {
    en: (name) =>
      `Mailroom could not sign in to your provider, so the rule for ${name} is unchanged. Check the password in the settings.`,
    de: (name) =>
      `Mailroom konnte sich nicht bei deinem Anbieter anmelden, die Regel für ${name} ist unverändert. Prüfe das Passwort in den Einstellungen.`,
  },
  server_unreachable: {
    en: (name) =>
      `Mailroom could not reach your provider to change the rule for ${name}. Try again later.`,
    de: (name) =>
      `Mailroom hat deinen Anbieter für die Regel für ${name} nicht erreicht. Versuche es später noch einmal.`,
  },
  sender_unproven: {
    en: (name) => `Mailroom cannot file mail from ${name} with this address.`,
    de: (name) =>
      `Mailroom kann Mails von ${name} mit dieser Adresse nicht ablegen.`,
  },
  cancelled: {
    en: (name) => `You stopped before Mailroom changed the rule for ${name}.`,
    de: (name) =>
      `Du hast angehalten, bevor Mailroom die Regel für ${name} geändert hat.`,
  },
  approval_expired: {
    en: (name) =>
      `Your approval ended before Mailroom changed the rule for ${name}. Check the rule again.`,
    de: (name) =>
      `Deine Freigabe ist abgelaufen, bevor Mailroom die Regel für ${name} geändert hat. Prüfe die Regel noch einmal.`,
  },
  not_saved: {
    en: (name) =>
      `Mailroom could not save every approval, so the rule for ${name} is unchanged.`,
    de: (name) =>
      `Mailroom konnte nicht jede Freigabe speichern, die Regel für ${name} ist unverändert.`,
  },
};

/** The last folder that a check found, which says nothing about now. */
const lastSeen = (rule: FilingRule, t: CopyFn) =>
  rule.installed &&
  t(
    `At the last good check the rule filed new mail in ${rule.installed.destination}.`,
    `Bei der letzten erfolgreichen Prüfung hat die Regel neue Mails unter ${rule.installed.destination} abgelegt.`,
  );

/** That the mail a rule is about no longer comes to its account. */
export function goneSentence(
  rule: FilingRule,
  name: string,
  login: string,
  t: CopyFn,
): string {
  return t(
    `Mail from ${name} to ${rule.recipient} no longer arrives in ${login}.`,
    `Mails von ${name} an ${rule.recipient} kommen in ${login} nicht mehr an.`,
  );
}

/** That the user's own rules can take some of the mail before Mailroom's rule. */
function actsFirst(first: string[] | null, language: Language): string {
  const de = language === "de";
  if (!first)
    return de
      ? "Deine eigenen Regeln können vorher einzelne Mails anders behandeln."
      : "Your own rules may treat some of the mail differently first.";
  const names = listed(first, language);
  return de
    ? `Diese Regeln laufen vorher und können einzelne Mails anders behandeln: ${names}.`
    : `These rules run first and may treat some of the mail differently: ${names}.`;
}

/** How a rule stands, as a title and what it means for the user. */
export function ruleStanding(
  rule: FilingRule,
  name: string,
  provider: Provider,
  { arrives, now, first }: Outlook,
  /** Whether Mailroom could not see the rule since its last good check. */
  unseen: boolean,
  t: CopyFn,
  language: Language,
): { title: string; text?: string } {
  const at = providerName(provider);
  const wanted = rule.destination ?? "";
  const there = rule.installed?.destination ?? rule.recorded?.destination ?? "";
  const gone = arrives === "no";
  const unproven = arrives === "unproven";
  const still = unproven
    ? t(", if any still arrives here", ", falls hier noch welche ankommen")
    : "";
  const others =
    now.state === "rule" && first?.length !== 0 && actsFirst(first, language);
  const all = (...sentences: (string | null | false | undefined)[]) =>
    sentences.filter(Boolean).join(" ") || undefined;
  const unconfirmed = t(
    `Mailroom cannot see your filters in ${at}, so this stays unconfirmed.`,
    `Mailroom sieht deine Filter in ${at} nicht, deshalb bleibt das unbestätigt.`,
  );
  const uncertain = t(
    `Mailroom does not know whether the rule for ${name} still runs.`,
    `Mailroom weiß nicht, ob die Regel für ${name} noch läuft.`,
  );
  const before = lastSeen(rule, t);
  switch (rule.status) {
    case "saved":
      return {
        title: t(
          `Your choice for ${name} is saved, but no rule runs yet.`,
          `Deine Auswahl für ${name} ist gespeichert, aber es läuft noch keine Regel.`,
        ),
        text: gone
          ? undefined
          : t(
              `New mail should go to ${wanted}${still}. Until a rule runs, nothing changes.`,
              `Neue Mails sollen unter ${wanted} landen${still}. Bis eine Regel läuft, ändert sich nichts.`,
            ),
      };
    case "active":
      return unseen
        ? { title: uncertain, text: all(before) }
        : gone
          ? {
              title: t(
                `The rule for ${name} runs, but has nothing to file.`,
                `Die Regel für ${name} läuft, hat aber nichts abzulegen.`,
              ),
            }
          : {
            title: t(
              `New mail from ${name} goes to ${wanted} and stays unread${still}.`,
              `Neue Mails von ${name} landen unter ${wanted} und bleiben ungelesen${still}.`,
            ),
            text: all(others),
          };
    case "change_pending": {
      const chosen = t(
        `You chose ${wanted}. That applies once Mailroom changes the rule at ${at}.`,
        `Du hast ${wanted} gewählt. Das gilt, sobald Mailroom die Regel bei ${at} ändert.`,
      );
      return unseen
        ? { title: uncertain, text: all(before, chosen) }
        : {
            title: gone || unproven
              ? t(
                  `The rule for ${name} still names the folder ${there}.`,
                  `Die Regel für ${name} nennt noch den Ordner ${there}.`,
                )
              : t(
                  `The rule for ${name} still files in ${there}.`,
                  `Die Regel für ${name} legt noch unter ${there} ab.`,
                ),
            text: all(others, chosen),
          };
    }
    case "stop_pending": {
      const waits = t(
        `You want to stop it, but Mailroom has not removed it at ${at} yet.`,
        `Du willst sie beenden, aber Mailroom hat sie bei ${at} noch nicht entfernt.`,
      );
      return unseen
        ? { title: uncertain, text: all(before, waits) }
        : {
            title: t(
              `The rule for ${name} still runs.`,
              `Die Regel für ${name} läuft noch.`,
            ),
            text: all(
              waits,
              !gone &&
                t(
                  `New mail goes to ${there} until then${still}.`,
                  `Neue Mails landen bis dahin unter ${there}${still}.`,
                ),
              others,
            ),
          };
    }
    case "outcome_unknown":
      return {
        title: rule.destination
          ? t(
              `Did ${at} save the rule for ${name}?`,
              `Hat ${at} die Regel für ${name} gespeichert?`,
            )
          : t(
              `Did ${at} remove the rule for ${name}?`,
              `Hat ${at} die Regel für ${name} entfernt?`,
            ),
        text: all(
          before,
          t(
            "No clear answer came back. A check only reads the rule and changes nothing.",
            "Es kam keine klare Antwort. Die Prüfung liest die Regel nur und ändert nichts.",
          ),
        ),
      };
    case "edited":
      return {
        title: t(
          `The rule for ${name} changed at ${at}.`,
          `Die Regel für ${name} hat sich bei ${at} geändert.`,
        ),
        text: t(
          `Mailroom leaves it as it is. Change it back in the settings of ${at}, or forget it here.`,
          `Mailroom lässt sie, wie sie ist. Ändere sie in den Einstellungen von ${at} zurück, oder vergiss sie hier.`,
        ),
      };
    case "missing":
      if (unseen)
        return {
          title: uncertain,
          text: t(
            `At the last good check it was gone at ${at}. Set the rule up again, or forget it here.`,
            `Bei der letzten erfolgreichen Prüfung gab es sie bei ${at} nicht mehr. Richte sie neu ein, oder vergiss sie hier.`,
          ),
        };
      return {
        title: t(
          `The rule for ${name} is gone at ${at}.`,
          `Die Regel für ${name} gibt es bei ${at} nicht mehr.`,
        ),
        text: gone
          ? t(
              "Set the rule up again, or forget it here.",
              "Richte die Regel neu ein, oder vergiss sie hier.",
            )
          : t(
              `Your other rules decide where new mail goes${still}. Set the rule up again, or forget it here.`,
              `Für neue Mails gelten deine übrigen Regeln${still}. Richte die Regel neu ein, oder vergiss sie hier.`,
            ),
      };
    case "destination_missing":
      return {
        title: t(
          `The folder ${wanted} for ${name} is gone.`,
          `Den Ordner ${wanted} für ${name} gibt es nicht mehr.`,
        ),
        text: unseen
          ? t(
              "At the last good check the rule still named it. Create the folder again, or choose another one.",
              "Bei der letzten erfolgreichen Prüfung nannte die Regel ihn noch. Leg den Ordner neu an, oder wähle einen anderen.",
            )
          : t(
              "The rule still names it. Create the folder again, or choose another one.",
              "Die Regel nennt ihn noch. Leg den Ordner neu an, oder wähle einen anderen.",
            ),
      };
    case "needs_setup":
      return {
        title: rule.guide?.previous_destination
          ? t(
              `Change your filter for ${name} in ${at}.`,
              `Ändere deinen Filter für ${name} in ${at}.`,
            )
          : t(
              `Set up the filter for ${name} in ${at}.`,
              `Richte den Filter für ${name} in ${at} ein.`,
            ),
        text: t(
          "Mailroom cannot do this for you here. Follow the steps, then say that they are done.",
          "Mailroom kann das hier nicht für dich tun. Geh die Schritte durch und vermerke dann, dass sie erledigt sind.",
        ),
      };
    case "needs_removal":
      return {
        title: t(
          `Delete the filter for ${name} in ${at}.`,
          `Lösche den Filter für ${name} in ${at}.`,
        ),
        text: gone
          ? t(
              "Follow the steps, then say that they are done.",
              "Geh die Schritte durch und vermerke dann, dass sie erledigt sind.",
            )
          : t(
              `If the filter runs, new mail goes to ${there} until then${still}. Follow the steps, then say that they are done.`,
              `Falls der Filter läuft, landen neue Mails bis dahin unter ${there}${still}. Geh die Schritte durch und vermerke dann, dass sie erledigt sind.`,
            ),
      };
    case "set_up_unverified":
      return {
        title: t(
          `You set up the filter for ${name} yourself.`,
          `Du hast den Filter für ${name} selbst eingerichtet.`,
        ),
        text: gone
          ? unconfirmed
          : `${t(
              `New mail should go to ${wanted}${still}.`,
              `Neue Mails sollten unter ${wanted} landen${still}.`,
            )} ${unconfirmed}`,
      };
    case "removed_unverified":
      return {
        title: t(
          `You deleted the filter for ${name} yourself.`,
          `Du hast den Filter für ${name} selbst gelöscht.`,
        ),
        text: unconfirmed,
      };
  }
}

/** A value to copy exactly, with a label where a step has several. */
interface GuideValue {
  label?: string;
  value: string;
}

/** One step in the provider's settings. */
export function guideStep(
  step: FilingGuide["steps"][number],
  guide: FilingGuide,
  t: CopyFn,
): { text: string; values?: GuideValue[] } {
  const gmail = guide.provider === "gmail";
  const { destination, previous_destination: previous } = guide;
  // Two filters for one list can differ in the address alone.
  const both: GuideValue[] = [
    { label: t("List", "Liste"), value: guide.list_id },
    { label: t("Receiving address", "Empfängeradresse"), value: guide.recipient },
  ];
  switch (step) {
    case "open_filter_settings":
      return {
        text: gmail
          ? t(
              "Open Gmail in your browser. Go to Settings, then “Filters and Blocked Addresses”.",
              "Öffne Gmail im Browser. Geh in die Einstellungen und dort zu „Filter und blockierte Adressen“.",
            )
          : t(
              "Open mailbox.org in your browser. Go to the mail settings, then to the filter rules.",
              "Öffne mailbox.org im Browser. Geh in die E-Mail-Einstellungen und dort zu den Filterregeln.",
            ),
      };
    case "create_destination":
      return {
        text: gmail
          ? t("Create this label:", "Leg dieses Label an:")
          : t("Create this folder:", "Leg diesen Ordner an:"),
        values: [{ value: destination }],
      };
    case "create_filter":
      return {
        text: gmail
          ? t("Create a new filter.", "Erstelle einen neuen Filter.")
          : t("Create a new rule.", "Erstelle eine neue Regel."),
      };
    case "match_list":
      if (guide.query)
        return {
          text: t(
            "Enter this under “Has the words”:",
            "Gib das unter „Enthält die Wörter“ ein:",
          ),
          values: [{ value: guide.query }],
        };
      // Gmail's search could read these values as something else.
      if (gmail)
        return {
          text: t(
            "Gmail has no safe search text for this list. Search for these two values yourself, and check that only this list appears:",
            "Für diese Liste gibt es in Gmail keinen sicheren Suchtext. Such selbst nach diesen zwei Werten und prüfe, dass nur diese Liste erscheint:",
          ),
          values: both,
        };
      return {
        text: t(
          "Add a condition: the header List-Id contains this text:",
          "Füge eine Bedingung hinzu: Die Kopfzeile List-Id enthält diesen Text:",
        ),
        values: [{ value: guide.list_id }],
      };
    case "match_recipient":
      return {
        text: t(
          "Add a second condition, and require both: the header Delivered-To contains this address:",
          "Füge eine zweite Bedingung hinzu, beide müssen zutreffen: Die Kopfzeile Delivered-To enthält diese Adresse:",
        ),
        values: [{ value: guide.recipient }],
      };
    case "file_in_destination":
      return {
        text: gmail
          ? t("Choose “Apply the label” with this label:", "Wähle „Label anwenden“ mit diesem Label:")
          : t(
              "Choose the action that files mail in this folder:",
              "Wähle die Aktion, die Mails in diesem Ordner ablegt:",
            ),
        values: [{ value: destination }],
      };
    case "skip_inbox":
      return {
        text: t(
          "Tick “Skip the Inbox (Archive it)”.",
          "Setze einen Haken bei „Posteingang überspringen (Archivieren)“.",
        ),
      };
    case "leave_unread":
      return {
        text: t(
          "Leave “Mark as read” off, so the mail stays unread.",
          "Lass „Als gelesen markieren“ aus, damit die Mails ungelesen bleiben.",
        ),
      };
    case "save_filter":
      return { text: gmail ? t("Save the filter.", "Speichere den Filter.") : t("Save the rule.", "Speichere die Regel.") };
    case "find_filter":
      return {
        text: t("Find the filter with these values:", "Such den Filter mit diesen Werten:"),
        values: [
          ...(guide.query
            ? [{ label: t("Search text", "Suchtext"), value: guide.query }]
            : both),
          {
            label: gmail ? t("Label", "Label") : t("Folder", "Ordner"),
            value: previous ?? destination,
          },
        ],
      };
    case "change_destination":
      return {
        text: previous
          ? t(
              `Change where it files mail, from ${previous} to:`,
              `Ändere, wo er die Mails ablegt. Bisher ist es ${previous}, neu ist es:`,
            )
          : t("Have it file mail here:", "Lass ihn die Mails hier ablegen:"),
        values: [{ value: destination }],
      };
    case "delete_filter":
      return { text: t("Delete it.", "Lösche ihn.") };
  }
}

const asOtherRules = (t: CopyFn) =>
  t("As your other rules say", "Wie es deine übrigen Regeln sagen");

/** What limits a place in the table. */
type Limits = Pick<Outlook, "arrives" | "first">;
/** A place in the table with everything that limits it. */
function limited(
  place: string,
  { arrives, first }: Limits,
  t: CopyFn,
  language: Language,
): string {
  const names = first && listed(first, language);
  const inMost =
    names === ""
      ? place
      : t(
          `${place}, unless one of your rules acts first${names ? `: ${names}` : ""}`,
          `${place}, außer eine deiner Regeln greift vorher${names ? `: ${names}` : ""}`,
        );
  return arrives === "unproven"
    ? t(`If it still arrives here: ${inMost}`, `Falls hier noch Mails ankommen: ${inMost}`)
    : inMost;
}
const unreadIn = (folder: string, t: CopyFn) =>
  t(`${folder}, unread`, `${folder}, ungelesen`);

/** Where the next message goes while nothing changes. */
export function nextMailNow(
  { arrives, now, first }: Outlook,
  t: CopyFn,
  language: Language,
): string {
  switch (now.state) {
    case "folder_gone":
      return t("Unclear, the folder is gone", "Unklar, der Ordner fehlt");
    case "last_seen":
      return t(
        `Unclear, at the last good check: ${now.folder}`,
        `Unklar, bei der letzten erfolgreichen Prüfung: ${now.folder}`,
      );
    case "no_answer":
      return t(
        "Unclear, the last change got no answer",
        "Unklar, auf die letzte Änderung kam keine Antwort",
      );
    case "unchecked":
      return t(
        "Unclear, Mailroom could not check your rules",
        "Unklar, Mailroom konnte deine Regeln nicht prüfen",
      );
    case "edited":
      return t(
        "Unclear, the rule changed at your provider",
        "Unklar, die Regel hat sich bei deinem Anbieter geändert",
      );
    case "other_rules":
      return limited(asOtherRules(t), { arrives, first: [] }, t, language);
    case "filter_gone":
      return limited(
        t(
          "As your other rules say, if your filter is gone",
          "Wie es deine übrigen Regeln sagen, falls dein Filter weg ist",
        ),
        { arrives, first: [] },
        t,
        language,
      );
    case "rule":
      return limited(unreadIn(now.folder, t), { arrives, first }, t, language);
    case "filter":
      return limited(
        t(
          `${now.folder}, if your filter runs`,
          `${now.folder}, falls dein Filter läuft`,
        ),
        { arrives, first: [] },
        t,
        language,
      );
    default:
      return destinationNow(now.state, t);
  }
}

/** Where a choice in the card sends the next message, before the review knows the
 * details. Nothing when the approval changes nothing at the provider. */
export function nextMailChosen(
  { arrives, change, first }: Outlook,
  destination: string | undefined,
  rule: FilingRule | undefined,
  provider: Provider,
  t: CopyFn,
  language: Language,
): string | null {
  const at = providerName(provider);
  const place = (text: string, first: Outlook["first"] = []) =>
    limited(text, { arrives, first }, t, language);
  if (change === "nothing") return null;
  if (destination) {
    if (change === "mailroom") return place(unreadIn(destination, t), first);
    // Only the user can change a rule that Mailroom wrote and lost access to.
    return rule?.installed ? null : place(onceDone(destination, at, t));
  }
  if (rule?.installed?.found.state !== "unchanged" && !rule?.recorded) return null;
  return place(
    change === "user"
      ? t(
          `As your other rules say, once you delete the filter in ${at}`,
          `Wie es deine übrigen Regeln sagen, sobald du den Filter in ${at} löschst`,
        )
      : asOtherRules(t),
  );
}
const onceDone = (folder: string, at: string, t: CopyFn) =>
  t(
    `${folder}, once you finish the steps in ${at}`,
    `${folder}, sobald du die Schritte in ${at} erledigt hast`,
  );

/** Where the plan sends the next message, or nothing when it changes nothing at the
 * provider. */
export function nextMailAfter(
  plan: FilingPlan,
  { arrives }: Pick<Outlook, "arrives">,
  provider: Provider,
  t: CopyFn,
  language: Language,
): string | null {
  const place = (text: string, first: string[] = []) =>
    limited(text, { arrives, first }, t, language);
  const folder = plan.rule?.folder;
  if (folder)
    switch (plan.step) {
      case "activate":
        return place(unreadIn(folder, t), plan.may_act_first);
      case "guide":
        return place(onceDone(folder, providerName(provider), t));
      default:
        return null;
    }
  // A saved wish and a choice that never ran leave the provider's rules alone.
  if (plan.step === "save" || plan.step === "discard") return null;
  const next = plan.next_mail;
  const to =
    next?.to === "folder"
      ? t(
          `${next.folder}, by your rule “${next.rule}”`,
          `${next.folder}, durch deine Regel „${next.rule}“`,
        )
      : next?.to === "inbox"
        ? next.may_act.length > 0
          ? t(
              `Inbox, unless one of your other rules acts: ${listed(next.may_act, language)}`,
              `Posteingang, außer eine deiner anderen Regeln greift: ${listed(next.may_act, language)}`,
            )
          : t("Inbox", "Posteingang")
        : asOtherRules(t);
  return place(
    plan.step === "guide"
      ? t(`${to}, once you delete the filter`, `${to}, sobald du den Filter löschst`)
      : to,
  );
}

/** What Mailroom does about one rule after the approval, most important first. */
export function planSentences(
  plan: FilingPlan,
  about: {
    name: string;
    recipient: string;
    login: string;
    provider: Provider;
    /** Whether the mail still arrives, because no sentence promises more than that. */
    arrives: Outlook["arrives"];
  },
  language: Language,
): string[] {
  const { name, recipient, login, provider, arrives } = about;
  const de = language === "de";
  const at = providerName(provider);
  const gone = arrives === "no";
  const { rule, installed } = plan;
  const label = provider === "gmail";
  if (!rule)
    switch (plan.step) {
      case "remove":
        return [
          de
            ? `Mailroom entfernt in ${login} die Regel, die Mails von ${name} unter ${installed?.folder} ablegt. Schon abgelegte Mails bleiben dort.`
            : `Mailroom removes the rule in ${login} that files mail from ${name} in ${installed?.folder}. Mail that was already filed stays there.`,
        ];
      case "guide":
        return [
          de
            ? `Mailroom zeigt dir, wie du den Filter für ${name} in ${login} selbst löschst.${gone ? "" : " Falls er läuft, legt er bis dahin weiter ab, was ankommt."}`
            : `Mailroom shows you how to delete the filter for ${name} in ${login} yourself.${gone ? "" : " If it runs, it keeps filing what arrives until then."}`,
        ];
      case "save":
        return [
          de
            ? `Mailroom merkt sich, dass du die Regel für ${name} in ${login} beenden willst. Bei ${at} ändert sich noch nichts.`
            : `Mailroom notes that you want to stop the rule for ${name} in ${login}. Nothing changes at ${at} yet.`,
        ];
      default:
        return [
          de
            ? `Mailroom vergisst deine gespeicherte Auswahl für ${name} in ${login}. Bei ${at} ändert sich nichts.`
            : `Mailroom forgets your saved choice for ${name} in ${login}. Nothing changes at ${at}.`,
        ];
    }
  const mail = de
    ? `neue Mails von ${name} an ${recipient}`
    : `new mail from ${name} to ${recipient}`;
  const still =
    arrives !== "unproven"
      ? ""
      : de
        ? ", falls dort noch welche ankommen"
        : ", if any still arrives there";
  const lines: string[] = [];
  if (plan.step === "activate")
    lines.push(
      de
        ? `Mailroom legt ${mail} in ${login} unter ${rule.folder} ab und lässt sie ungelesen${still}.`
        : `Mailroom files ${mail} in ${login} under ${rule.folder} and leaves it unread${still}.`,
    );
  else if (plan.step === "guide")
    lines.push(
      de
        ? `Mailroom zeigt dir die Schritte, mit denen ${at} ${mail} in ${login} unter ${rule.folder} ablegt${still}. Den Filter richtest du selbst ein.`
        : `Mailroom shows you the steps that make ${at} file ${mail} in ${login} under ${rule.folder}${still}. You set up the filter yourself.`,
    );
  else
    lines.push(
      de
        ? `Mailroom merkt sich nur, dass ${mail} in ${login} unter ${rule.folder} landen sollen${still}. Bei ${at} ändert sich noch nichts.`
        : `Mailroom only notes that ${mail} in ${login} should go to ${rule.folder}${still}. Nothing changes at ${at} yet.`,
    );
  if (gone)
    lines.push(
      de
        ? "Zurzeit kommen diese Mails dort nicht mehr an, deshalb gibt es nichts abzulegen."
        : "That mail no longer arrives there, so there is nothing to file for now.",
    );
  if (plan.step === "activate" && plan.create_folder)
    lines.push(
      de
        ? `Dafür legt Mailroom zuerst den neuen Ordner ${rule.folder} an.`
        : `Mailroom creates the new folder ${rule.folder} first.`,
    );
  if (plan.step === "guide" && plan.create_folder)
    lines.push(
      de
        ? `${label ? "Das Label" : "Den Ordner"} ${rule.folder} legst du neu an.`
        : `You create the new ${label ? "label" : "folder"} ${rule.folder}.`,
    );
  if (installed && installed.folder !== rule.folder && !gone)
    lines.push(
      plan.step === "activate"
        ? de
          ? `Bisher legt die Regel sie unter ${installed.folder} ab. Schon abgelegte Mails bleiben dort.`
          : `Until now the rule files it in ${installed.folder}. Mail that was already filed stays there.`
        : de
          ? `Falls die bisherige Regel läuft, legt sie Mails unter ${installed.folder} ab, bis du sie änderst. Schon abgelegte Mails bleiben dort.`
          : `If the earlier rule runs, it files mail in ${installed.folder} until you change it. Mail that was already filed stays there.`,
    );
  if (rule.exception)
    lines.push(
      de
        ? "Das ist eine Ausnahme: Die Regel läuft vor deinen eigenen Regeln, aber nur für diese Liste. Deine Regeln bleiben, wie sie sind."
        : "This is an exception. The rule runs before your own rules, but only for this list. Your rules stay as they are.",
    );
  if (plan.may_act_first.length > 0)
    lines.push(actsFirst(plan.may_act_first, language));
  if (plan.replaces_mute)
    lines.push(
      de
        ? "Die neue Regel ersetzt deine ältere, die diese Mails als gelesen markiert."
        : "The new rule replaces your older one, which marks this mail as read.",
    );
  return lines;
}

/** What a planned rule change does and leaves alone. */
export function filingLimit(plan: FilingPlan, t: CopyFn): string {
  if (plan.step === "discard")
    return t(
      "Mailroom forgets the choice on this Mac and changes nothing at your provider.",
      "Mailroom vergisst die Auswahl auf diesem Mac und ändert bei deinem Anbieter nichts.",
    );
  if (plan.step === "save")
    return t(
      "Mailroom saves this only on this Mac and changes nothing at your provider.",
      "Mailroom speichert das nur auf diesem Mac und ändert bei deinem Anbieter nichts.",
    );
  if (plan.step === "guide")
    return t(
      "Mailroom changes nothing at your provider and cannot check what you set up there.",
      "Mailroom ändert bei deinem Anbieter nichts und kann nicht prüfen, was du dort einstellst.",
    );
  if (plan.step === "remove")
    return t(
      "Mailroom takes out only its own rule for this list. Your other rules stay.",
      "Mailroom entfernt nur die eigene Regel für diese Liste. Deine übrigen Regeln bleiben.",
    );
  return t(
    "The rule covers only new mail of this list to this address. If your rules change before Mailroom saves it, Mailroom stops and asks again.",
    "Die Regel gilt nur für neue Mails dieser Liste an diese Adresse. Ändern sich deine Regeln, bevor Mailroom sie speichert, hält Mailroom an und fragt noch einmal.",
  );
}

/** What came of one change to a rule. */
export function outcomeName(outcome: FilingOutcome, t: CopyFn): string {
  return {
    saved: t("Saved on this Mac only", "Nur auf diesem Mac gespeichert"),
    active: t("Active at the provider", "Beim Anbieter aktiv"),
    // A choice that was only saved here ends the same way, without any rule.
    stopped: t("No rule from Mailroom is left", "Keine Regel von Mailroom übrig"),
    no_answer: t("No clear answer", "Keine klare Antwort"),
    not_run: t("Not carried out", "Nicht ausgeführt"),
    waiting: t("Not started yet", "Noch nicht begonnen"),
    recorded: t("Noted by you", "Von dir vermerkt"),
  }[outcome];
}

/** What became of the folder that a change needed. */
export function folderResult({ name, outcome }: FilingFolder, t: CopyFn): string {
  return {
    created: t(`Folder ${name} created`, `Ordner ${name} angelegt`),
    not_created: t(`Folder ${name} not created`, `Ordner ${name} nicht angelegt`),
    no_answer: t(
      `No clear answer about the new folder ${name}`,
      `Keine klare Antwort zum neuen Ordner ${name}`,
    ),
  }[outcome];
}

/** What a change to a rule was about. */
export function changeName(
  method: FilingMethod,
  destination: string | null,
  t: CopyFn,
): string {
  if (method === "stop_filing" || !destination)
    return t("Stop filing", "Nicht mehr ablegen");
  return t(`File in ${destination}`, `Unter ${destination} ablegen`);
}
