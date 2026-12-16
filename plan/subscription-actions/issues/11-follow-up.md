# What if mail keeps arriving?

Status: open

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [Which messages belong to one subscription?](04-identity.md), [What evidence should Mailroom keep?](09-records.md)

## Question

How should Mailroom respond when the user receives more mail after taking action?

Compare an old message found on a later scan with a new arrival, a different list from the same sender, and an arrival with no reliable date. Decide when Mailroom should report the result, suggest another action, or leave the subscription alone.

## Sources

- [Arrival evidence](../../../src/unsubscribe/candidates.rs#L412-L442)
- [Delivery results](../../../src/unsubscribe/adapters.rs#L39-L78)
