import type {
  ListReason,
  ListUnavailable,
  ReadSkip,
  UndoSkip,
} from "../backlog-api";

export type BadgeTone = "success" | "warning" | "danger" | "info" | "subtle";

export type CopyFn = (en: string, de: string) => string;

export interface StatusMeta {
  label: string;
  tone: BadgeTone;
}

export function statusMeta(raw: string, t: CopyFn): StatusMeta {
  const key = raw.trim().toLowerCase();
  const table: Record<string, StatusMeta> = {
    complete: { label: t("Complete", "Abgeschlossen"), tone: "success" },
    completed: { label: t("Completed", "Abgeschlossen"), tone: "success" },
    observed: { label: t("Observed", "Bestätigt"), tone: "success" },
    verified: { label: t("Verified", "Geprüft"), tone: "success" },
    ready: { label: t("Ready", "Bereit"), tone: "success" },
    pass: { label: t("Pass", "Bestanden"), tone: "success" },
    passed: { label: t("Passed", "Bestanden"), tone: "success" },
    active: { label: t("Active", "Aktiv"), tone: "success" },
    matches: { label: t("Matched", "Übereinstimmend"), tone: "success" },
    matched: { label: t("Matched", "Übereinstimmend"), tone: "success" },
    moved: { label: t("Moved", "Umgezogen"), tone: "success" },
    undone: { label: t("Undone", "Rückgängig gemacht"), tone: "success" },
    kept: { label: t("Kept", "Behalten"), tone: "success" },
    local_rules_saved: { label: t("Saved locally", "Lokal gespeichert"), tone: "success" },
    ok: { label: t("OK", "OK"), tone: "success" },
    clear: { label: t("Clear", "Frei"), tone: "success" },

    running: { label: t("Running", "Läuft"), tone: "info" },
    launching: { label: t("Starting T3", "T3 startet"), tone: "info" },
    launched: { label: t("Waiting for T3", "Wartet auf T3"), tone: "info" },
    connected: { label: t("T3 reading summary", "T3 liest Zusammenfassung"), tone: "info" },
    proposal_ready: { label: t("Proposal ready", "Vorschlag bereit"), tone: "info" },
    prepared: { label: t("Prepared", "Vorbereitet"), tone: "info" },
    intent: { label: t("In progress", "In Bearbeitung"), tone: "info" },
    pending: { label: t("Pending", "Ausstehend"), tone: "info" },
    handed_off: { label: t("Opened in Mail", "In Mail geöffnet"), tone: "info" },

    uncertain: { label: t("Uncertain", "Unklar"), tone: "warning" },
    stopped: { label: t("Stopped", "Angehalten"), tone: "warning" },
    fresh_review: { label: t("Needs fresh review", "Neu prüfen"), tone: "warning" },
    undo_running: { label: t("Undo in progress", "Rücknahme läuft"), tone: "warning" },
    waiting: { label: t("Still writing here", "Schreibt noch hier"), tone: "warning" },
    elsewhere: { label: t("In another folder", "In anderem Ordner"), tone: "warning" },
    additional_folders: { label: t("Extra folders", "Zusätzliche Ordner"), tone: "warning" },
    uncheckable: { label: t("Uncheckable", "Nicht prüfbar"), tone: "warning" },
    warning: { label: t("Warning", "Warnung"), tone: "warning" },
    warnings: { label: t("Warnings", "Warnungen"), tone: "warning" },
    warn: { label: t("Warning", "Warnung"), tone: "warning" },
    insufficient_evidence_or_waiting: {
      label: t("Not ready yet", "Noch nicht bereit"),
      tone: "warning",
    },
    evidence_supports_owner_retirement_review: {
      label: t("Ready for your review", "Bereit für deine Prüfung"),
      tone: "success",
    },
    not_ready: {
      label: t("Not ready yet", "Noch nicht bereit"),
      tone: "warning",
    },
    unverified: {
      label: t("Not yet verified", "Noch nicht geprüft"),
      tone: "warning",
    },
    partial: { label: t("Partial", "Teilweise"), tone: "warning" },
    stale: { label: t("Stale", "Veraltet"), tone: "warning" },
    review: { label: t("Needs review", "Prüfung nötig"), tone: "warning" },
    unknown: { label: t("Unknown", "Unbekannt"), tone: "warning" },
    quiet: { label: t("Quiet", "Ruhig"), tone: "warning" },
    unresolved: { label: t("Unresolved", "Ungeklärt"), tone: "warning" },
    bulk: { label: t("Bulk mail", "Massenmail"), tone: "warning" },
    creating: { label: t("Setup interrupted", "Einrichtung unterbrochen"), tone: "warning" },
    replacing: { label: t("Password update interrupted", "Passwortänderung unterbrochen"), tone: "warning" },
    rotating: { label: t("Key rotation interrupted", "Schlüsselrotation unterbrochen"), tone: "warning" },
    forgetting: { label: t("Removal interrupted", "Entfernen unterbrochen"), tone: "warning" },

    conflict: { label: t("Conflict", "Konflikt"), tone: "danger" },
    refused: { label: t("Refused", "Abgelehnt"), tone: "danger" },
    failed: { label: t("Failed", "Fehlgeschlagen"), tone: "danger" },
    blocked: { label: t("Blocked", "Blockiert"), tone: "danger" },
    fail: { label: t("Failed", "Fehlgeschlagen"), tone: "danger" },
    not_sent: { label: t("Not sent", "Nicht gesendet"), tone: "danger" },
    error: { label: t("Error", "Fehler"), tone: "danger" },
    edits_rejected: { label: t("Rejected", "Abgelehnt"), tone: "danger" },

    dismissed: { label: t("Dismissed", "Ausgeblendet"), tone: "subtle" },
    retired: { label: t("Retired", "Stillgelegt"), tone: "subtle" },
    closed: { label: t("Closed", "Abgeschlossen"), tone: "subtle" },
    not_winding_down: { label: t("Tracking off", "Tracking aus"), tone: "subtle" },
    cancelled: { label: t("Cancelled", "Abgebrochen"), tone: "subtle" },
    idle: { label: t("Idle", "Bereit"), tone: "subtle" },
    forgotten: { label: t("Removed", "Entfernt"), tone: "subtle" },
    armed: { label: t("Live writes armed", "Live-Schreibzugriff aktiv"), tone: "warning" },
    disarmed: { label: t("Read-only", "Nur-Lese"), tone: "success" },
    locked: { label: t("Vault locked", "Tresor gesperrt"), tone: "subtle" },
  };
  if (table[key]) return table[key];
  const fallback = raw
    .replace(/_/g, " ")
    .replace(/\b\w/g, (c) => c.toUpperCase());
  return { label: fallback, tone: "subtle" };
}

