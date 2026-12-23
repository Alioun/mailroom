import type {
  FollowUp,
  SubscriptionClaim,
  SubscriptionReason,
  Suggestion,
} from "../api";
import type { Language } from "./components";
import { formatNumber } from "./format";
import type { CopyFn } from "./status-labels";

/** The sender and, when the record names it, the address that receives the mail. */
export interface Subject {
  sender: string;
  recipient?: string | null;
}

/** The receiving address as it follows a request and as it follows mail. */
interface Address {
  request: string;
  mail: string;
}

type Sentence = Record<"en" | "de", (sender: string, address: Address) => string>;

// No sentence says more than the server's claim proves. An accepted request is
// waiting, because nothing here proves that the sender removed the address.
const claims: Record<SubscriptionClaim, Sentence> = {
  acknowledged: {
    en: (sender, { request }) =>
      `Waiting for ${sender}, which acknowledged your request${request}.`,
    de: (sender, { request }) =>
      `Du wartest noch auf ${sender}, deine Anfrage${request} ist dort angekommen.`,
  },
  accepted_for_processing: {
    en: (sender, { request }) =>
      `Waiting for ${sender}, which accepted your request${request} to process it later.`,
    de: (sender, { request }) =>
      `Du wartest noch auf ${sender}, deine Anfrage${request} soll dort später bearbeitet werden.`,
  },
  redirected: {
    en: (sender, { request }) =>
      `${sender} answered with a redirect and did not confirm your request${request}.`,
    de: (sender, { request }) =>
      `${sender} hat mit einer Weiterleitung geantwortet und deine Anfrage${request} nicht bestätigt.`,
  },
  refused: {
    en: (sender, { request }) => `${sender} rejected your request${request}.`,
    de: (sender, { request }) =>
      `${sender} hat deine Anfrage${request} abgelehnt.`,
  },
  server_error: {
    en: (sender, { request }) =>
      `${sender} answered your request${request} with an error, so it may not have gone through.`,
    de: (sender, { request }) =>
      `${sender} hat auf deine Anfrage${request} mit einem Fehler geantwortet, das Ergebnis ist also offen.`,
  },
  mail_accepted: {
    en: (sender, { request }) =>
      `Waiting for ${sender}, because your mail server accepted your request${request} for delivery.`,
    de: (sender, { request }) =>
      `Du wartest noch auf ${sender}, dein Mailserver hat deine Anfrage${request} zur Zustellung angenommen.`,
  },
  mail_rejected: {
    en: (sender, { mail }) =>
      `Your mail server refused your request to stop mail from ${sender}${mail}.`,
    de: (sender, { request }) =>
      `Dein Mailserver hat deine Abmeldung von ${sender}${request} nicht angenommen.`,
  },
  sign_in_failed: {
    en: (sender, { mail }) =>
      `Mailroom could not sign in to your mail server, so it did not send your request to stop mail from ${sender}${mail}.`,
    de: (sender, { request }) =>
      `Mailroom konnte sich nicht bei deinem Mailserver anmelden und hat deine Abmeldung von ${sender}${request} nicht gesendet.`,
  },
  simulated: {
    en: (sender, { mail }) =>
      `Mailroom only simulated sending your request to stop mail from ${sender}${mail}.`,
    de: (sender, { request }) =>
      `Mailroom hat nur simuliert, deine Abmeldung von ${sender}${request} zu senden.`,
  },
  not_sent: {
    en: (sender, { mail }) =>
      `Mailroom did not send your request to stop mail from ${sender}${mail}.`,
    de: (sender, { request }) =>
      `Mailroom hat deine Abmeldung von ${sender}${request} nicht gesendet.`,
  },
  not_started: {
    en: (sender, { request }) =>
      `Your request to ${sender}${request} has not started.`,
    de: (sender, { request }) =>
      `Deine Anfrage an ${sender}${request} hat noch nicht begonnen.`,
  },
  outcome_unknown: {
    en: (sender, { mail }) =>
      `Mailroom cannot tell whether your request to stop mail from ${sender}${mail} went through, so check before you send another.`,
    de: (sender, { request }) =>
      `Mailroom weiß nicht, ob deine Abmeldung von ${sender}${request} angekommen ist, prüfe das vor einer neuen Anfrage.`,
  },
  marked_sent: {
    en: (sender, { mail }) =>
      `You marked your request to stop mail from ${sender}${mail} as sent, but Mailroom saw no final reply, so check before you send another.`,
    de: (sender, { request }) =>
      `Du hast deine Abmeldung von ${sender}${request} als gesendet vermerkt, Mailroom hat aber keine endgültige Antwort gesehen, also prüfe es vor einer neuen Anfrage.`,
  },
  marked_not_sent: {
    en: (sender, { mail }) =>
      `You marked your request to stop mail from ${sender}${mail} as not sent, but Mailroom cannot confirm that, so check before you send another.`,
    de: (sender, { request }) =>
      `Du hast deine Abmeldung von ${sender}${request} als nicht gesendet vermerkt, Mailroom kann das aber nicht bestätigen, also prüfe es vor einer neuen Anfrage.`,
  },
  link_prepared: {
    en: (sender, { mail }) =>
      `Mailroom prepared the unsubscribe link for mail from ${sender}${mail}, and you finish in your browser.`,
    de: (sender, { mail }) =>
      `Mailroom hat den Abmeldelink für Mails von ${sender}${mail} vorbereitet, den Rest erledigst du im Browser.`,
  },
  draft_prepared: {
    en: (sender, { mail }) =>
      `Mailroom prepared your request to stop mail from ${sender}${mail} as an email, so check your mail app before you create another.`,
    de: (sender, { request }) =>
      `Mailroom hat deine Abmeldung von ${sender}${request} als E-Mail vorbereitet, schau in deine Mail-App, bevor du noch eine erstellst.`,
  },
  prepared: {
    en: (sender, { mail }) =>
      `Mailroom prepared your choice for mail from ${sender}${mail}, but has not changed anything yet.`,
    de: (sender, { mail }) =>
      `Mailroom hat deine Auswahl für Mails von ${sender}${mail} vorbereitet, aber noch nichts geändert.`,
  },
  draft_opened: {
    en: (sender, { mail }) =>
      `Your mail app opened a draft of your request to stop mail from ${sender}${mail}, and sending it is up to you.`,
    de: (sender, { request }) =>
      `Deine Mail-App hat einen Entwurf für deine Abmeldung von ${sender}${request} geöffnet, senden musst du ihn selbst.`,
  },
  kept: {
    en: (sender, { mail }) => `You chose to keep mail from ${sender}${mail}.`,
    de: (sender, { mail }) =>
      `Du hast entschieden, die Mails von ${sender}${mail} zu behalten.`,
  },
  keep_cleared: {
    en: (sender, { mail }) =>
      `You chose to keep mail from ${sender}${mail} and cleared that choice later.`,
    de: (sender, { mail }) =>
      `Du wolltest die Mails von ${sender}${mail} behalten und hast das später aufgehoben.`,
  },
  rule_saved: {
    en: (sender, { mail }) =>
      `Mailroom saved a filing rule for mail from ${sender}${mail}, but has not checked whether it is active.`,
    de: (sender, { mail }) =>
      `Mailroom hat eine Regel für Mails von ${sender}${mail} gespeichert, aber nicht geprüft, ob sie aktiv ist.`,
  },
  rule_removed: {
    en: (sender, { mail }) =>
      `Mailroom removed its filing rule for mail from ${sender}${mail}, but has not checked whether it is still active.`,
    de: (sender, { mail }) =>
      `Mailroom hat die Regel für Mails von ${sender}${mail} entfernt, aber nicht geprüft, ob sie noch aktiv ist.`,
  },
};

