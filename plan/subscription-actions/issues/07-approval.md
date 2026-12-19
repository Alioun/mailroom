# What does one approval cover?

Status: open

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

- [Single account](../../../src/server/accounts/unsubscribe.rs#L159-L190)
- [Combined review](../../../src/server/accounts/subscription_review.rs#L318-L365)
- [Confirmation checks](../../../src/confirmation.rs#L253-L281)
- [Workbench](../../../ui/src/workbench/Subscriptions.tsx#L288-L366)
