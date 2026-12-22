# Which modules should own the subscription rules?

Status: open

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [Can the user tell what happened and what remains?](12-walkthrough.md), [How should Mailroom match older subscription records?](17-older-records.md)

## Question

Which decisions belong together behind a small interface, and how can tests exercise the same behavior as callers?

Trace one selection through the workbench, both server routes, the delivery adapters, and recovery. Compare the cost of changing a method or adding a failure outcome in each proposed design. Decide which rules should have a single owner and which differences justify distinct adapters.

Name the observable tests that should survive a refactor. Cover changed approvals, mixed selections, and a restart between delivery and recording the result. Identify any compatibility decisions still needed before implementation.

Decide which module derives a status from an action's events and which one writes the same events to both accounts for a shared request.

Decide which module owns the blocking rules in [How should the user recover interrupted work?](10-recovery.md), so Backlog and subscription review apply them the same way.

Decide which module owns the 14-day grace period and the other follow-up rules in [What if mail keeps arriving?](11-follow-up.md), so suggestions and **Subscriptions** apply them the same way.

Today's check compares the 14 days with the review time and then flags any new arrival after the request, even one from inside the grace period. Decide how the owning module judges each message by its own arrival date.

Decide which module matches older records to lists and applies their blocks, as [How should Mailroom match older subscription records?](17-older-records.md) defines them.

Decide which module owns the setup states in [How should the user set up subscription actions?](18-account-setup.md) and the evidence behind them, so settings and **Subscriptions** agree.

Decide which module turns a status into its plain sentence, so every screen uses the same words, as [Can the user tell what happened and what remains?](12-walkthrough.md) requires. Decide when the user tries the three fixes listed there.

## Sources

- [Single account](../../../src/server/accounts/unsubscribe.rs#L151-L269)
- [Combined review](../../../src/server/accounts/subscription_review.rs#L310-L430)
- [Today's 14-day check](../../../src/unsubscribe/candidates.rs#L421-L442)
- [Delivery tests](../../../src/server/accounts/wiring_tests.rs#L706-L955)
- [Workbench method checks](../../../ui/src/workbench/Subscriptions.tsx#L53-L71)