// The exact status behind each sentence, for the history.
const names: Record<SubscriptionClaim, Record<"en" | "de", string>> = {
  acknowledged: { en: "Acknowledged", de: "Eingang bestätigt" },
  accepted_for_processing: {
    en: "Accepted for later processing",
    de: "Zur späteren Bearbeitung angenommen",
  },
  redirected: { en: "Redirected", de: "Weitergeleitet" },
  refused: { en: "Rejected", de: "Abgelehnt" },
  server_error: { en: "Error reported", de: "Fehler gemeldet" },
  mail_accepted: {
    en: "Accepted for delivery",
    de: "Zur Zustellung angenommen",
  },
  mail_rejected: {
    en: "Rejected by the mail server",
    de: "Vom Mailserver abgelehnt",
  },
  sign_in_failed: {
    en: "Not sent, sign-in failed",
    de: "Nicht gesendet, Anmeldung fehlgeschlagen",
  },
  simulated: { en: "Simulated", de: "Simuliert" },
  not_sent: { en: "Not sent", de: "Nicht gesendet" },
  not_started: { en: "Not started", de: "Noch nicht begonnen" },
  outcome_unknown: { en: "Outcome unknown", de: "Ergebnis unbekannt" },
  marked_sent: {
    en: "Marked sent by you",
    de: "Von dir als gesendet vermerkt",
  },
  marked_not_sent: {
    en: "Marked not sent by you",
    de: "Von dir als nicht gesendet vermerkt",
  },
  link_prepared: { en: "Link prepared", de: "Link vorbereitet" },
  draft_prepared: {
    en: "Draft prepared, opening not confirmed",
    de: "Entwurf vorbereitet, Öffnen nicht bestätigt",
  },
  prepared: { en: "Prepared", de: "Vorbereitet" },
  draft_opened: { en: "Draft opened", de: "Entwurf geöffnet" },
  kept: { en: "Kept", de: "Behalten" },
  keep_cleared: { en: "Keep cleared", de: "Behalten aufgehoben" },
  rule_saved: { en: "Saved locally", de: "Lokal gespeichert" },
  rule_removed: { en: "Removed locally", de: "Lokal entfernt" },
};

