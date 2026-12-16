# What does one approval cover?

Status: open

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [Which messages belong to one subscription?](04-identity.md), [Which actions should Mailroom offer?](05-methods.md)

## Question

What may Mailroom do on the user's behalf, and when must it ask again?

Use a local mute and an external request in one selection while live writes are off. Compare keeping the list together, separating actions, and changing the permission model. Consider automatic actions and any extra approval for sending mail.

Decide what the user must see and what invalidates approval if inputs, account state, or permission change before delivery. Cover both server routes and the workbench.

## Sources

- [Single account](../../../src/server/accounts/unsubscribe.rs#L159-L190)
- [Combined review](../../../src/server/accounts/subscription_review.rs#L318-L365)
- [Confirmation checks](../../../src/confirmation.rs#L253-L281)
- [Workbench](../../../ui/src/workbench/Subscriptions.tsx#L288-L366)
