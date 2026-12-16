# How should the user handle existing mail?

Status: open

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
- [Undo after filing](../../../docs/backlog.md#L23-L27)