const followUps: Record<FollowUp, Sentence> = {
  no_request: {
    en: (sender, { mail }) =>
      `Mailroom has no record of a request to stop this list from ${sender}${mail}.`,
    de: (sender, { mail }) =>
      `Zu dieser Liste von ${sender}${mail} kennt Mailroom keine Abmeldung.`,
  },
  kept: {
    en: (sender, { mail }) =>
      `You keep mail from ${sender}${mail}, so Mailroom expects new messages.`,
    de: (sender, { mail }) =>
      `Du behältst die Mails von ${sender}${mail}, neue Mails sind also in Ordnung.`,
  },
  outcome_unknown: claims.outcome_unknown,
  acceptance_unproven: {
    en: (sender, { request }) =>
      `Nothing proves that ${sender} accepted your request${request}.`,
    de: (sender, { request }) =>
      `Es gibt keinen Beleg, dass ${sender} deine Anfrage${request} angenommen hat.`,
  },
  needs_attention: {
    en: (sender, { request }) =>
      `New mail from ${sender} arrived more than 14 days after your request${request}.`,
    de: (sender, { request }) =>
      `Von ${sender} kam mehr als 14 Tage nach deiner Anfrage${request} noch eine Mail.`,
  },
  expected_arrival: {
    en: (sender, { request }) =>
      `New mail from ${sender} arrived within 14 days of your request${request}, as expected.`,
    de: (sender, { request }) =>
      `Von ${sender} kam innerhalb von 14 Tagen nach deiner Anfrage${request} noch eine Mail, damit war zu rechnen.`,
  },
  unknown_arrival: {
    en: (sender, { request }) =>
      `Mailroom found another message from ${sender} but cannot tell whether it arrived after your request${request}.`,
    de: (sender, { request }) =>
      `Mailroom hat eine weitere Mail von ${sender} gefunden, weiß aber nicht, ob sie nach deiner Anfrage${request} ankam.`,
  },
  no_new_arrival: {
    en: (sender, { request }) =>
      `Mailroom has found no new mail on this list from ${sender} since your request${request}.`,
    de: (sender, { request }) =>
      `Mailroom hat seit deiner Anfrage${request} keine neue Mail dieser Liste von ${sender} gefunden.`,
  },
};

