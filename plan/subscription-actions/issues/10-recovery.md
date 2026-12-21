# How should the user recover interrupted work?

Status: open

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [When should a batch stop or continue?](08-partial-delivery.md), [What evidence should Mailroom keep?](09-records.md)

## Question

What should happen on reopening Mailroom with a partly delivered batch?

Walk through an untouched account, a confirmed delivery attempt, an uncertain request, and a failed rollback. Include a missing or unreadable journal. Decide when Mailroom can resume, when the user can retry or record an outcome, and when neither has enough evidence.

Explain how Mailroom prevents accidental repeats and which other work can continue while one entry remains uncertain.

The reply to a shared unsubscribe request is missing. Can the user still file older offers in Work? If cleanup in Work stops midway, can the user send a shared request that affects both Work and Personal?

The user approves a batch, and Mailroom closes before delivery starts. After restart, can delivery still use that approval, or does the user review the batch again?

The user cancels a batch halfway, and Mailroom closes while one request is in progress. After restart, how does the user bring the requests that were not sent into a fresh review?

Work was unreachable when the user asked to stop filing the digest. After restart, does the pending request to stop filing survive, and which other actions may continue while it waits?

After a restart, Personal's history records the shared request as accepted for delivery, and Work's records only its intent. Which check or user step settles the request for both accounts?

## Sources

- [Current resolution choices](../../../src/unsubscribe/mod.rs#L494-L560)
- [Batch history response](../../../src/server/accounts/subscription_review.rs#L293-L308)
- [Workbench history data](../../../ui/src/subscriptions-api.ts#L7-L23)
- [Activity history](../../../src/server/accounts/overview.rs#L375-L400)
- [Backlog checks for a pending unsubscribe](../../../src/server/accounts/backlog.rs#L97-L102)
- [Subscription review checks for unfinished Backlog work](../../../src/server/accounts/subscription_review.rs#L370-L375)
