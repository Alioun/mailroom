import type {
  FollowUp,
  SubscriptionClaim,
  SubscriptionReason,
  Suggestion,
} from "../api";
import type { SharedWithheld, UnsubscribeMethod } from "../subscriptions-api";
import type { Language } from "./components";
import { ruleReasons } from "./filing-wording";
import { formatNumber, formatShortDate, formatTime, pluralCount } from "./format";
import type { CopyFn } from "./status-labels";

/** The sender and, when the record names it, the address that receives the mail. */
export interface Subject {
  sender: string;
  recipient?: string | null;
  /** Whether the action changes a rule at the provider and asks the sender nothing. */
  rule?: boolean;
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
  reached_inbox: {
    en: (sender, { mail }) =>
      `New mail from ${sender}${mail} is in your inbox although you saved a filing rule for it.`,
    de: (sender, { mail }) =>
      `Neue Mails von ${sender}${mail} liegen im Posteingang, obwohl du eine Regel dafür gespeichert hast.`,
  },
  filed: {
    en: (sender, { request }) =>
      `${sender} still writes after your request${request}, and you saved a filing rule for that mail.`,
    de: (sender, { request }) =>
      `${sender} schreibt nach deiner Anfrage${request} weiter, und du hast für diese Mails eine Regel gespeichert.`,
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
  trial_pending: {
    en: () =>
      "Mailroom sends no real request and changes no real rule yet. That starts once these screens have been tried with invented mail.",
    de: () =>
      "Mailroom verschickt noch keine echten Anfragen und ändert keine echten Regeln. Das beginnt erst, wenn diese Ansicht mit erfundenen Mails erprobt ist.",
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

// Why there is no request for an address that forwards to several accounts, and
// what the user can do. The screen says beside it which request is missing.
const withholdings: Record<
  SharedWithheld,
  Record<"en" | "de", (alias: string) => string>
> = {
  not_connected: {
    en: (alias) =>
      `Mailroom cannot check which mailboxes ${alias} forwards to, so connect SimpleLogin if the address comes from there.`,
    de: (alias) =>
      `Mailroom kann nicht prüfen, an welche Postfächer ${alias} weiterleitet, also verbinde SimpleLogin, falls die Adresse von dort stammt.`,
  },
  check_failed: {
    en: (alias) =>
      `Mailroom could not check where ${alias} forwards, so check the forwarding again in the settings.`,
    de: (alias) =>
      `Mailroom konnte nicht prüfen, wohin ${alias} weiterleitet, also prüfe die Weiterleitungen in den Einstellungen noch einmal.`,
  },
  check_too_old: {
    en: (alias) =>
      `Mailroom last checked more than a day ago where ${alias} forwards, so check the forwarding again in the settings.`,
    de: (alias) =>
      `Mailroom hat vor mehr als einem Tag geprüft, wohin ${alias} weiterleitet, also prüfe die Weiterleitungen in den Einstellungen noch einmal.`,
  },
  not_listed: {
    en: (alias) =>
      `Your SimpleLogin account does not list ${alias}, so Mailroom can check it only after you connect the account that owns it.`,
    de: (alias) =>
      `Dein SimpleLogin-Konto kennt ${alias} nicht, also kann Mailroom die Adresse erst prüfen, wenn du das passende Konto verbindest.`,
  },
  records_disagree: {
    en: (alias) =>
      `The last checks name different mailboxes for ${alias}, so check the forwarding again in every account that is connected to SimpleLogin.`,
    de: (alias) =>
      `Die letzten Prüfungen nennen für ${alias} verschiedene Postfächer, also prüfe die Weiterleitungen in jedem Konto, das mit SimpleLogin verbunden ist, noch einmal.`,
  },
  one_account: {
    en: (alias) =>
      `${alias} no longer forwards to more than one of your accounts, so you can unsubscribe as from any other list.`,
    de: (alias) =>
      `${alias} leitet nicht mehr an mehrere deiner Konten weiter, also kannst du dich wie bei jeder anderen Liste abmelden.`,
  },
  forwarding_changed: {
    en: (alias) =>
      `The forwarding of ${alias} changed, so scan again once every account it reaches has new mail from this list.`,
    de: (alias) =>
      `Die Weiterleitung von ${alias} hat sich geändert, also erfasse neu, sobald jedes Konto dahinter eine neue Mail dieser Liste hat.`,
  },
  delivery_unproven: {
    en: (alias) =>
      `Not every account has mail that proves this list comes through ${alias}, so scan again after new mail.`,
    de: (alias) =>
      `Nicht jedes Konto hat Mails, die belegen, dass diese Liste über ${alias} kommt, also erfasse nach neuen Mails noch einmal.`,
  },
  account_recovering: {
    en: (alias) =>
      `An account that ${alias} reaches is still being recovered, so finish that and scan it again.`,
    de: (alias) =>
      `Ein Konto hinter ${alias} wird noch wiederhergestellt, also schließe das ab und erfasse es neu.`,
  },
  scan_incomplete: {
    en: (alias) =>
      `Mailroom has not scanned all mail of an account that ${alias} reaches, so finish that scan first.`,
    de: (alias) =>
      `Mailroom hat ein Konto hinter ${alias} noch nicht vollständig erfasst, also hole das zuerst nach.`,
  },
  kept: {
    en: (alias) =>
      `An account that ${alias} reaches keeps this list, so clear Keep there before you unsubscribe.`,
    de: (alias) =>
      `Ein Konto hinter ${alias} behält diese Liste, also hebe „Behalten“ dort auf, bevor du dich abmeldest.`,
  },
  earlier_request: {
    en: (alias) =>
      `An earlier request for ${alias} may already have arrived, so settle that one first.`,
    de: (alias) =>
      `Eine frühere Anfrage für ${alias} kann schon angekommen sein, also kläre sie zuerst.`,
  },
  no_method: {
    en: (alias) =>
      `This mail names no request for ${alias} that Mailroom can check, so unsubscribe on the sender's site.`,
    de: (alias) =>
      `Diese Mails nennen keine Anfrage für ${alias}, die Mailroom prüfen kann, also melde dich auf der Seite des Absenders ab.`,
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
    en: "You keep this list. Clear Keep before you unsubscribe.",
    de: "Du behältst diese Liste. Hebe „Behalten“ auf, bevor du dich abmeldest.",
  },
  rejection: {
    en: "Not suggested, because the answer to an earlier request does not show that it was accepted. Dismiss that request to allow suggestions again.",
    de: "Nicht vorgeschlagen, weil die Antwort auf eine frühere Anfrage keine Annahme belegt. Vermerke diese Anfrage als erledigt, dann sind wieder Vorschläge möglich.",
  },
};

/** Joins names the way each language writes a list. */
export function listed(items: string[], language: Language): string {
  return new Intl.ListFormat(language === "de" ? "de-DE" : "en-US").format(items);
}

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
  if (subject.rule) {
    const { en, de } = ruleReasons[reason];
    return t(en(subject.sender), de(subject.sender));
  }
  return say(reasons[reason], subject, t);
}

/** Why there is no request for `alias`, and what the user can do. */
export function withheldSentence(
  code: SharedWithheld,
  alias: string,
  language: Language,
): string {
  return withholdings[code][language](alias);
}

/** Why Mailroom offers no unsubscribe link for relayed mail. */
export function relayLinkSentence(alias: string, t: CopyFn): string {
  return t(
    `This mail names only a link of your alias service that can switch ${alias} off, so unsubscribe on the sender's site or add a rule in your mail settings.`,
    `Diese Mails nennen nur einen Link deines Alias-Dienstes, der ${alias} abschalten kann, also melde dich auf der Seite des Absenders ab oder lege in deinen Mail-Einstellungen eine Regel an.`,
  );
}

/** That an alias has no mailbox behind it, so its mail already goes nowhere. */
export function forwardsNowhere(alias: string, t: CopyFn): string {
  return t(
    `${alias} currently forwards to nobody.`,
    `${alias} leitet zurzeit an niemanden weiter.`,
  );
}

/** The one address behind a shared request, with everyone it reaches. */
export interface SharedReach {
  alias: string;
  accounts: string[];
  /** Mailboxes that belong to no connected account. */
  others: string[];
}

/** What one request for a shared address stops. */
export function sharedSentence(
  { alias, accounts, others }: SharedReach,
  language: Language,
): string {
  const where = listed(accounts, language);
  const readers = listed(others, language);
  return language === "de"
    ? `Der Absender kennt nur ${alias}, deshalb beendet eine Anfrage die Liste in ${where}${readers && ` und für alle, die ${readers} lesen`}.`
    : `The sender knows only ${alias}, so one request stops the list in ${where}${readers && ` and for everyone who reads ${readers}`}.`;
}

/** Whom a request for a shared address counts for. */
export function sharedRequestSentence(
  { alias, accounts, others }: SharedReach,
  language: Language,
): string {
  const where = listed(accounts, language);
  const readers = listed(others, language);
  return language === "de"
    ? `Deine Anfrage für ${alias} gilt für ${where}${readers && ` und für alle, die ${readers} lesen`}.`
    : `Your request for ${alias} covers ${where}${readers && ` and everyone who reads ${readers}`}.`;
}

/** That a saved Keep does not hold the request back, before the user approves it. */
export function liftedKeepSentence(
  accounts: string[],
  alias: string,
  language: Language,
): string {
  const where = listed(accounts, language);
  return language === "de"
    ? `Du behältst diese Liste in ${where}, aber ${alias} leitet nicht mehr dorthin weiter. „Behalten“ hält die Anfrage deshalb nicht auf.`
    : `You keep this list in ${where}, but ${alias} no longer forwards there. That Keep does not hold the request back.`;
}

/** What each account noted about one request, while they disagree. */
export function versionsSentence(
  versions: { account: string; claim: SubscriptionClaim }[],
  t: CopyFn,
): string {
  const each = versions
    .map((v) => `${v.account}: ${claimName(v.claim, t)}`)
    .join(", ");
  return t(
    `Your accounts noted different results. ${each}.`,
    `Deine Konten haben verschiedene Ergebnisse festgehalten. ${each}.`,
  );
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

/** What a problem asks of the user, and what helps them decide. */
interface Question {
  title: string;
  advice: string;
}

/** What a list asks the user about: a request, or the mail that came after it. */
export type Topic = SubscriptionClaim | "late" | "reached_inbox";

type AskedClaim =
  | "outcome_unknown"
  | "refused"
  | "server_error"
  | "redirected"
  | "not_sent"
  | "mail_rejected"
  | "sign_in_failed"
  | "link_prepared"
  | "draft_prepared"
  | "draft_opened";

const ownSite = {
  en: "Finishing on the sender's own site is the surest way.",
  de: "Am sichersten meldest du dich direkt auf der Seite des Absenders ab.",
};
const cannotSee = {
  en: "Mailroom cannot see whether you did. Dismiss this once it is done.",
  de: "Mailroom kann nicht sehen, ob du es getan hast. Vermerke es danach als erledigt.",
};
const unsent = {
  en: "Your request did not go out.",
  de: "Deine Anfrage ist nicht rausgegangen.",
};
const sendDraft = {
  en: "Send the draft in your mail app.",
  de: "Sende den Entwurf in deiner Mail-App.",
};

const questions: Record<
  AskedClaim | "late" | "reached_inbox",
  Record<"en" | "de", (name: string) => [title: string, advice: string]>
> = {
  outcome_unknown: {
    en: (name) => [
      `Did ${name} get your request?`,
      "No clear answer came back. Look for a message that confirms it, or check on the sender's site. Asking again before you know could repeat the request.",
    ],
    de: (name) => [
      `Ist deine Anfrage bei ${name} angekommen?`,
      "Es kam keine klare Antwort. Such nach einer Mail, die das bestätigt, oder sieh auf der Seite des Absenders nach. Eine neue Anfrage könnte die erste wiederholen.",
    ],
  },
  refused: {
    en: (name) => [
      `${name} refused the request.`,
      `Mail will keep arriving. ${ownSite.en}`,
    ],
    de: (name) => [
      `${name} hat die Anfrage abgelehnt.`,
      `Es kommen weiter Mails. ${ownSite.de}`,
    ],
  },
  server_error: {
    en: (name) => [
      `${name} answered with an error.`,
      `Your request may not have gone through. ${ownSite.en}`,
    ],
    de: (name) => [
      `${name} hat mit einem Fehler geantwortet.`,
      `Deine Anfrage hat vielleicht nichts bewirkt. ${ownSite.de}`,
    ],
  },
  redirected: {
    en: (name) => [
      `${name} did not confirm the request.`,
      `It pointed to another page instead. ${ownSite.en}`,
    ],
    de: (name) => [
      `${name} hat die Anfrage nicht bestätigt.`,
      `Die Antwort verwies auf eine andere Seite. ${ownSite.de}`,
    ],
  },
  not_sent: {
    en: (name) => [unsent.en, `Nothing reached ${name}. You can check it again.`],
    de: (name) => [
      unsent.de,
      `Bei ${name} ist nichts angekommen. Du kannst sie noch einmal prüfen.`,
    ],
  },
  mail_rejected: {
    en: () => [unsent.en, "Your mail server refused the email."],
    de: () => [unsent.de, "Dein Mailserver hat die E-Mail abgelehnt."],
  },
  sign_in_failed: {
    en: () => [unsent.en, "Mailroom could not sign in to your mail server."],
    de: () => [
      unsent.de,
      "Mailroom konnte sich nicht bei deinem Mailserver anmelden.",
    ],
  },
  link_prepared: {
    en: (name) => [`Finish on the site of ${name}.`, cannotSee.en],
    de: (name) => [
      `Melde dich auf der Seite von ${name} ab.`,
      cannotSee.de,
    ],
  },
  draft_prepared: {
    en: () => [sendDraft.en, cannotSee.en],
    de: () => [sendDraft.de, cannotSee.de],
  },
  draft_opened: {
    en: () => [sendDraft.en, cannotSee.en],
    de: () => [sendDraft.de, cannotSee.de],
  },
  late: {
    en: (name) => [
      `${name} is still sending after 14 days.`,
      `It accepted your request, but the mail should have stopped by now. ${ownSite.en}`,
    ],
    de: (name) => [
      `${name} schreibt dir nach 14 Tagen immer noch.`,
      `Deine Anfrage wurde angenommen, inzwischen sollte keine Mail mehr kommen. ${ownSite.de}`,
    ],
  },
  reached_inbox: {
    en: (name) => [
      `New mail from ${name} is in your inbox.`,
      "You saved a filing rule for this list. Check whether your rules run at your provider. This stays here until the new mail has left your inbox.",
    ],
    de: (name) => [
      `Neue Mails von ${name} liegen im Posteingang.`,
      "Du hast für diese Liste eine Regel gespeichert. Prüfe, ob deine Regeln bei deinem Anbieter laufen. Das bleibt hier stehen, bis die neuen Mails nicht mehr im Posteingang liegen.",
    ],
  },
};

/** What a list that needs attention asks the user. */
export function question(
  about: Topic,
  name: string,
  language: Language,
): Question | null {
  if (!(about in questions)) return null;
  const [title, advice] = questions[about as AskedClaim][language](name);
  return { title, advice };
}

/** That nothing is left to do, and what would change that. A filing rule in
 * every account leaves only the mail that still reaches the inbox. */
export function doneSentence(
  from: number | null,
  filed: boolean,
  noMail: boolean,
  language: Language,
): string {
  if (noMail)
    return language === "de"
      ? "Du bist erst mal fertig. Bei der letzten Erfassung gab es keine Mails dieser Liste."
      : "You're done for now. This list had no mail in your last scan.";
  const date = from === null ? "" : formatShortDate(from, language);
  if (date && filed)
    return language === "de"
      ? "Du bist erst mal fertig. Landet trotz der Regel eine neue Mail im Posteingang, steht diese Liste unter „Braucht dich“."
      : "You're done for now. If new mail reaches your inbox despite the rule, this list moves to Needs attention.";
  if (language === "de")
    return date
      ? `Du bist erst mal fertig. Kommt nach dem ${date} noch eine Mail, steht diese Liste unter „Braucht dich“.`
      : "Du bist erst mal fertig. Mailroom kann hier aber nicht auf neue Mails achten, weil sie keine Liste nennen.";
  return date
    ? `You're done for now. A new message after ${date} moves this list to Needs attention.`
    : "You're done for now. Mailroom cannot watch for new mail here, because the messages do not name their list.";
}

/** How much mail of a list one account gets, and how much of it is unread. */
export function readSentence(
  mail: { count: number; unread: number | null },
  language: Language,
): string {
  const count = pluralCount(
    mail.count,
    language,
    "message in 12 months",
    "messages in 12 months",
    "Mail in 12 Monaten",
    "Mails in 12 Monaten",
  );
  if (mail.unread === null) return `${count}.`;
  if (mail.unread === mail.count && mail.count > 0)
    return language === "de" ? `${count}, alle ungelesen.` : `${count}, all unread.`;
  const unread = formatNumber(mail.unread, language);
  return language === "de"
    ? `${count}, ${unread} ungelesen.`
    : `${count}, ${unread} unread.`;
}

/** Where the next message goes while nothing changes. */
export function destinationNow(
  now: "inbox" | "filed" | "unknown" | "earlier" | "gone",
  t: CopyFn,
): string {
  return {
    inbox: t("Inbox", "Posteingang"),
    filed: t(
      "Your filing rule is saved. Mailroom cannot confirm that your provider runs it.",
      "Deine Regel ist gespeichert. Mailroom kann nicht bestätigen, dass dein Anbieter sie ausführt.",
    ),
    unknown: t("As before", "Wie bisher"),
    earlier: t("Inbox so far", "Bisher im Posteingang"),
    gone: t("No longer arrives here", "Kommt hier nicht mehr an"),
  }[now];
}

/** Where the next message goes after the user approves `method`, or nothing when
 * that changes nothing. `unsure` says that it may not arrive here any more. */
export function destinationAfter(
  method: UnsubscribeMethod,
  name: string,
  folder: string,
  unsure: boolean,
  t: CopyFn,
): string | null {
  const still = unsure
    ? t(", if it still arrives here", ", falls hier noch Mails ankommen")
    : "";
  switch (method) {
    case "one_click":
    case "local_mail":
      return t(
        `Stops once ${name} acts${still}`,
        `Endet, sobald ${name} reagiert${still}`,
      );
    case "browser_preparation":
      return t(
        `Stops once you finish on the site of ${name}${still}`,
        `Endet, sobald du dich auf der Seite von ${name} abmeldest${still}`,
      );
    case "mail_app_preparation":
      return t(
        "Changes only after you send the draft",
        "Ändert sich erst, wenn du den Entwurf sendest",
      );
    case "mute":
      return t(
        `${folder}, marked read, once your provider runs the rule`,
        `${folder}, als gelesen markiert, sobald dein Anbieter die Regel ausführt`,
      );
    case "remove_mute":
      return t("As your other rules say", "Wie es deine übrigen Regeln sagen");
    case "keep":
    case "retirement_preparation":
      return null;
  }
}

/** What a planned action does and leaves alone, for the approval. */
export function limitSentence(method: UnsubscribeMethod, t: CopyFn): string {
  return {
    one_click: t(
      "Mailroom sends one request to this server and follows no redirect. The answer does not prove that the sender removes you. You cannot take the request back.",
      "Mailroom schickt eine einzige Anfrage an diesen Server und folgt keiner Weiterleitung. Die Antwort belegt nicht, dass der Absender dich austrägt. Du kannst die Anfrage nicht zurücknehmen.",
    ),
    local_mail: t(
      "Mailroom sends this email once. Delivery does not prove that the sender removes you. You cannot take the email back.",
      "Mailroom sendet diese E-Mail einmal. Die Zustellung belegt nicht, dass der Absender dich austrägt. Du kannst die E-Mail nicht zurücknehmen.",
    ),
    browser_preparation: t(
      "Mailroom only shows you the link and does not open it.",
      "Mailroom zeigt dir den Link nur und öffnet ihn nicht.",
    ),
    mail_app_preparation: t(
      "Mailroom opens a draft with these details in Apple Mail. It goes out only when you send it.",
      "Mailroom öffnet in Apple Mail einen Entwurf mit diesen Angaben. Er geht erst raus, wenn du ihn sendest.",
    ),
    retirement_preparation: t(
      "Mailroom only saves this note. The address and its alias keep working.",
      "Mailroom speichert nur diese Notiz. Die Adresse und ihr Alias funktionieren weiter.",
    ),
    mute: t(
      "The rule covers only new mail of this list to this address. Mailroom does not deploy it now, and invoices are copied as before.",
      "Die Regel gilt nur für neue Mails dieser Liste an diese Adresse. Mailroom stellt sie jetzt nicht bereit, und Rechnungen werden wie bisher kopiert.",
    ),
    remove_mute: t(
      "Mailroom deletes only the rule it saved for this list. Mail that was already filed stays filed and marked read.",
      "Mailroom löscht nur die Regel, die es für diese Liste gespeichert hat. Schon abgelegte Mails bleiben abgelegt und als gelesen markiert.",
    ),
    keep: t(
      "Mailroom saves your choice for this list and sends nothing.",
      "Mailroom speichert deine Wahl für diese Liste und sendet nichts.",
    ),
  }[method];
}

/** Why the page alone cannot approve a request. */
export function dialogNote(t: CopyFn): string {
  return t(
    "macOS then asks you once more in its own dialog, because this acts outside this Mac. Nothing happens before you approve there.",
    "macOS fragt danach noch einmal in einem eigenen Dialog nach, weil Mailroom auch außerhalb dieses Macs etwas ändert. Vor deiner Freigabe dort passiert nichts.",
  );
}
/** While the dialog waits, or right after the user approved in it. */
export function dialogOpen(t: CopyFn): string {
  return t("Waiting for the macOS dialog…", "Warten auf den macOS-Dialog…");
}

/** One approved effect on a list, with every account it covers. */
export interface Effect {
  method: UnsubscribeMethod;
  /** Nobody gets the mail when a stop names no account. */
  accounts: string[];
  /** Nothing proves who gets the mail now, so `accounts` had it until now. */
  unproven: boolean;
  /** How many actions have this effect. Each one is a rule when it files mail. */
  actions: number;
  /** Mailboxes of no connected account that the request reaches too. */
  others: string[];
  recipient: string;
  /** The folder for a filing rule. */
  destination: string | null;
  /** The sender of a request by email. */
  from: string | null;
}

/** That nothing proves who gets the mail of an address now. */
export function forwardingUnknownNote(language: Language): string {
  return language === "de"
    ? "Mailroom kann nicht prüfen, wer sie jetzt bekommt."
    : "Mailroom cannot check who gets it now.";
}

/** Where the mail of one address arrived, while nothing proves who gets it now. */
export function arrivedSentence(accounts: string[], language: Language): string {
  const where = listed(accounts, language);
  const arrived =
    language === "de"
      ? `Die Mails kamen bisher in ${where} an.`
      : `Its mail has arrived in ${where} so far.`;
  return `${arrived} ${forwardingUnknownNote(language)}`;
}

/** What Mailroom does about one list after the approval. */
export function effectSentence(
  effect: Effect,
  name: string,
  language: Language,
): string {
  const { method, recipient, destination, from } = effect;
  const where = listed(effect.accounts, language);
  const one = effect.actions === 1;
  const n = formatNumber(effect.actions, language);
  const readers = listed(effect.others, language);
  const reaches =
    effect.unproven
      ? {
          en: `which has arrived in ${where} so far`,
          de: `Sie kamen bisher in ${where} an.`,
        }
      : where
        ? { en: `which reaches ${where}`, de: `Sie kommen in ${where} an.` }
        : {
            en: "which currently forwards to nobody",
            de: "Die Adresse leitet zurzeit an niemanden weiter.",
          };
  const link =
    effect.unproven
      ? `That mail has arrived in ${where} so far`
      : where
        ? `That mail reaches ${where}`
        : "The address currently forwards to nobody";
  const en: Record<UnsubscribeMethod, string> = {
    one_click: `Mailroom asks ${name} with one click to stop its mail to ${recipient}, ${reaches.en}.`,
    local_mail: `Mailroom emails ${name} from ${from} and asks it to stop its mail to ${recipient}, ${reaches.en}.`,
    browser_preparation: `Mailroom shows you the unsubscribe link of ${name}, and you stop its mail to ${recipient} yourself. ${link}.`,
    mail_app_preparation: `Mailroom opens a draft to ${name} in your mail app, and you send it yourself. It is about the mail to ${recipient}, ${reaches.en}.`,
    mute: `Mailroom saves ${one ? "a rule" : `${n} rules`} in ${where}. Once your provider runs ${one ? "it" : "them"}, new mail from ${name} goes to ${destination} and is marked read.`,
    remove_mute: `Mailroom deletes its ${one ? "filing rule" : `${n} filing rules`} for ${name} in ${where}.`,
    keep: `Mailroom notes that you keep ${name} in ${where}. Its mail arrives as before.`,
    retirement_preparation: `Mailroom notes in ${where} that you want to give up ${recipient}. The address keeps working.`,
  };
  const de: Record<UnsubscribeMethod, string> = {
    one_click: `Mailroom bittet ${name} mit einem Klick, keine Mails mehr an ${recipient} zu schicken. ${reaches.de}`,
    local_mail: `Mailroom schreibt ${name} von ${from} aus eine E-Mail und bittet darum, keine Mails mehr an ${recipient} zu schicken. ${reaches.de}`,
    browser_preparation: `Mailroom zeigt dir den Abmeldelink von ${name}, und du beendest die Mails an ${recipient} selbst. ${reaches.de}`,
    mail_app_preparation: `Mailroom öffnet in deiner Mail-App einen Entwurf an ${name}, und du sendest ihn selbst. Es geht um die Mails an ${recipient}. ${reaches.de}`,
    mute: `Mailroom speichert in ${where} ${one ? "eine Regel" : `${n} Regeln`}. Sobald dein Anbieter sie ausführt, ${one ? "legt sie" : "legen sie"} neue Mails von ${name} unter ${destination} ab und ${one ? "markiert" : "markieren"} sie als gelesen.`,
    remove_mute: `Mailroom löscht in ${where} ${one ? "die Regel" : `${n} Regeln`} für ${name}.`,
    keep: `Mailroom merkt sich, dass du ${name} in ${where} behältst. Die Mails kommen weiter wie bisher an.`,
    retirement_preparation: `Mailroom merkt sich in ${where}, dass du ${recipient} aufgeben willst. Die Adresse funktioniert weiter.`,
  };
  const sentence = (language === "de" ? de : en)[method];
  if (effect.unproven)
    return `${sentence} ${forwardingUnknownNote(language)}`;
  if (!readers) return sentence;
  const byLink = method === "browser_preparation";
  return language === "de"
    ? `${sentence} ${byLink ? "Der Link" : "Die Anfrage"} gilt auch für alle, die ${readers} lesen.`
    : `${sentence} The ${byLink ? "link" : "request"} also covers everyone who reads ${readers}.`;
}

/** The numbers that describe a batch. */
interface BatchCount {
  running: boolean;
  total: number;
  /** Actions that ended, whatever the result. */
  ended: number;
  /** Ended actions that need the user. */
  problems: number;
  /** Requests that have not gone out and wait for a decision. */
  left: number;
}

/** How far a batch is. */
export function batchTitle(count: BatchCount, language: Language): string {
  const n = (value: number) => formatNumber(value, language);
  const de = language === "de";
  if (count.running)
    return de
      ? `Mailroom arbeitet, ${n(count.ended)} von ${n(count.total)} erledigt`
      : `Working, ${n(count.ended)} of ${n(count.total)} handled`;
  if (count.left > 0)
    return de
      ? `${n(count.left)} von ${n(count.total)} noch offen`
      : `${n(count.left)} of ${n(count.total)} still to do`;
  const done = count.ended - count.problems;
  if (count.problems > 0)
    return de
      ? `${n(done)} erledigt, ${n(count.problems)} ${count.problems === 1 ? "braucht" : "brauchen"} dich`
      : `${n(done)} done, ${n(count.problems)} ${count.problems === 1 ? "needs" : "need"} you`;
  return de ? "Alles erledigt" : "All done";
}

/** The time of day, with the date unless it is today. */
function moment(at: number, language: Language): string {
  const date = formatShortDate(at, language);
  const today = date === formatShortDate(Date.now() / 1000, language);
  const time = formatTime(at, language);
  if (language === "de")
    return today ? `um ${time} Uhr` : `am ${date} um ${time} Uhr`;
  return today ? `at ${time}` : `on ${date} at ${time}`;
}

/** Why a batch has open requests, and whether its approval still holds. */
export function openBatchSentence(
  batch: {
    approvedAt: number;
    approvalEndsAt: number;
    cancelled: boolean;
    /** The open requests. */
    open: number;
    /** The open requests that can still go out as the user approved them. */
    going: number;
  },
  language: Language,
): string {
  const de = language === "de";
  const minutes = formatNumber(
    Math.round((batch.approvalEndsAt - batch.approvedAt) / 60),
    language,
  );
  const approved = de
    ? `Du hast das ${moment(batch.approvedAt, language)} freigegeben.`
    : `You approved this ${moment(batch.approvedAt, language)}.`;
  const limit = de
    ? `Eine Freigabe gilt nur ${minutes} Minuten, weil sich Mails und Regeln ändern können.`
    : `An approval lasts only ${minutes} minutes, because mail and rules can change.`;
  if (batch.going > 0) {
    const end = formatTime(batch.approvalEndsAt, language);
    const [going, open] = [batch.going, batch.open].map((n) =>
      formatNumber(n, language),
    );
    const one = batch.going === 1;
    const rest =
      batch.going === batch.open
        ? de
          ? `Der Rest kann bis ${end} Uhr so rausgehen, wie du ihn freigegeben hast.`
          : `The rest can go out as you approved it until ${end}.`
        : de
          ? `${going} von ${open} ${one ? "kann" : "können"} bis ${end} Uhr so rausgehen, wie du es freigegeben hast. Was sich geändert hat, prüfst du noch einmal.`
          : `${going} of ${open} can go out as you approved ${one ? "it" : "them"} until ${end}. Check again what has changed.`;
    return de
      ? `Mailroom wurde unterbrochen. ${approved} ${rest} ${limit}`
      : `Mailroom was interrupted. ${approved} ${rest} ${limit}`;
  }
  const why = batch.cancelled
    ? de
      ? "Du hast angehalten. Was erledigt ist, bleibt so, der Rest ist nicht rausgegangen."
      : "You stopped here. What was done stays done, and the rest did not go out."
    : de
      ? "Der Rest ist nicht rausgegangen."
      : "The rest did not go out.";
  const check = de
    ? "Prüfe den Rest noch einmal, bevor er rausgeht."
    : "Check the rest once more before it goes out.";
  return `${why} ${approved} ${limit} ${check}`;
}

/** What changed about the open requests since the user approved them. */
export function changedSentence(
  changes: { reason: SubscriptionReason; subject: Subject }[],
  language: Language,
  t: CopyFn,
): string {
  if (changes.length === 0)
    return language === "de"
      ? "Seitdem hat sich nichts geändert."
      : "Nothing has changed since then.";
  const sentences = changes.map((c) => reasonSentence(c.reason, c.subject, t));
  return `${language === "de" ? "Seitdem hat sich etwas geändert." : "Something has changed since then."} ${sentences.join(" ")}`;
}

/** Why no request goes out now, for the whole page. */
export function refusedSentence(
  reason: SubscriptionReason,
  localChoices: boolean,
  t: CopyFn,
): string {
  const local = localChoices
    ? t(
        "You can still save what you want for a list and open unsubscribe links.",
        "Du kannst trotzdem speichern, was du mit einer Liste vorhast, und Abmeldelinks öffnen.",
      )
    : t(
        "In this session it saves no other choice either.",
        "In dieser Sitzung speichert es auch keine andere Auswahl.",
      );
  const why =
    reason === "live_writes_off"
      ? t(
          "Live writes are off, so Mailroom sends no unsubscribe requests and changes no rules.",
          "Der Live-Schreibzugriff ist aus, daher verschickt Mailroom keine Abmeldungen und ändert keine Regeln.",
        )
      : reasonSentence(reason, { sender: "" }, t);
  return `${why} ${local}`;
}
