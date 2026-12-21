# What evidence should Mailroom keep?

Status: open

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