// Why an action did not run.
const reasons: Record<SubscriptionReason, Sentence> = {
  changed: {
    en: (sender) => `The list from ${sender} changed after your review.`,
    de: (sender) =>
      `Die Liste von ${sender} hat sich nach deiner Prüfung geändert.`,
  },
  unavailable: {
    en: (sender, { mail }) =>
      `This action is not available for mail from ${sender}${mail}.`,
    de: (sender, { mail }) =>
      `Für Mails von ${sender}${mail} geht diese Aktion nicht.`,
  },
  kept: {
    en: (sender, { mail }) =>
      `You keep this list from ${sender}${mail}, so Mailroom does not ask it to stop.`,
    de: (sender, { mail }) =>
      `Du behältst diese Liste von ${sender}${mail}, daher meldet Mailroom dich nicht ab.`,
  },
  earlier_request: {
    en: (sender, { request }) =>
      `An earlier request${request} may already have reached ${sender}, so settle that one first.`,
    de: (sender, { request }) =>
      `Eine frühere Anfrage${request} kann ${sender} schon erreicht haben, kläre sie zuerst.`,
  },
  same_list: {
    en: (sender, { mail }) =>
      `Another action already asks ${sender} to stop its mail${mail}.`,
    de: (sender, { mail }) =>
      `Eine andere Aktion meldet dich schon von den Mails von ${sender}${mail} ab.`,
  },
  account_recovering: {
    en: (sender) =>
      `Mailroom has to finish recovering an account before it can act on mail from ${sender}.`,
    de: (sender) =>
      `Mailroom muss erst ein Konto fertig wiederherstellen, bevor es bei Mails von ${sender} etwas tun kann.`,
  },
  scan_incomplete: {
    en: (sender) =>
      `Mailroom has not finished scanning the account with the mail from ${sender}.`,
    de: (sender) =>
      `Mailroom hat das Konto mit den Mails von ${sender} noch nicht vollständig erfasst.`,
  },
  live_writes_off: {
    en: (sender) =>
      `Live writes are off, so Mailroom sends nothing to ${sender}.`,
    de: (sender) =>
      `Der Live-Schreibzugriff ist aus, daher sendet Mailroom nichts an ${sender}.`,
  },
  sign_in_failed: {
    en: (sender) =>
      `Mailroom could not sign in to your mail server, so it sent nothing to ${sender}.`,
    de: (sender) =>
      `Mailroom konnte sich nicht bei deinem Mailserver anmelden und hat nichts an ${sender} gesendet.`,
  },
  server_unreachable: {
    en: (sender, { request }) =>
      `Mailroom could not reach the server for your request to ${sender}${request}.`,
    de: (sender, { request }) =>
      `Mailroom hat den Server für deine Anfrage an ${sender}${request} nicht erreicht.`,
  },
  sender_unproven: {
    en: (sender) =>
      `No test message proves that Mailroom can send from the address that gets mail from ${sender}.`,
    de: (sender) =>
      `Keine Testnachricht belegt, dass Mailroom von der Adresse senden kann, die Mails von ${sender} bekommt.`,
  },
  cancelled: {
    en: (sender, { request }) =>
      `You stopped before your request to ${sender}${request} started.`,
    de: (sender, { request }) =>
      `Du hast angehalten, bevor deine Anfrage an ${sender}${request} begonnen hat.`,
  },
  approval_expired: {
    en: (sender, { request }) =>
      `Your approval ended before your request to ${sender}${request} started.`,
    de: (sender, { request }) =>
      `Deine Freigabe ist abgelaufen, bevor deine Anfrage an ${sender}${request} begonnen hat.`,
  },
  not_saved: {
    en: (sender) =>
      `Mailroom could not save every approval, so it did nothing about mail from ${sender}.`,
    de: (sender) =>
      `Mailroom konnte nicht jede Freigabe speichern und hat deshalb bei Mails von ${sender} nichts getan.`,
  },
};

type State<S extends Suggestion["state"]> = Extract<Suggestion, { state: S }>;

const suggestions: Record<
  "suggested" | "not_suggested",
  Record<"en" | "de", (count: string, days: string) => string>
> = {
  suggested: {
    en: (count, days) =>
      `Suggested because ${count} messages from this list are unread in your inbox. They arrived in the past 90 days on ${days} different days.`,
    de: (count, days) =>
      `Vorgeschlagen, weil ${count} Mails dieser Liste ungelesen in deinem Posteingang liegen. Sie kamen in den letzten 90 Tagen an ${days} verschiedenen Tagen an.`,
  },
  not_suggested: {
    en: () =>
      "Not suggested, because the mail in your inbox does not meet the conditions for a suggestion.",
    de: () =>
      "Nicht vorgeschlagen, weil die Mails in deinem Posteingang die Bedingungen für einen Vorschlag nicht erfüllen.",
  },
};

// Why Mailroom cannot tell whether a list qualifies.
const gaps: Record<
  State<"evidence_missing">["reason"],
  Record<"en" | "de", string>
