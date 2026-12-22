# Which modules should own the subscription rules?

Status: resolved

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

- [Single account](https://github.com/Alioun/mailroom/blob/273a082/src/server/accounts/unsubscribe.rs#L151-L269)
- [Combined review](../../../src/server/accounts/subscription_review.rs#L310-L430)
- [Today's 14-day check](../../../src/unsubscribe/candidates.rs#L421-L442)
- [Delivery tests](../../../src/server/accounts/wiring_tests.rs#L706-L955)
- [Workbench method checks](../../../ui/src/workbench/Subscriptions.tsx#L53-L71)

## Comments

2026-12-22. One module owns every subscription rule. One server route calls it.

### Who owns what

| Module | What it owns |
| --- | --- |
| Subscription rules | Matching records to lists, older records included. Status, blocks on requests and filing rules, follow-up, setup states, and what an approval covers or sets aside. The module works from saved facts and the current time and contacts no one. |
| Batch runner | Saving the plan, running and cancelling its steps, and recording each event. The runner writes a shared request's events to both accounts. |
| Adapters | One each for the one-click request, email, the mail app, the browser, the filing rule and the alias provider. An adapter reports what it observed and never sets a status. |
| Wording | One workbench file with the plain sentence for each status in English and German. |
| Backlog | Cleanup of existing mail, including the block on another cleanup of the same messages. |

The user also considered one module per rule. Every caller would then combine status, blocks and follow-up in the right order. Shared helpers in today's places would leave each caller to apply the rules itself.

| Change | Today | With one rules module |
| --- | --- | --- |
| Add a failure outcome | The adapter, the review check, the follow-up check, the stored account state, the overview and the workbench | The adapter, the rules module and the wording file |
| Add a delivery method | The review, the adapter, both server routes and the workbench's own list of external methods | A new adapter, the rules module and the wording file |

### What changes for callers

- **One route.** The route for several accounts also handles one account and settles unknown outcomes. The single-account route goes away.
- **Blocks.** The limits in [How should the user recover interrupted work?](10-recovery.md) replace today's account-wide blocks between subscription requests and Backlog. An unfinished invoice email no longer blocks subscription actions.
- **Follow-up.** The rules module compares each message's own arrival date with the request. A message that arrived on day 13 stays expected even if the user looks on day 20.
- **Synthetic mail.** Fake adapters take the same path as the real ones. The separate path for synthetic mail goes away.

### Data from before the update

Older entries stay unchanged, as [How should Mailroom match older subscription records?](17-older-records.md) requires. The user cannot continue a batch that was interrupted before the update. Its unfinished requests show **Outcome unknown** unless the journal proves that delivery never started. An older Mailroom version cannot open the updated account data, as with earlier storage changes.

### Tests that must survive a refactor

Tests call the rules module with saved facts, or the server route with fake adapters. They check only what a caller can see.

1. The user chooses **Keep** in Personal while the review is open. Mailroom sets the shared request aside, and the Work filing rule still runs.
2. One batch mixes a one-click request, an email, a filing rule and **Keep** in two accounts. A failure stops only the actions that depend on it.
3. Mailroom closes after contacting the shop but before saving the reply. Both accounts show **Outcome unknown**. Mailroom sends nothing twice and blocks only another request to the same list from the same address.
4. Mailroom closes before delivery starts. The user can continue the batch while the approval holds.
5. After an accepted request, a message on day 13 is expected and a message on day 15 needs attention.
6. An older request that may cover several lists blocks requests to each of them until the user settles it.
7. Every status has a sentence in both languages.

### When the user tries the three fixes

The user tries the fixes from [Can the user tell what happened and what remains?](12-walkthrough.md) in the real screens with synthetic mail. This happens before those screens may send a real request.
