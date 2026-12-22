# What should Mailroom recommend or select by default?

Status: resolved

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [Which messages belong to one subscription?](04-identity.md), [Which actions should Mailroom offer?](05-methods.md)

## Question

When should Mailroom suggest an action, select it in advance, or leave the choice entirely to the user?

Consider a partial scan, unread mail, old activity, and a selection that spans several accounts. The user selects a shop on one page, then changes the filter or page. How should Mailroom show and handle the earlier selections that are now out of view?

Decide how changes to sender groups or the latest scan affect a selection the user has already edited.

How can the user find and clear a saved **Keep** choice? Decide what Mailroom should recommend after the user clears it.

## Sources

- [Recommendation criteria](../../../src/unsubscribe/candidates.rs#L402-L411)
- [Message dates, read flags, and arrival dates](../../../src/unsubscribe/candidates.rs#L158-L170)
- [How the scan counts messages marked read](../../../src/census/report.rs#L78-L127)
- [Method preference](../../../ui/src/workbench/Subscriptions.tsx#L59-L71)
- [Selection on reload](../../../ui/src/workbench/Subscriptions.tsx#L169-L190)
- [Account filters, pages, and selected lists](../../../ui/src/workbench/Subscriptions.tsx#L209-L276)
- [Bulk method changes](../../../ui/src/workbench/Subscriptions.tsx#L826-L858)

## Comments

2026-12-17. Mailroom suggests lists worth reviewing and explains why. The user chooses the goal and action. Every fresh review starts with no lists or actions selected. Opening Subscriptions from a shop only narrows the view.

### When to suggest a list

Assess each verified list separately for each receiving address and account. Suggestions require a complete scan and a successful check for changes during this review. Mailroom also needs reliable delivery dates and read states. If any evidence is missing or unreliable, withhold the suggestion, explain the gap, and offer a refresh.

Flag the list for review only when all three conditions hold.

- At least five messages from the list reached this inbox in the past 90 days, across at least three distinct dates.
- At least one arrived in the past 30 days.
- Every message the list delivered to that inbox during those 90 days is still marked unread.

Show the count and delivery dates. A read flag describes the message's current state. It cannot tell the user when someone read it.

After a removal request or while a filing rule is active, leave the affected subscription out of ordinary suggestions. Show any follow-up with the earlier action.

### How choices change during review

| What changes | What Mailroom does |
| --- | --- |
| The user chooses **Stop delivery** | Explain the tradeoffs between verified methods. Highlight verified one-click when available. Leave the method unselected. |
| The user changes the page or filter | Keep selections and show how many are out of view. Show all included choices together before approval. |
| The user edits several choices at once | Apply the edit to selected lists visible on the current page by default. Offer to apply it to all selections only after showing each affected list. |
| The user narrows the accounts in view | Set aside choices affecting any excluded account. Show how many. Include a choice again only when all affected accounts are in scope and the user restores it. |
| Mailroom refreshes the scan or regroups senders | Preserve edits when the verified identity and effect still match. Leave new lists unchecked. Flag any change in identity, affected accounts, or effect for review. If the list or chosen action disappears, explain what changed. Never substitute another action. |

### Keep and shared aliases

The user can find a saved **Keep** choice through search or the **Kept** filter. Clearing **Keep** on that list allows immediate manual selection. Mailroom waits for a new delivery after that change before suggesting the list again. The usual criteria still apply.

A shared alias forwards the digest to Personal and Work. The user reads it in Personal. If the unread Work copy qualifies, flag only Work. Before the user chooses a goal, explain that unsubscribing would stop both copies.

Filing in Work remains available even if the user chose **Keep** in Personal. The user must clear **Keep** in Personal before a shared unsubscribe. [How should the user set up subscription actions?](18-account-setup.md) makes an exception once the alias no longer forwards to Personal.
