# What if mail keeps arriving?

Status: open

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [Which messages belong to one subscription?](04-identity.md), [What evidence should Mailroom keep?](09-records.md)

## Question

How should Mailroom interpret a new arrival given the user's goal?

The shop sends another newsletter after accepting an unsubscribe request. What changes if the shop had already verified removal of the exact alias from that list?

How does that differ from a newsletter the user wanted to read later? Compare a message that stays unread outside the inbox with one that reaches the inbox.

Compare an old message found on a later scan with a new arrival, a different list from the same sender, and an arrival with no reliable date. Decide when Mailroom should report the result, suggest another action, or leave the subscription alone.

When can a list return to ordinary review suggestions? Compare a rejected unsubscribe request with a filing rule the user removed.

## Sources

- [Arrival evidence](../../../src/unsubscribe/candidates.rs#L412-L442)
- [Delivery results](../../../src/unsubscribe/adapters.rs#L39-L78)
