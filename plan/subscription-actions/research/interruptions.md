# What survives an interrupted batch?

In the [two-account case](../map.md#L11-L15), A mutes a list and B selects one-click unsubscribe for another list from the same sender. After a crash, **Muted** on A and **Uncertain** on B fit two histories. Mailroom may have stopped before contacting the sender or after receiving the reply. The batch journal can sometimes rule out contact. The workbench cannot see that journal.

## What survives each step

The [combined route](../../../src/server/accounts/subscription_review.rs#L140-L179) groups selections by account ID and processes A before B in sorted order. With live writes off, the local vault allows preview and local-only confirmation. A mixed confirmation needs permission for the entire request, including A's mute. The [workbench prompts for live writes](../../../ui/src/workbench/Subscriptions.tsx#L1100-L1124). The [server checks permission](../../../src/server/accounts/subscription_review.rs#L318-L376) before consuming the [in-memory confirmation](../../../src/confirmation.rs#L207-L279). Preview alone leaves no batch or new action history.

After revalidation and adapter setup, the server [takes snapshots and builds both accounts' changes in memory](../../../src/server/accounts/subscription_review.rs#L366-L425). Each account save includes all its [history entries](../../../src/unsubscribe/mod.rs#L448-L492) and any [mute rule](../../../src/unsubscribe/mute.rs#L93-L109). The [batch journal](../../../src/unsubscribe/batch.rs#L120-L185) records account progress separately. On every [account read](../../../src/census/store.rs#L1160-L1170), Mailroom [turns stored `intent` into `uncertain` in memory](../../../src/census/store.rs#L1543-L1547).

With an intact journal, the order of writes limits what could have happened. Process death skips rollback and error reporting.

| Interruption | What the server can establish | What history shows |
| --- | --- | --- |
| Initial `staged` journal write fails | No account save or delivery starts. | Neither action. |
| Process dies after staging, after saving A, or after saving B | Both journal rows still say `staged`. Delivery has not started. The journal skips individual save updates. | Neither action, A muted alone, or A muted and B uncertain, respectively. |
| An account save returns an error | If A fails, the server skips B. If B fails, the server [tries to restore A](../../../src/server/accounts/subscription_review.rs#L66-L74) only. The server marks the failing account `failed` and attempts to record `rolled_back` or `rollback_failed`. If that update fails, the journal can remain `staged`. Delivery never starts. | A successful restore removes the mute. A failed or interrupted restore can leave it. Even the failing account may show a change. |
| Writing `executing` fails | Both account saves stand. The server stops before delivery without rollback. The journal can still say `staged`. | A muted, B uncertain. |
| Restart between accounts | The server must save A's `completed` row before starting B. If A still reads `persisted` under `executing`, B never started. Once A reads `completed`, B's `persisted` row also fits a crash during B's request. | A muted, B uncertain in both cases. |
| Process dies after contact but before saving B's result | The journal records no per-action start. B still has its intent. The sender may have acted. | A muted, B uncertain. |
| Execution or a result save returns an error | The server stops, keeps earlier saves and attempts to record `partially_failed` with the account error. An error writing that record leaves no reliable failure marker. | Earlier results remain. B shows its last readable state. |
| An account completion write or the final journal write fails | The account result precedes its journal update. Failure after A stops B. After B, both results can survive under `executing`, even with both rows `completed`. | A stays muted. B shows its saved result, or uncertainty if execution stopped at A. |

An error can follow a [complete frame write](../../../src/census/store.rs#L855-L870), [account replacement](../../../src/census/store.rs#L892-L915), or [journal replacement](../../../src/acquisition/accounts/lifecycle.rs#L1101-L1120) if a later sync fails. Reload to see which version survived.

The [unencrypted `subscription-batches.json` journal](../../../src/unsubscribe/batch.rs#L5-L118) joins accounts to history by entry ID. It keeps up to 32 batches, limits reads to 1 MiB, and prunes forgotten accounts. The [combined view](../../../src/server/accounts/subscription_review.rs#L236-L308) returns an empty batch list on read errors. It returns `batches` alongside account histories and never resumes execution.

## What a result proves

The [wired executor](../../../src/server/accounts/unsubscribe.rs#L79-L148) saves each result separately. A lost [HTTP reply](../../../src/unsubscribe/one_click.rs#L99-L120) or [final SMTP reply](../../../src/send/smtp.rs#L385-L406) returns `uncertain` as a normal [adapter outcome](../../../src/unsubscribe/adapters.rs#L23-L114). Execution continues, so the batch can finish `completed` with `uncertain` or `not_sent`. Any HTTP status yields `http_observed`. SMTP acceptance yields `submitted`. Neither proves removal. Mail app preparation starts as `prepared` and stays there if the launcher fails or the process dies after opening Mail but before saving. Only a saved `handed_off` records the launch.

## What the workbench shows

The [single-account route](../../../src/server/accounts/unsubscribe.rs#L205-L268) saves intents before the same executor, with no batch journal or rollback. The workbench uses the combined route even for one account. Its [response schema](../../../ui/src/subscriptions-api.ts#L7-L23) omits batches and SMTP detail. If the workbench loses the [confirmation response](../../../ui/src/workbench/Subscriptions.tsx#L340-L391), it keeps the old view until [reload](../../../ui/src/workbench/Subscriptions.tsx#L169-L206). Even a completed batch can look untouched.

[History](../../../ui/src/workbench/Subscriptions.tsx#L884-L1023) shows sender, method, status and controls. Even in [all-accounts mode](../../../ui/src/workbench/Subscriptions.tsx#L209-L247), it omits the account, list, HTTP code and manual resolution. The [recovering accounts notice](../../../ui/src/workbench/Subscriptions.tsx#L445-L452) concerns [account recovery](../../../src/census/store.rs#L669-L671), separate from batch interruption.

An unresolved intent or uncertainty blocks further confirmation for that account. For either status, **Recover** checks the [synthetic transport's separate acknowledgment](../../../src/unsubscribe/synthetic.rs#L176-L193). A missing or mismatched acknowledgment stays uncertain. With real adapters, **Mark sent** and **Mark not sent** [record the user's judgment](../../../src/unsubscribe/mod.rs#L494-L560) without resending or updating the batch. A user-marked one-click request gets the same ["Confirmed by server" badge](../../../ui/src/workbench/status-labels.ts#L25-L29) as an observed response.

## What the tests establish

- The [two-account tests](../../../src/server/accounts/subscription_review.rs#L514-L821) use `keep`. `pre_execution_save_failure_rolls_back_earlier_accounts_and_records_rolled_back_batch`, `rollback_restore_failure_records_rollback_failed_when_persisted_intent_remains` and `mid_execution_failure_preserves_prior_completion_and_records_partially_failed_batch` inject returned errors. The simulated timeout bypasses the adapters.
- [`an_uncertain_unsubscribe_message_is_resolved_by_the_owner_and_never_resent`](../../../src/server/accounts/wiring_tests.rs#L527-L579) drops the SMTP reply after receiving the message. [`confirmation_token_safe_history_independent_effects_and_recovery`](../../../src/unsubscribe/tests.rs#L373-L422) reloads the account and reopens the synthetic transport in one process.
- [`sigkill_halfway_through_a_frame_rolls_back_to_the_previous_save`](../../../src/census/store/journal_tests.rs#L404-L456) kills a store writer. The [subscription test hook](../../../src/unsubscribe/synthetic.rs#L195-L209) only pauses. The [documented restart script](../../../docs/unsubscribe.md#L39-L43) is absent at `6baf047`. The two-account crash windows and journal write failures follow from code order alone.
