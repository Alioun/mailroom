# What survives an interrupted batch?

Status: resolved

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

## Comments

2026-12-16. The [interruption trace](https://github.com/Alioun/mailroom/blob/eb6f1e4d7489d431f8920fa8470106ab933e2c5c/plan/subscription-actions/research/interruptions.md) shows why a saved intent can reopen as uncertain even before delivery starts. An intact journal can rule out contact in some cases. The workbench omits that journal, and a completed batch can still contain an uncertain request. Batch tests simulate returned errors. The process termination test covers the account store.
