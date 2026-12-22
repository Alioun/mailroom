# How should the user recover interrupted work?

Status: resolved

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

## Comments

2026-12-22. This applies [When should a batch stop or continue?](08-partial-delivery.md) and [What evidence should Mailroom keep?](09-records.md) after a restart. [Can the user tell what happened and what remains?](12-walkthrough.md) decides the plain words for the statuses below and replaces **Resume** and **Review again** with one button.

### On reopening

Mailroom shows each action of the batch as finished, **Not started**, **Not sent** or **Outcome unknown**. It never resumes on its own.

### Resume and review again

While the original approval is within its time limit and every fact still matches, **Resume** continues the actions that never started under that approval, after a recheck. This holds even when Mailroom closed before delivery started. After the limit, the user brings the unsent actions into a fresh review.

A cancelled batch offers **Review again** instead of **Resume**. It opens a fresh review with exactly the **Not sent** requests selected. The user asked for them, so this is not a default under [What should Mailroom recommend or select by default?](06-recommendations.md). A request with an unknown outcome stays out until the user settles it.

### When the evidence is incomplete

- **Missing journal.** If the batch journal is missing or unreadable, each saved intent without a result shows **Outcome unknown**. Mailroom says it could not read the journal and offers no **Resume**.
- **Failed rollback.** The account shows that it needs reconciliation. The journal proves delivery never started, so Mailroom marks the leftover intents **Not sent**. It offers one click to remove leftover local changes, such as a saved **Keep**.
- **Copies that disagree.** If one account's copy holds a result Mailroom observed itself, Mailroom adds that event to the other account's history and cites its source. It contacts no one. Otherwise the user settles the request with **Mark sent** or **Mark not sent**, which writes to both accounts.

### Preventing repeats

A request with an unknown outcome can be sent again only after the user marks it not sent or Mailroom rules out contact. The retry is a new action. It needs its own approval, as in [What does one approval cover?](07-approval.md), and carries the duplicate warning from [What can each action status claim?](14-status-evidence.md).

An unknown outcome blocks only another request to the same list from the same address, in every account it affects. Filing and cleanup continue, so the user can still file older offers in Work. Unfinished cleanup blocks only another cleanup of the same messages, so the shared request can still go out.

A pending request to stop filing, as in [Where should Mailroom file future messages?](16-future-filing.md), survives a restart and still needs the user's recheck and approval. Only other actions on that rule in Work wait.