> = {
  scan_incomplete: {
    en: "Mailroom suggests no lists here until it has scanned the whole mailbox.",
    de: "Mailroom schlägt hier erst Listen vor, wenn das ganze Postfach erfasst ist.",
  },
  scan_too_old: {
    en: "Mailroom suggests lists here once you scan again, because you may have read or moved mail since the last scan.",
    de: "Mailroom schlägt hier Listen vor, sobald du das Postfach neu erfasst. Seit der letzten Erfassung kannst du Mails gelesen oder verschoben haben.",
  },
  list_unproven: {
    en: "Mailroom makes no suggestion, because too few of these messages prove which list they belong to and which address received them.",
    de: "Mailroom schlägt hier nichts vor, weil zu wenige dieser Mails belegen, zu welcher Liste sie gehören und an welche Adresse sie gingen.",
  },
  delivery_date_unknown: {
    en: "Mailroom makes no suggestion, because it does not know when some of these messages arrived.",
    de: "Mailroom schlägt hier nichts vor, weil es bei einigen Mails nicht weiß, wann sie ankamen.",
  },
  read_state_unknown: {
    en: "Mailroom makes no suggestion, because it does not know whether some of these messages are marked read.",
    de: "Mailroom schlägt hier nichts vor, weil es bei einigen Mails nicht weiß, ob sie als gelesen markiert sind.",
  },
  read_elsewhere: {
    en: "Mailroom makes no suggestion, because some messages from this list that are now outside your inbox are marked read.",
    de: "Mailroom schlägt hier nichts vor, weil einige Mails dieser Liste, die jetzt außerhalb des Posteingangs liegen, als gelesen markiert sind.",
  },
};

// What the user did earlier that keeps a list out of the suggestions.
const causes: Record<State<"left_out">["reason"], Record<"en" | "de", string>> = {
  request: {
    en: "Not suggested, because an earlier request may already have reached this list.",
    de: "Nicht vorgeschlagen, weil eine frühere Anfrage diese Liste schon erreicht haben kann.",
  },
  rule: {
    en: "Not suggested, because you saved a filing rule for this list.",
    de: "Nicht vorgeschlagen, weil du für diese Liste eine Regel gespeichert hast.",
  },
  keep: {
    en: "You keep this list. Clear Keep in the history below before you unsubscribe.",
    de: "Du behältst diese Liste. Hebe „Behalten“ unten im Verlauf auf, bevor du dich abmeldest.",
  },
  rejection: {
    en: "Not suggested, because the answer to an earlier request does not show that it was accepted. Dismiss that request in the history below to allow suggestions again.",
    de: "Nicht vorgeschlagen, weil die Antwort auf eine frühere Anfrage keine Annahme belegt. Vermerke diese Anfrage unten im Verlauf als erledigt, dann sind wieder Vorschläge möglich.",
  },
};

function say(sentence: Sentence, subject: Subject, t: CopyFn): string {
  const { sender, recipient } = subject;
  const after = (word: string) => (recipient ? ` ${word} ${recipient}` : "");
  return t(
    sentence.en(sender, { request: after("for"), mail: after("to") }),
    sentence.de(sender, { request: after("für"), mail: after("an") }),
  );
}

/** What happened to one subscription action, in one plain sentence. */
export function claimSentence(
  claim: SubscriptionClaim,
  subject: Subject,
  t: CopyFn,
): string {
  return say(claims[claim], subject, t);
}

/** The exact status of one subscription action. */
export function claimName(claim: SubscriptionClaim, t: CopyFn): string {
  return t(names[claim].en, names[claim].de);
}

/** Why Mailroom set one subscription action aside, in one plain sentence. */
export function reasonSentence(
  reason: SubscriptionReason,
  subject: Subject,
  t: CopyFn,
): string {
  return say(reasons[reason], subject, t);
}

/** What the mail since a request means, in one plain sentence. */
export function followUpSentence(
  followUp: FollowUp,
  subject: Subject,
  t: CopyFn,
): string {
  return say(followUps[followUp], subject, t);
}

/** Why Mailroom suggests a list or does not. */
export function suggestionSentence(
  suggestion: Suggestion,
  language: Language,
): string {
  switch (suggestion.state) {
    case "evidence_missing":
      return gaps[suggestion.reason][language];
    case "left_out":
      return causes[suggestion.reason][language];
    default:
      return suggestions[suggestion.state][language](
        formatNumber(suggestion.count, language),
        formatNumber(suggestion.dates.length, language),
      );
  }
}
