# What evidence should Mailroom keep?

Status: open

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [What survives an interrupted batch?](03-interruption-evidence.md), [Which actions should Mailroom offer?](05-methods.md), [What can each action status claim?](14-status-evidence.md)

## Question

What must Mailroom remember about each action and batch so the user can inspect the result after a restart?

Compare a record in the account history with a shared batch journal. Decide which record to trust when they disagree. Include a draft opened in Mail, an email accepted for delivery, a lost response, and an outcome the user reports.

Set limits on the personal data stored, who can read it, and how long it survives. Include account removal, a locked vault, and restored data.

## Sources

- [Account history](../../../src/unsubscribe/mod.rs#L48-L83)
- [Batch records](../../../src/unsubscribe/batch.rs#L5-L118)
- [Account removal](../../../src/acquisition/accounts/lifecycle.rs#L595-L615)