export function vaultProblemText(
  problem: "unsafe_file" | "damaged" | "unsupported_version" | null,
  t: CopyFn,
): string {
  switch (problem) {
    case "unsafe_file":
      return t(
        "The vault file permissions or ownership are unsafe (or it is a symlink). Mailroom refused to read it. Fix permissions to owner-only (chmod 600) on the vault file and reload.",
        "Die Dateirechte oder der Eigentümer des Tresors sind unsicher (oder es ist ein Symlink). Mailroom hat den Zugriff verweigert. Setze die Rechte auf nur Eigentümer (chmod 600) und lade neu.",
      );
    case "damaged":
      return t(
        "The vault file is damaged or truncated. Mailroom left it unchanged. Restore from a backup or move the damaged file aside before creating a fresh vault.",
        "Die Tresordatei ist beschädigt oder unvollständig. Mailroom hat sie unverändert gelassen. Stelle eine Sicherung wieder her oder verschiebe die beschädigte Datei.",
      );
    case "unsupported_version":
      return t(
        "This vault file was created by a newer version of Mailroom. Update Mailroom before opening it.",
        "Diese Tresordatei stammt von einer neueren Mailroom-Version. Aktualisiere Mailroom vor dem Öffnen.",
      );
    default:
      return t(
        "The local vault could not be opened. Mailroom left all files unchanged.",
        "Der lokale Tresor konnte nicht geöffnet werden. Mailroom hat alle Dateien unverändert gelassen.",
      );
  }
}

