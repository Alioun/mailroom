# How should the user handle existing mail?

Status: resolved

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [Which messages belong to one subscription?](04-identity.md)

## Question

Which messages can the user include in a separate cleanup of existing mail, and what actions are available?

Consider an unread newsletter in the inbox, a copy already filed, and a receipt from the same shop. An older newsletter appears for the first time on a later scan. How should Mailroom distinguish existing mail from new arrivals when the arrival date is uncertain?

Decide what the user can preview and reverse. Compare using the existing backlog workflow with offering a choice in Subscriptions.

## Sources

- [Arrival evidence](../../../src/unsubscribe/candidates.rs#L412-L442)
- [Backlog scope and preview](../../../docs/backlog.md#L7-L11)
- [Current Backlog selection by destination](../../../src/backlog/mod.rs#L760-L781)
- [Current age limit for archiving unmatched mail](../../../src/backlog/archive.rs#L18-L31)
- [Undo after filing](../../../docs/backlog.md#L23-L27)
- [Gmail labels and Undo](../../../docs/backlog.md#L66-L72)
- [Backlog's 90-day Undo window](../../../src/backlog/retention.rs#L14-L33)

## Comments

2026-12-18. The user starts cleanup in **Subscriptions**. **Backlog** opens with the exact list, receiving address, and account. The user can clean up the inbox independently or alongside a separate choice for future mail. Neither choice implies the other.

### Which messages can change

Mailroom changes only selected messages that match the list and address and are still in the chosen account's inbox. Leave copies in other accounts, previously filed copies outside the inbox, and the shop's receipts alone. Explain why Mailroom excludes ambiguous matches or blocks an action that could affect a receipt.

Show counts and let the user inspect each message and its proposed change. The user can filter by delivery date or read state and select messages individually.

**Select all** covers eligible matches on the current page by default. Offer a separate choice for all eligible matches across the filtered pages and show the total before selection.

Starred or flagged messages and messages with an unknown delivery date require individual selection. Exclude both groups from every bulk selection. Show **Unknown date** when the delivery date is unreliable and exclude those messages from date filters.

Use reliable delivery evidence to distinguish older mail from new arrivals. If Tuesday's scan first finds an offer delivered on Sunday, it predates Monday's removal request. Offer it in a fresh cleanup. Leave both that offer and messages with unknown delivery dates out of follow-up for new arrivals.

Before acting, recheck the exact messages the user selected in the preview. Set changed messages aside, explain each change, and let the user proceed with unchanged selections. For example, the user may have starred an offer or moved it out of the inbox on another device. New arrivals and messages found later need a fresh review.

### Actions

| Choice | Effect |
| --- | --- |
| **Archive** | Use the account's normal archive for matches of any age, including last week's offers. Preserve unrelated labels. |
| **File** | Move the message out of the inbox to the folder or label the user chooses. Preserve unrelated labels. |
| **Mark as read** | Offer this on its own or with **Archive** or **File**. Both preserve read state unless the user chooses **Mark as read**. |
| **Move to Trash** | Keep this action separate. Show the affected count and any known expiry. Warn when the provider's expiry is unknown. Require separate confirmation. Mailroom never empties Trash. |

Keep supported actions available. Explain why an action is unavailable and never substitute another. If the provider can make a change safely but Mailroom cannot reverse it, explain that limit before approval. Require the user to confirm the action without Undo.

### Undo

Offer **Undo** for 90 days after cleanup completes, subject to any earlier provider deadline. Show that deadline. Preview and reverse only the changes Mailroom can still safely undo. Preserve later edits and explain each skipped change.

If the user moved one offer elsewhere, leave it there. Keep labels the user added later. Offer to undo filing independently of **Mark as read**. Restore the earlier unread state only when Mailroom can rule out a later edit to the read state.
