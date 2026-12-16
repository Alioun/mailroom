# What survives an interrupted batch?

Status: claimed

Assignee: Alioun

Type: AFK research

Label: wayfinder:research

Blocked by: None

## Question

After a crash, which records can distinguish work that never started from work that may have reached a sender?

Trace a batch with two accounts through preview, saving each intent, rollback, delivery, and saving each result. Include a lost reply, a failed journal write, a failed rollback, and a restart between accounts. Compare the single-account route.

For each interruption, identify what the server can recover, what the workbench can show, and what remains ambiguous. Separate tests that simulate returned errors from evidence about process termination.

## Sources

- [Batch journal](../../../src/unsubscribe/batch.rs#L52-L185)
- [Combined review](../../../src/server/accounts/subscription_review.rs#L344-L430)
- [History in the workbench](../../../ui/src/workbench/Subscriptions.tsx#L884-L1018)