export function sieveRefusalText(reason: string, t: CopyFn): string {
  const map: Record<string, string> = {
    placement_unchosen: t(
      "Choose a coexistence strategy (Block or Include) and save it before previewing deployment.",
      "Wähle zuerst eine Koexistenz-Strategie (Block oder Include) und speichere sie vor der Vorschau.",
    ),
    invalid_placement: t(
      "The selected placement script name is invalid or conflicts with a reserved name. Choose a simple script name such as 'mailroom'.",
      "Der gewählte Skriptname ist ungültig oder reserviert. Wähle einen einfachen Namen wie ‚mailroom‘.",
    ),
    host_missing: t(
      "No Open-Xchange host script was found on the server. Run ManageSieve discovery first, or verify Open-Xchange rules exist in mailbox.org.",
      "Kein Open-Xchange-Skript auf dem Server gefunden. Starte zuerst die ManageSieve-Prüfung oder prüfe die Filter in mailbox.org.",
    ),
    host_inactive: t(
      "The Open-Xchange script exists on the server, but another script is currently active. Activate Open-Xchange in mailbox.org or inspect existing scripts.",
      "Das Open-Xchange-Skript existiert, ist aber nicht aktiv. Aktiviere es in mailbox.org oder prüfe die vorhandenen Skripte.",
    ),
    unparseable: t(
      "Existing server Sieve rules could not be parsed safely. Mailroom will not overwrite rules it cannot understand.",
      "Bestehende Sieve-Regeln auf dem Server konnten nicht sicher geparst werden. Mailroom überschreibt keine unbekannten Regeln.",
    ),
    marker_damaged: t(
      "The existing Mailroom block markers inside Open-Xchange are incomplete or damaged. Inspect the observed script before changing it.",
      "Die Mailroom-Markierungen im Open-Xchange-Skript sind beschädigt. Prüfe das gelesene Skript zuerst.",
    ),
    owned_name_foreign: t(
      "A script with the chosen Mailroom name already exists on the server and was not created by Mailroom. Pick a different Include script name.",
      "Ein Skript mit dem gewählten Namen existiert bereits auf dem Server und stammt nicht von Mailroom. Wähle einen anderen Skriptnamen.",
    ),
    unsafe_rule: t(
      "A rule in your workspace cannot be compiled safely for this server's Sieve extensions. Review Validation details in Local rules.",
      "Eine Regel im Arbeitsstand lässt sich mit den Sieve-Erweiterungen dieses Servers nicht sicher kompilieren. Prüfe die Prüfdetails unter Lokale Regeln.",
    ),
    mailroom_unreachable: t(
      "Existing Open-Xchange rules stop processing every message before Mailroom's rules could run.",
      "Bestehende Open-Xchange-Regeln stoppen alle Nachrichten, bevor die Mailroom-Regeln erreicht werden.",
    ),
    mailroom_content_invalid: t(
      "The compiled Mailroom Sieve script failed validation or exceeded the server's script size limit.",
      "Das kompilierte Mailroom-Sieve-Skript hat die Prüfung nicht bestanden oder überschreitet das Größenlimit des Servers.",
    ),
    proof_blocked: t(
      "A pinned expectation or validation check is failing in Local rules. Fix blocked pins in Local rules & proof first.",
      "Ein gesetzter Pin oder eine Prüfregel ist blockiert. Behebe blockierte Pins zuerst unter Lokale Regeln & Prüfung.",
    ),
    filing_edited: t(
      "A rule that files a mailing list is no longer the one Mailroom wrote. Look at the differences under Subscriptions, then change the rule back or forget it there.",
      "Eine Regel, die eine Mailingliste ablegt, ist nicht mehr die von Mailroom. Sieh dir unter Abonnements die Unterschiede an, dann ändere die Regel zurück oder vergiss sie dort.",
    ),
    existing_rules_changed: t(
      "Your own rules at the provider changed since the review. Check the rules again and review the change once more.",
      "Deine eigenen Regeln beim Anbieter haben sich seit der Prüfung geändert. Lass die Regeln noch einmal lesen und prüfe die Änderung erneut.",
    ),
    nothing_to_remove: t(
      "No Mailroom Sieve block or script is currently installed on the server.",
      "Auf dem Server ist derzeit kein Mailroom-Sieve-Block oder -Skript installiert.",
    ),
  };
  return map[reason] ?? reason.replace(/_/g, " ");
}

