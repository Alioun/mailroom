# What does one approval cover?

Status: resolved

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [What should Mailroom recommend or select by default?](06-recommendations.md), [How should the user handle existing mail?](15-existing-mail.md), [Where should Mailroom file future messages?](16-future-filing.md)

## Question

What may Mailroom do on the user's behalf, and when must it ask again?

Use **Keep**, a filing rule, and a shared unsubscribe request in one selection while live writes are off. Compare keeping the selection together, separating actions, and changing the permission model. Consider automatic actions and any extra approval for sending mail.

How should approval distinguish saving a rule, activating it, and the user's separate choice about existing messages? Which steps need approval when the user opens a draft or follows a checked link?

The user explicitly approves creating Newsletters in Work. Can that review also cover activating the digest rule once Mailroom verifies the folder? What would invalidate the approval between those steps?

The user separately confirms moving old offers to Trash without Undo. Before the move, the provider shortens the time it keeps messages in Trash. Does the earlier confirmation still apply?

Decide what the user must see and what invalidates approval if inputs, account state, or permission change before delivery. What happens to a shared unsubscribe in an open preview if the user chooses **Keep** in the other account? Cover both server routes and the workbench.

## Sources

- [Single account](https://github.com/Alioun/mailroom/blob/273a082/src/server/accounts/unsubscribe.rs#L159-L190)
- [Combined review](../../../src/server/accounts/subscription_review.rs#L318-L365)
- [Confirmation checks](../../../src/confirmation.rs#L253-L281)
- [Workbench](../../../ui/src/workbench/Subscriptions.tsx#L288-L366)
- [How long an approval lasts](../../../src/confirmation.rs#L18)

## Comments

2026-12-21. What the user approves depends on whether an action reaches outside Mailroom.

### What needs approval

| Action | Approval |
| --- | --- |
| **Keep**, or saving a filing rule locally | None. The choice takes effect when the user saves it. |
| Sending requests, creating folders, activating or removing rules | One native confirmation covers every external effect in the batch. A script in the page cannot approve for the user. |
| Mail that Mailroom sends from the user's address | One extra confirmation for all of it, showing each message's sender, recipient, and subject. |
| Moving to Trash or an action without Undo | Its own confirmation, as [How should the user handle existing mail?](15-existing-mail.md) requires. |
| Opening a prepared draft or a checked link | The user's click. Show the draft's exact sender and recipient, or the exact link, first. The user finishes in the mail app or the browser. |

Mailroom never takes an external action without the user approving that exact plan. This includes repairs, retries, and follow-ups. Mailroom may prepare such a plan and flag it.

When live writes are off, local choices still save. External actions appear in the review marked as blocked by the setting. The user cannot approve them, and Mailroom never queues them. Turning on live writes requires a fresh review.

### What voids approval

Any change to a fact the review showed voids the approval for the affected actions. A shorter Trash expiry voids the earlier Trash confirmation. Mailroom asks again and highlights the change.

Mailroom sets aside only the affected actions and explains why. The unchanged actions keep their approval. The user sees what was set aside and continues with one click. For example, if the user chooses **Keep** in Personal while the preview is open, Mailroom sets aside the shared unsubscribe request. The Work filing rule and folder creation can still proceed.

One approval covers creating Newsletters in Work and then activating the digest rule. Activation proceeds only if Mailroom verifies the folder the review showed. If the provider creates a different name or path, verification fails, or conflicts change, Mailroom sets the activation aside and asks again.

An approval lasts a few minutes. Delivery must start before it expires. Right before each action takes effect, Mailroom rechecks its inputs and sets aside any action whose inputs changed. A long batch can therefore finish after the approval would have expired.

The server enforces these rules in one route, as [Which modules should own the subscription rules?](13-ownership.md) decides. The workbench presents them and cannot skip a step the server requires.
