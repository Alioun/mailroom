# When should a batch stop or continue?

Status: open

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
- [Per-account delivery](../../../src/server/accounts/unsubscribe.rs#L79-L148)
- [Batch failure tests](../../../src/server/accounts/subscription_review.rs#L581-L822)