/** Keys are the blocker codes of `src/winddown.rs`. */
export function winddownBlockerText(blocker: string, t: CopyFn): string {
  const map: Record<string, string> = {
    account_not_designated: t(
      "This account is not marked as winding down.",
      "Dieses Konto ist nicht als abzubauen markiert.",
    ),
    comparison_accounts_absent: t(
      "Connect and choose at least one destination account, so Mailroom can see which senders have moved.",
      "Verbinde und wähle mindestens ein Zielkonto, damit Mailroom erkennt, welche Absender umgezogen sind.",
    ),
    selected_comparison_unavailable: t(
      "A destination account you chose is no longer connected.",
      "Ein gewähltes Zielkonto ist nicht mehr verbunden.",
    ),
    comparison_ownership_changed: t(
      "The confirmed addresses of a destination account changed. Save the destination accounts again.",
      "Die bestätigten Adressen eines Zielkontos haben sich geändert. Speichere die Zielkonten erneut.",
    ),
    ownership_unconfirmed: t(
      "Confirm your own addresses in the settings of both accounts.",
      "Bestätige deine eigenen Adressen in den Einstellungen beider Konten.",
    ),
    senders_waiting: t(
      "Some senders still write to this account.",
      "Einige Absender schreiben noch an dieses Konto.",
    ),
    unresolved_rows_or_dates: t(
      "Some senders could not be classified, or their messages have no usable date.",
      "Einige Absender ließen sich nicht einordnen, oder ihre Nachrichten haben kein brauchbares Datum.",
    ),
    bulk_requires_separate_unsubscribe_review: t(
      "Some senders send bulk mail. Check them under Subscriptions.",
      "Einige Absender schicken Massenmail. Prüfe sie unter „Abonnements“.",
    ),
    invalid_future_or_missing_message_dates: t(
      "Some messages have a missing date or a date in the future.",
      "Einige Nachrichten haben kein Datum oder ein Datum in der Zukunft.",
    ),
    incomplete_acquisition: t(
      "The saved scan of this account or a destination account is incomplete. Run a full scan first.",
      "Die gespeicherte Erfassung dieses Kontos oder eines Zielkontos ist unvollständig. Erfasse zuerst das ganze Postfach.",
    ),
    source_stale_or_coverage_unknown: t(
      "The last full scan is too old. Scan both accounts again.",
      "Die letzte vollständige Erfassung ist zu alt. Erfasse beide Konten neu.",
    ),
    historical_coverage_unknown: t(
      "The saved scans do not cover the last 13 months.",
      "Die gespeicherten Erfassungen decken die letzten 13 Monate nicht ab.",
    ),
    spam_count_unknown: t(
      "Mailroom does not know how many messages are in Spam.",
      "Mailroom kennt die Zahl der Nachrichten im Spam-Ordner nicht.",
    ),
  };
  return (
    map[blocker] ??
    blocker.replace(/_/g, " ").replace(/^\w/, (c) => c.toUpperCase())
  );
}

export function winddownGroupText(group: string, t: CopyFn): string {
  const map: Record<string, string> = {
    people: t("Person", "Kontakt"),
    service: t("Service", "Dienst"),
    bulk: t("Bulk mail", "Massenmail"),
    unresolved: t("Unresolved", "Ungeklärt"),
  };
  return map[group] ?? group;
}

export function invoiceRoleText(role: string, t: CopyFn): StatusMeta {
  const map: Record<string, StatusMeta> = {
    business: { label: t("Business", "Geschäftlich"), tone: "success" },
    personal: { label: t("Personal", "Privat"), tone: "subtle" },
    mixed: { label: t("Mixed", "Gemischt"), tone: "warning" },
    unknown: { label: t("Unknown role", "Unbekannt"), tone: "warning" },
    unknown_or_mixed: { label: t("Unknown / mixed", "Unbekannt / gemischt"), tone: "warning" },
  };
  return map[role] ?? statusMeta(role, t);
}

