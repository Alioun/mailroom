# How should Mailroom match older subscription records?

Status: resolved

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [Which messages belong to one subscription?](04-identity.md), [How should the user recover interrupted work?](10-recovery.md)

## Question

When Mailroom opens older account data, which past actions and pending requests belong to each subscription?

Today's subscription ID includes the sender address. A shop that changes its sender address can leave two histories for the same list. Consider the reverse case too. An older mute by sender could cover two newsletters that the user wants to manage separately.

Decide what the user sees when older records match one list, several lists, or none. Which saved rules can still apply without widening their scope?

An old record shows an interrupted unsubscribe request in one account. What evidence connects it to the shared alias in both accounts so Mailroom can avoid a second request?

Older history keeps one status per action and no events. How does Mailroom show those records beside new events without claiming a source it never recorded?

An older record holds a saved intent with no events and no journal entry. Which list does it block from another request?

## Sources

- [Fields that identify a subscription](../../../src/unsubscribe/candidates.rs#L14-L20)
- [Account and subscription ID](../../../src/unsubscribe/candidates.rs#L312-L316)
- [History lookup](../../../src/unsubscribe/candidates.rs#L418-L422)
- [Saved actions and mute rules](../../../src/unsubscribe/mod.rs#L66-L101)
- [How a mute matches mail and marks it read](../../../src/unsubscribe/mute.rs#L42-L71)

## Comments

2026-12-22. This applies [Which messages belong to one subscription?](04-identity.md) to records saved before the history in [What evidence should Mailroom keep?](09-records.md).

### Match a record to a list

- **One list.** An older record belongs to a list when messages still in the account reproduce its saved ID and carry that list's identifier. If the sender or list identifier has changed since, Mailroom joins the record only on the evidence that [Which messages belong to one subscription?](04-identity.md) requires.
- **Several lists.** A record whose saved ID matches only messages without a list identifier may cover every list from that sender to that address. It appears once under **Earlier records** in **Subscriptions**, and each list it may cover links to it. No list's status changes.
- **No list.** The record stays under **Earlier records** with its sender, method, time and status. Mailroom says it cannot tell which list the record belongs to. If evidence turns up later, Mailroom attaches the record to that list.

Mailroom saves each proven match with its evidence and time as a new event, so deleting mail later leaves the match in place.

### Show older records

Each older record is a single entry marked **Earlier record**, with its saved status and time. It names a source only where the record proves one, such as the provider or list operator for a saved reply code, or the user for their own mark. Otherwise it says the source was not recorded. The original stays unchanged, and new events follow it.

An older **Keep** appears in the history but stops no suggestions or follow-up.

The follow-up in [What if mail keeps arriving?](11-follow-up.md) applies only if the record proves acceptance and matches exactly one list. The grace period counts from the record's saved time.

### Unsettled older requests

An older request with an unknown outcome blocks new requests to its list. Without a proven list, it blocks new requests to every list it could cover. If only the sender is known, that is every list from that sender. This is wider than the block in [How should the user recover interrupted work?](10-recovery.md) because the record cannot name its list. Filing, **Keep** and cleanup continue.

If the record could cover a list on the shared alias, it blocks the shared request in Personal and Work. Mailroom shows the record as belonging to both accounts only with the shared-alias evidence from [Which actions should Mailroom offer?](05-methods.md).

**Mark sent** or **Mark not sent** lifts every block from that record. After **Mark sent**, a new request to any list the record could cover warns that it may repeat the old one.

### Older mutes

An unchanged older mute keeps working exactly as saved. Every list it covers shows the rule and names the other lists it covers. The rule marks mail read, so it never counts as **Quiet the inbox**, and its label says so. For each list, the user can approve a replacement that keeps the read state. Mailroom never widens, splits or changes the older rule on its own.

If the rule could catch a receipt, it raises **Needs attention** and names the receipts. Mailroom offers to stop the rule or replace it with a narrower verified one. The rule runs until the user approves a change.
