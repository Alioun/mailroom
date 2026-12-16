# Which actions should Mailroom offer?

Status: open

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [What should subscription cleanup achieve?](01-outcome.md), [What does each delivery method prove?](02-delivery-evidence.md)

## Question

Which actions help the user stop delivery or quiet the inbox, and what evidence should make each one available?

Consider a direct request, a draft in Mail, a browser link, a local mute, keeping mail, and retiring an alias. Compare replacing or removing methods with adding another. Account for uncertain recipients, forwarded messages, and missing evidence about the sender.

Specify what happens locally, what leaves the device, what the user must finish elsewhere, and what the user can reverse.

## Sources

- [Current methods](../../../src/unsubscribe/mod.rs#L36-L45)
- [Available methods](../../../src/unsubscribe/candidates.rs#L328-L401)
- [Preview effects](../../../src/unsubscribe/mod.rs#L321-L384)