export function backlogExclusionLabel(reason: string, t: CopyFn): string {
  const key = reason.trim().toLowerCase();
  const map: Record<string, string> = {
    flagged: t("Flagged (protected)", "Markiert (geschützt)"),
    excluded_role: t("Protected folder or role", "Geschützter Ordner oder Rolle"),
    outside_scope: t("Outside selected scope", "Außerhalb des Bereichs"),
    missing_label: t("Missing Gmail label", "Fehlendes Gmail-Label"),
    already_filed: t("Already in target folder", "Bereits im Zielordner"),
    missing_decision: t("No matching rule", "Keine passende Regel"),
    missing_identity: t("Missing message ID", "Fehlende Nachrichten-ID"),
    missing_gmail_id: t("Missing Gmail ID", "Fehlende Gmail-ID"),
  };
  return (
    map[key] ??
    reason.replace(/_/g, " ").replace(/^\w/, (c) => c.toUpperCase())
  );
}

/** Why a message stays out of a list cleanup. */
export function listReasonLabel(reason: ListReason, t: CopyFn): string {
  const map: Record<ListReason, string> = {
    ambiguous_list: t(
      "Its list cannot be identified clearly",
      "Ihre Liste ist nicht eindeutig zu erkennen",
    ),
    ambiguous_address: t(
      "Nothing proves which address received it",
      "Nichts belegt, welche Adresse sie empfangen hat",
    ),
    no_list_id: t(
      "Same sender, but the message names no list",
      "Gleicher Absender, aber die Nachricht nennt keine Liste",
    ),
    receipt: t(
      "May be a receipt or an invoice",
      "Könnte eine Quittung oder Rechnung sein",
    ),
    system_mail: t(
      "Also in Sent, Drafts, Spam or Trash",
      "Liegt auch in Gesendet, Entwürfe, Spam oder Papierkorb",
    ),
    deleted: t("Already marked for deletion", "Bereits zum Löschen markiert"),
    missing_identity: t(
      "Has no message ID, so Mailroom could not find it again",
      "Hat keine Nachrichten-ID, Mailroom fände sie nicht wieder",
    ),
    left_inbox: t("No longer in the inbox", "Nicht mehr im Posteingang"),
    star_changed: t(
      "Star added or removed since you selected it",
      "Markierung hat sich seit der Auswahl geändert",
    ),
    read_state_changed: t(
      "Read state changed since you selected it",
      "Lesestatus hat sich seit der Auswahl geändert",
    ),
    changed: t(
      "Labels or other details changed since you selected it",
      "Labels oder andere Angaben haben sich seit der Auswahl geändert",
    ),
    already_filed: t("Already in this folder", "Liegt bereits in diesem Ordner"),
    unfinished_cleanup: t(
      "Part of another run that is not finished",
      "Gehört zu einem anderen Lauf, der noch nicht abgeschlossen ist",
    ),
    moved_since_scan: t(
      "A run moved it after the last scan",
      "Ein Lauf hat sie nach der letzten Erfassung verschoben",
    ),
    already_read: t("Already read", "Bereits gelesen"),
  };
  return map[reason];
}

/** Why Undo leaves a message as it is. */
export function undoSkipLabel(reason: UndoSkip, t: CopyFn): string {
  const map: Record<UndoSkip, string> = {
    unresolved: t(
      "The run did not record what happened to it",
      "Der Lauf hat nicht festgehalten, was mit ihr geschah",
    ),
    label_removed: t(
      "Its label was removed after the run",
      "Ihr Label wurde nach dem Lauf entfernt",
    ),
    back_in_inbox: t(
      "Already back in the inbox",
      "Liegt schon wieder im Posteingang",
    ),
    left_trash: t("No longer in Trash", "Liegt nicht mehr im Papierkorb"),
    unfinished: t(
      "Belongs to another run that is not finished",
      "Gehört zu einem anderen Lauf, der noch nicht abgeschlossen ist",
    ),
    changed_again: t(
      "A later run changed it again",
      "Ein späterer Lauf hat sie erneut geändert",
    ),
    unrecognized: t(
      "The message or its label is no longer the same",
      "Die Nachricht oder ihr Label ist nicht mehr dieselbe",
    ),
    unproven: t(
      "Nothing proves that the run moved it",
      "Nichts belegt, dass der Lauf sie verschoben hat",
    ),
  };
  return map[reason];
}

