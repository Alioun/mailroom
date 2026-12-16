# What should subscription cleanup achieve?

Status: open

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: None

## Question

When the user wants less mail from a sender, what outcome should Mailroom help the user reach?

Compare stopping delivery at the source, keeping mail out of the inbox, and preparing a request the user finishes elsewhere. Consider a sender that also sends receipts the user needs.

Choose what counts as success for the user and what Mailroom should say when it cannot verify that outcome.

## Sources

- [Candidate report](../../../src/unsubscribe/candidates.rs#L402-L442)
- [Subscription history](../../../ui/src/workbench/Subscriptions.tsx#L884-L916)
