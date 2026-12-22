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

- [Delivery adapters](https://github.com/Alioun/mailroom/blob/273a082/src/unsubscribe/adapters.rs#L20-L114)
- [Method eligibility](../../../src/unsubscribe/candidates.rs#L328-L391)

## Comments

2026-12-16. The [delivery evidence](https://github.com/Alioun/mailroom/blob/0e53b9378aa80dab4436af431acd73b8db2d7018/plan/subscription-actions/research/delivery.md) distinguishes a one-click response, an email accepted for delivery, and a draft opened in Mail. A prepared link stays local. A mute saves a filing rule. None of these results verifies that the list operator removed the address. Repeating a request after a lost reply can duplicate it.
