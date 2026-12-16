# How should the user recover interrupted work?

Status: open

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [When should a batch stop or continue?](08-partial-delivery.md), [What evidence should Mailroom keep?](09-records.md)

## Question

What should happen on reopening Mailroom with a partly delivered batch?

Walk through an untouched account, a confirmed delivery attempt, an uncertain request, and a failed rollback. Include a missing or unreadable journal. Decide when Mailroom can resume, when the user can retry or record an outcome, and when neither has enough evidence.

Explain how Mailroom prevents accidental repeats and which other work can continue while one entry remains uncertain.

## Sources

- [Current resolution choices](../../../src/unsubscribe/mod.rs#L494-L560)
- [Batch history response](../../../src/server/accounts/subscription_review.rs#L293-L308)
- [Workbench history data](../../../ui/src/subscriptions-api.ts#L7-L23)
- [Activity history](../../../src/server/accounts/overview.rs#L375-L400)
