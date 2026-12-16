# Which messages belong to one subscription?

Status: open

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [What should subscription cleanup achieve?](01-outcome.md)

## Question

What should the user be able to select separately when a sender reaches several accounts, aliases, or mailing lists?

Consider the same list at two receiving addresses, two lists from the same sender, and messages with a missing or changing list identifier. Decide when grouping changes the scope of an action and what to do when identity is uncertain.

## Sources

- [Subscription grouping](../../../src/unsubscribe/candidates.rs#L217-L281)
- [Visible accounts](../../../ui/src/workbench/Subscriptions.tsx#L209-L274)
