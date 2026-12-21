# What evidence should Mailroom keep?

Status: resolved

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [What survives an interrupted batch?](03-interruption-evidence.md), [What should Mailroom recommend or select by default?](06-recommendations.md), [What does one approval cover?](07-approval.md), [What can each action status claim?](14-status-evidence.md), [How should the user handle existing mail?](15-existing-mail.md), [Where should Mailroom file future messages?](16-future-filing.md)

## Question

What must Mailroom remember about each action and batch so the user can inspect the result after a restart?

Compare a record in the account history with a shared batch journal. Decide which record to trust when they disagree. Include a draft opened in Mail and an email accepted for delivery.

Mailroom loses a reply, the user marks the request sent, and the shop later verifies removal. What must Mailroom keep to show the source and order of all three events?

The user reports completing setup at the provider. Later, Mailroom finds an unread digest in Newsletters. Which records distinguish the user's report, the observed location and read state, and any provider evidence that the rule filed this message?

In a separate cleanup of existing mail, Mailroom filed a digest and marked it read. What evidence lets Mailroom undo the filing independently and detect a later edit to the read state? How should the history show an earlier provider deadline for restoring mail from Trash?

What belongs in the activity history across accounts? Consider one request for a shared alias, a copied link, and a **Keep** choice the user later clears. Decide which details stay in Subscriptions.

The user approves a batch, then chooses **Keep** in Personal. Mailroom sets aside the shared request, and the user continues with the rest. Which records show what the user approved, what Mailroom set aside and why, and when the user continued?

What must Mailroom retain to distinguish a new delivery after the user clears **Keep** from an older message found on a later scan?

Set limits on the personal data stored, who can read it, and how long it survives. Include account removal, a locked vault, and restored data.

## Sources

- [Account history](../../../src/unsubscribe/mod.rs#L48-L83)
- [Recent actions across accounts](../../../ui/src/workbench/ActivityOverview.tsx#L366-L406)
- [Batch records](../../../src/unsubscribe/batch.rs#L5-L118)
- [Account removal](../../../src/acquisition/accounts/lifecycle.rs#L595-L615)

## Comments

2026-12-21. This decides what Mailroom records.

### Where records live

Each account's encrypted history is the authority for every action's result. The shared batch journal orders the batch and can rule out contact. It holds opaque IDs, steps and times, never personal data.

A request for the shared alias writes the same events to both accounts' histories under one action ID. If the copies disagree, Mailroom shows **Outcome unknown** with both versions until a check or the user settles it. Removing one account leaves the other account's copy.

### Events

Each action keeps an append-only list of events. Each event records its time, its source and the step it shows. The source is Mailroom, the provider, the list operator or the user. Mailroom derives the status from these events and never overwrites an earlier one. After a lost reply, a **Mark sent** and a later verified removal, the history keeps all three in order.

The history records each approval with its actions and a digest of the facts the review showed. It also records each set-aside with its reason and time. The user's click to continue gets its own approval event.

Keep the exact sender, recipient, subject and link the user approved. Also keep the reply codes and a digest of the sent payload. Never keep message bodies or full request bodies.

### Filing and cleanup

The user's report of finishing setup, each observation of a message and a provider record that ties the rule to that delivery are separate events. An observation records the message's location, its read state and the time. Only that provider record credits the rule.

For each message a cleanup changes, keep its prior location, labels and read state, the provider's change marker, such as a Gmail history ID or an IMAP MODSEQ, and any Trash expiry. If the marker changed or is missing, Mailroom never restores the unread state. The history shows the earliest deadline for Undo, as [How should the user handle existing mail?](15-existing-mail.md) requires.

When the user clears **Keep**, record the time and the message IDs already seen for that list. A later message counts as new only if it has a reliable delivery date after the clear and an ID Mailroom has not seen.

### Recent actions

Recent actions lists one row per external action. Each row names every account the action affects and shows the goal status, the time, **Needs attention** when it applies, and a link to **Subscriptions**. Local choices such as **Keep**, clearing **Keep** and a copied link stay in **Subscriptions**.

### Limits

- **Retention.** Records last as long as the account. Mailroom deletes the undo data for a message when its Undo window closes.
- **Account removal.** Removing an account deletes its records, journal rows included.
- **Access.** Addresses, lists, subjects and links live only in the encrypted account history, and logs never carry them. While the vault is locked, Mailroom shows and runs no subscription actions.
- **Restored data.** Mailroom marks restored history with its backup date and warns that later actions may be missing. Any action without a final result becomes **Outcome unknown**. Mailroom rechecks the provider before any undo, retry or rule change.
