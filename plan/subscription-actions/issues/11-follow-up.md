# What if mail keeps arriving?

Status: resolved

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [Which messages belong to one subscription?](04-identity.md), [What evidence should Mailroom keep?](09-records.md)

## Question

How should Mailroom interpret a new arrival given the user's goal?

The shop sends another newsletter after accepting an unsubscribe request. What changes if the shop had already verified removal of the exact alias from that list?

How does that differ from a newsletter the user wanted to read later? Compare a message that stays unread outside the inbox with one that reaches the inbox.

The user requests removal from daily offers on Monday. Tuesday's scan first finds Sunday's offer and one with no reliable delivery date. Mailroom offers Sunday's message in a fresh cleanup. Neither message warrants follow-up as a new arrival.

The same shop also delivers a new offer and its weekly digest on Tuesday. Which of those two deliveries warrants follow-up? Decide when to report the result, suggest another action, or leave the subscription alone.

When can a list return to ordinary review suggestions? Compare a rejected unsubscribe request with a filing rule the user removed.

## Sources

- [Arrival evidence](../../../src/unsubscribe/candidates.rs#L412-L442)
- [Delivery results](https://github.com/Alioun/mailroom/blob/273a082/src/unsubscribe/adapters.rs#L39-L78)
- [How should the user handle existing mail?](15-existing-mail.md)

## Comments

2026-12-22. Only a new arrival counts, as [How should the user handle existing mail?](15-existing-mail.md) and [What evidence should Mailroom keep?](09-records.md) define it.

### Stop delivery

- **Removal unverified.** An arrival within 14 days of an accepted request shows with that request as expected while the shop processes it. It raises no **Needs attention**. A later arrival raises **Needs attention** with three suggestions: finish on the shop's site through a checked link, quiet the inbox for this list meanwhile, or send one more request as a new action with its own approval. Mailroom never resends on its own.
- **Removal verified.** An arrival raises **Needs attention** at once, with no grace period. The history keeps the verification and adds the arrival as a new event. Mailroom suggests quieting the inbox for this list.

### Quiet the inbox

A digest that stays out of the inbox with its read state kept shows the goal working and needs no follow-up. A digest that reaches the inbox raises **Needs attention** and offers to check the rule.

On Tuesday, the new offer arrives one day after Monday's request, so it shows as expected with no follow-up. The weekly digest needs follow-up only if it reaches the inbox.

### Where follow-up shows

Follow-up appears with the earlier action in **Subscriptions** and raises **Needs attention** on that action's Recent actions row. Mailroom sends no system notifications.

To leave the subscription alone, the user chooses **Keep**. It ends follow-up for that list and address until the user clears it.

### Returning to ordinary suggestions

- After a rejected request, the list shows the rejection with next steps. It stays out of ordinary suggestions until the user dismisses the rejection.
- After the user removes a filing rule, the list returns at once. Suggestions count only inbox deliveries after the removal.
