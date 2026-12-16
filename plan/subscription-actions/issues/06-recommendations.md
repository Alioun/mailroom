# What should Mailroom recommend or select by default?

Status: open

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [Which messages belong to one subscription?](04-identity.md), [Which actions should Mailroom offer?](05-methods.md)

## Question

When should Mailroom suggest an action, select it in advance, or leave the choice entirely to the user?

Consider a partial scan, unread mail, old activity, and a selection that spans several accounts. Decide how changes to filters, sender groups, or the latest scan affect a selection the user has already edited.

## Sources

- [Recommendation criteria](../../../src/unsubscribe/candidates.rs#L402-L411)
- [Method preference](../../../ui/src/workbench/Subscriptions.tsx#L59-L71)
- [Selection on reload](../../../ui/src/workbench/Subscriptions.tsx#L169-L190)
