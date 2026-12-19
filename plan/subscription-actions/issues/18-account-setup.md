# How should the user set up subscription actions?

Status: open

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [Which actions should Mailroom offer?](05-methods.md), [Where should Mailroom file future messages?](16-future-filing.md)

## Question

When an account lacks evidence or permission for an action, what can the user check or fix in Mailroom and what requires the provider?

Use the shopping alias that forwards to two accounts. One account receives the offers but cannot send from the alias. The other can send, but its provider cannot activate a filing rule through Mailroom.

Decide what belongs in account settings, what Subscriptions explains in place, and how the user reaches separate alias management. Distinguish missing setup, expired access, and a provider that cannot supply the evidence. What should the user see when a forwarding record changes or access ends?

## Sources

- [Subscriptions, addresses, and account settings](../../../ui/src/workbench/AccountWorkspace.tsx#L397-L442)
- [Provider evidence for one-click requests](../../../src/send/wiring.rs#L153-L165)
- [Limits of forwarded message headers](../../../src/census/report.rs#L27-L33)
- [Current limits on activating server rules](../../../docs/managesieve-transactions.md#L1-L5)
