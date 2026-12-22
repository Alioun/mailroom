# When should a batch stop or continue?

Status: resolved

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [What survives an interrupted batch?](03-interruption-evidence.md), [What does one approval cover?](07-approval.md)

## Question

If one action fails, which other actions may proceed, and what should happen to changes Mailroom already saved?

Compare a missing delivery method before the first request with a failure after another account has sent a request. Include cancellation, a permission change during execution, a local **Keep** choice, and a filing rule the provider has already activated.

Work creates the Newsletters folder, but the provider refuses to activate the digest rule. What happens to the new folder and the remaining actions? Consider a message the user has already moved into that folder.

Define the order of checks and delivery, the point at which each action takes effect, and what Mailroom can still roll back.

## Sources

- [Batch execution](../../../src/unsubscribe/batch.rs#L120-L185)
- [Per-account delivery](https://github.com/Alioun/mailroom/blob/273a082/src/server/accounts/unsubscribe.rs#L79-L148)
- [Batch failure tests](../../../src/server/accounts/subscription_review.rs#L581-L822)

## Comments

2026-12-21. This applies [What does one approval cover?](07-approval.md) once delivery starts.

### Before any contact

Mailroom saves every account's intents before it contacts anyone. If saving fails for any account, Mailroom restores the accounts it already saved and sends nothing. The user learns that the batch did not start. If restoring an account fails, Mailroom names that account as needing reconciliation before the user retries.

### Delivery order

Mailroom runs changes it can undo, such as creating a folder or activating a rule, before requests it cannot recall, such as one-click requests and sent mail. A cancellation or an account-wide failure then leaves the fewest effects that cannot be reversed.

### When an action fails

A failure stops only the actions that depend on it. For example, if creating a folder fails, activating its rule stops. Every other action proceeds, and the failure needs attention.

An account-wide condition, such as lost access, a rejected login or an unreachable server, counts as a change to what the review showed. Mailroom sets aside that account's actions that depend on the condition and continues with the rest of the batch.

### Cancellation

Cancel stops Mailroom from starting new actions. An action already in progress finishes or becomes **Outcome unknown**. The remaining actions show as not sent, and the user can review them again.

### Finished work

Local choices such as **Keep** stay saved, and external changes stay in place. Mailroom reports them and offers to undo each external change it can reverse, through a new approval.

Work creates Newsletters, but the provider refuses to activate the digest rule. Mailroom keeps the folder and reports the refusal. It offers to retry activation or choose another destination. It offers to delete the folder only while the folder is empty, and only with the user's approval. If the user already moved a message into the folder, Mailroom leaves the folder in place.
