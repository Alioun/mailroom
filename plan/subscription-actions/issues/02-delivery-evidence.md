# What does each delivery method prove?

Status: resolved

Type: AFK research

Label: wayfinder:research

Blocked by: None

## Question

What can Mailroom verify after a one-click request, an email submission, or a handoff to a mail app?

Use primary sources to distinguish acceptance, delivery, and removal from a list. Include eligibility for one-click requests, redirects, failures before submission, lost replies, and any guarantees about duplicate requests. Compare the evidence with a local mute or a prepared link.

Identify what each result proves, what remains unknown, and which claims depend on the provider. Cite the relevant passages. Use documentation and source code only.

## Sources

- [Delivery adapters](../../../src/unsubscribe/adapters.rs#L20-L114)
- [Method eligibility](../../../src/unsubscribe/candidates.rs#L328-L391)

## Comments

Resolved in the [delivery research](https://github.com/Alioun/mailroom/blob/research/subscription-delivery/plan/subscription-actions/research/delivery.md). A one-click response reports HTTP status. SMTP acceptance transfers delivery responsibility to the submission server. A Mail handoff opens a draft, a prepared link stays local, and a mute saves a routing rule. Only the list operator can confirm removal for the address and list. A lost reply leaves the outcome unknown, and repeating the request can duplicate it.