/** Why Undo skips the read state of a message. */
export function readSkipLabel(reason: ReadSkip, t: CopyFn): string {
  const map: Record<ReadSkip, string> = {
    changed_later: t(
      "It changed after the run, so its read state may be a later choice",
      "Sie wurde nach dem Lauf geändert, ihr Lesestatus kann also neu gewählt sein",
    ),
    moved: t(
      "It is no longer where the run marked it",
      "Sie liegt nicht mehr dort, wo der Lauf sie markiert hat",
    ),
    unproven: t(
      "Nothing proves that the run marked it",
      "Nichts belegt, dass der Lauf sie markiert hat",
    ),
    undo_unproven: t(
      "The answer to Undo was lost, so nothing proves that it changed the message",
      "Die Antwort auf die Rücknahme ging verloren, nichts belegt also, dass sie die Nachricht geändert hat",
    ),
    unapplied: t(
      "The server did not set it back to unread",
      "Der Server hat sie nicht wieder auf ungelesen gesetzt",
    ),
    unfinished: t(
      "It belongs to another run that is not finished",
      "Sie gehört zu einem anderen Lauf, der noch nicht abgeschlossen ist",
    ),
  };
  return map[reason];
}

/** Why the account does not offer an action of a list cleanup. */
export function listUnavailableLabel(
  reason: ListUnavailable,
  t: CopyFn,
): string {
  const map: Record<ListUnavailable, string> = {
    no_archive: t(
      "This account has no single archive folder.",
      "Dieses Konto hat keinen eindeutigen Archivordner.",
    ),
    no_folder: t(
      "This account has no folder or label of its own yet.",
      "Dieses Konto hat noch keinen eigenen Ordner und kein eigenes Label.",
    ),
    no_trash: t(
      "This account has no single Trash folder.",
      "Dieses Konto hat keinen eindeutigen Papierkorb.",
    ),
    no_move: t(
      "This server cannot move a message to Trash in one step and confirm which one it moved.",
      "Dieser Server kann eine Nachricht nicht in einem Schritt in den Papierkorb verschieben und bestätigen, welche er verschoben hat.",
    ),
  };
  return map[reason];
}

export function leakSignalText(signal: string, t: CopyFn): string {
  const key = signal.trim().toLowerCase();
  if (
    key.includes("different observed from organisational domain") ||
    key === "different_from_domain"
  ) {
    return t(
      "Different observed sender domain. This is a review signal, not proof of spoofing or verified identity.",
      "Abweichende Absenderdomain beobachtet. Das ist ein Prüfsignal, kein Beweis für Missbrauch oder geprüfte Absenderidentität.",
    );
  }
  return signal;
}

