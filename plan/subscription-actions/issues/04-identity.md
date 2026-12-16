# Which messages belong to one subscription?

Status: open

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [What should subscription cleanup achieve?](01-outcome.md)

## Question

What should the user be able to select separately when a sender reaches several accounts, aliases, or mailing lists?

Consider the same list at two receiving addresses and two lists from the same sender. If the list identifier changes or is missing, what evidence separates a newsletter from a receipt or security notice?

Decide when grouping changes the scope of an action. Identify which messages Mailroom must leave alone and how to explain the risk to the user.

## Sources

- [Subscription grouping](../../../src/unsubscribe/candidates.rs#L217-L281)
- [Visible accounts](../../../ui/src/workbench/Subscriptions.tsx#L209-L274)