export function localizedError(err: unknown, t: CopyFn, fallback: string): string {
  const code =
    typeof err === "object" && err !== null && "code" in err && typeof err.code === "string"
      ? err.code
      : undefined;
  const map: Record<string, string> = {
    no_local_rules: t(
      "Create and save local rules on Rules & deploy before previewing a backlog sort.",
      "Erstelle und speichere zuerst lokale Regeln unter Regeln & Bereitstellung, bevor du den Bestand prüfst.",
    ),
    scan_incomplete: t(
      "Finish scanning this mailbox before previewing a backlog sort.",
      "Schließe zuerst die Postfacherfassung ab, bevor du den Bestand prüfst.",
    ),
    list_scope: t(
      "This list and address cannot be opened. Choose the list again under Subscriptions.",
      "Diese Liste und Adresse lassen sich nicht öffnen. Wähle die Liste unter Abonnements neu aus.",
    ),
    folder_unscanned: t(
      "Mailroom has not scanned this folder yet. Scan the account, then open it again.",
      "Dieser Ordner ist noch nicht erfasst. Erfasse das Konto und öffne ihn dann noch einmal.",
    ),
    cleanup_unavailable: t(
      "This account cannot carry out this action safely. Choose another action or folder.",
      "Dieses Konto kann die Aktion nicht sicher ausführen. Wähle eine andere Aktion oder einen anderen Ordner.",
    ),
    undo_expired: t(
      "The 90 days for Undo have passed.",
      "Die 90 Tage zum Rückgängigmachen sind vorbei.",
    ),
    pending_invoice: t(
      "Resolve pending invoice sends before starting a backlog sort.",
      "Kläre zuerst ausstehende Rechnungsversände, bevor du den Bestand sortierst.",
    ),
    job_running: t(
      "Wait for the active account operation to finish first.",
      "Warte zuerst, bis die laufende Kontoaktion abgeschlossen ist.",
    ),
    recovery_pending: t(
      "Run a fresh scan to reconcile this account after recovery.",
      "Starte nach der Wiederherstellung zuerst eine neue Erfassung.",
    ),
    alias_key_refused: t(
      "SimpleLogin refused this API key. Nothing was saved.",
      "SimpleLogin hat diesen API-Schlüssel abgelehnt. Es wurde nichts gespeichert.",
    ),
    alias_provider_unreachable: t(
      "SimpleLogin could not be reached. Nothing was saved. Try again later.",
      "SimpleLogin war nicht erreichbar. Es wurde nichts gespeichert. Versuche es später noch einmal.",
    ),
    preview_outdated: t(
      "The preview is out of date. Nothing was sent. Open it again.",
      "Die Vorschau ist veraltet. Es wurde nichts gesendet. Öffne sie noch einmal.",
    ),
    approval_cancelled: t(
      "The approval was cancelled or timed out. Mailroom saved and sent nothing.",
      "Die Freigabe wurde abgebrochen oder ist abgelaufen. Mailroom hat nichts gespeichert oder gesendet.",
    ),
    approval_unavailable: t(
      "macOS could not show the approval dialog, so Mailroom did nothing. Try again.",
      "macOS konnte den Freigabedialog nicht anzeigen, deshalb hat Mailroom nichts getan. Versuche es noch einmal.",
    ),
    backlog_rejected: t(
      "Backlog preview could not run. Save local rules first or refresh this view.",
      "Die Bestandsvorschau konnte nicht ausgeführt werden. Speichere zuerst lokale Regeln oder aktualisiere die Ansicht.",
    ),
    unlock_failed: t(
      "The master password is incorrect, or the vault was changed. Live writes stay disabled.",
      "Das Master-Passwort ist falsch oder der Tresor wurde geändert. Live-Schreibzugriff bleibt deaktiviert.",
    ),
    vault_locked: t(
      "Unlock the local vault first.",
      "Entsperre zuerst den lokalen Tresor.",
    ),
    exists: t(
      "A local vault already exists on this machine.",
      "Auf diesem Gerät existiert bereits ein lokaler Tresor.",
    ),
    absent: t(
      "No local vault exists yet on this machine.",
      "Auf diesem Gerät wurde noch kein lokaler Tresor angelegt.",
    ),
    busy: t(
      "Wait for the active vault or account operation to finish.",
      "Warte, bis der laufende Tresor- oder Kontovorgang abgeschlossen ist.",
    ),
    in_use: t(
      "The local vault is currently in use.",
      "Der lokale Tresor wird gerade verwendet.",
    ),
    weak_password: t(
      "Use a longer, stronger master password.",
      "Verwende ein längeres, stärkeres Master-Passwort.",
    ),
    mismatch: t(
      "The two password entries did not match.",
      "Die beiden Passworteingaben stimmen nicht überein.",
    ),
    unsafe: t(
      "The vault file permissions are not private enough to open safely.",
      "Die Dateirechte des Tresors sind nicht ausreichend eingeschränkt.",
    ),
    storage: t(
      "Encrypted local state or vault file could not be read or written.",
      "Der verschlüsselte lokale Zustand oder die Tresordatei konnte nicht gelesen oder geschrieben werden.",
    ),
    invalid_input: t(
      "The submitted account input or request is invalid.",
      "Die übermittelten Kontodaten oder die Anfrage sind ungültig.",
    ),
    credential_missing: t(
      "Credential missing. Existing encrypted data was retained.",
      "Zugangsdaten fehlen. Vorhandene verschlüsselte Daten wurden beibehalten.",
    ),
    lifecycle_pending: t(
      "Local lifecycle recovery is required, or another account operation is already running. Existing files were retained.",
      "Eine lokale Lebenszyklus-Wiederherstellung ist erforderlich oder eine andere Kontoaktion läuft bereits. Vorhandene Dateien wurden beibehalten.",
    ),
    credentials: t(
      "Credential unavailable. Restore the existing credential; saved data was retained.",
      "Zugangsdaten sind nicht verfügbar. Stelle die vorhandenen Zugangsdaten wieder her; gespeicherte Daten wurden beibehalten.",
    ),
    tls: t(
      "Secure connection failed. Check connectivity and provider availability.",
      "Die sichere Verbindung ist fehlgeschlagen. Prüfe Netzwerkverbindung und Erreichbarkeit des Anbieters.",
    ),
    authentication: t(
      "Account authentication failed. Check the existing credential privately.",
      "Die Konto-Authentifizierung ist fehlgeschlagen. Prüfe deine Zugangsdaten lokal.",
    ),
    protocol: t(
      "Provider response was incomplete or unsupported. Saved data was retained; retry later.",
      "Die Antwort des Anbieters war unvollständig oder nicht unterstützt. Gespeicherte Daten blieben erhalten; versuche es später erneut.",
    ),
    incomplete: t(
      "Provider response was incomplete or unsupported. Saved data was retained; retry later.",
      "Die Antwort des Anbieters war unvollständig oder nicht unterstützt. Gespeicherte Daten blieben erhalten; versuche es später erneut.",
    ),
    cancelled: t(
      "Operation cancelled. Saved checkpoints remain available.",
      "Vorgang abgebrochen. Gespeicherte Zwischenstände bleiben erhalten.",
    ),
    rollback_copies_full: t(
      "This account already keeps 8 copies from interrupted key changes in one store directory, so a key change can neither start nor roll back. Review the account's .<account>.rollback folder in that store directory and delete it by hand, or forget the account, then retry.",
      "Dieses Konto enthält in einem Speicherverzeichnis bereits 8 Sicherungskopien aus unterbrochenen Schlüsselwechseln, sodass weder ein neuer Schlüsselwechsel starten noch zurückgerollt werden kann. Prüfe den Ordner .<account>.rollback in diesem Speicherverzeichnis und lösche ihn manuell oder entferne das Konto. Versuche es danach erneut.",
    ),
    unavailable: t(
      "The local vault or backend action is currently unavailable.",
      "Der lokale Tresor oder die lokale Aktion ist derzeit nicht verfügbar.",
    ),
    not_local_web: t(
      "This server does not expose local account setup.",
      "Dieser Server stellt keine lokale Kontoeinrichtung bereit.",
    ),
    session_token_invalid: t(
      "Local session expired. Reload the page and try again.",
      "Die lokale Sitzung ist abgelaufen. Lade die Seite neu und versuche es erneut.",
    ),
  };
  if (code && map[code]) return map[code];
  const message = err instanceof Error ? err.message : "";
  if (message.includes("Local session unavailable")) {
    return t(
      "Local session unavailable. Reload the page.",
      "Lokale Sitzung nicht verfügbar. Bitte lade die Seite neu.",
    );
  }
  if (/failed to fetch|networkerror|load failed/i.test(message)) {
    return t(
      "Could not reach the local Mailroom server.",
      "Der lokale Mailroom-Server ist nicht erreichbar.",
    );
  }
  const isEnglish = t("en", "de") === "en";
  if (isEnglish && message && message !== "rejected" && message !== "unavailable") {
    return message;
  }
  return fallback;
}
