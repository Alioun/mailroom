# Which actions should Mailroom offer?

Status: resolved

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [What should subscription cleanup achieve?](01-outcome.md), [What does each delivery method prove?](02-delivery-evidence.md), [Which messages belong to one subscription?](04-identity.md)

## Question

Which actions help the user stop delivery or quiet the inbox, and what evidence should make each one available?

Consider a direct request, a draft in Mail, a browser link, a local mute, keeping mail, and retiring an alias. Compare replacing or removing methods with adding another.

What evidence can identify a list when its identifier is missing or link a new identifier to an old one? How can Mailroom verify that two accounts receive copies through one subscribed alias? Consider uncertain recipients and missing evidence about the sender.

Specify what happens locally, what leaves the device, what the user must finish elsewhere, and what the user can reverse.

## Sources

- [Current methods](../../../src/unsubscribe/mod.rs#L36-L45)
- [Available methods](../../../src/unsubscribe/candidates.rs#L328-L401)
- [Preview effects](../../../src/unsubscribe/mod.rs#L321-L384)
- [How Mail checks the draft's sender](../../../src/send/handoff.rs#L81-L86)

## Comments

2026-12-17. Mailroom verifies the list, subscribed address, and sender's instructions before offering a request, draft, or link. It withholds any option it cannot verify and explains why. Independently verified choices remain available. The protections in [Which messages belong to one subscription?](04-identity.md) apply throughout.

### Evidence for the list and address

- A missing list identifier requires an explicit trusted record or an authenticated statement. Either must name the exact list and subscribed address. When the identifier changes, the evidence must explicitly link the old and new identifiers.
- For a shared alias, Mailroom requires the alias provider's current forwarding record and matching delivery evidence in both accounts. Only then does it offer one shared unsubscribe choice naming both accounts.
- Direct email requires verified permission to send from the exact subscribed address. Delivery to an alias alone cannot establish that permission. Never substitute another address.

### Actions the user can choose

| Action | What happens and what the user controls |
| --- | --- |
| One-click request | Mailroom sends the request to the verified one-click URL for that list and address. |
| Unsubscribe by email | Mailroom sends the request from the verified subscribed address to the list's verified unsubscribe address. |
| Editable draft | The mail app must confirm the exact subscribed address as the sender. The user can then edit, discard, or send the draft there even if Mailroom cannot send directly. |
| Checked link | Mailroom checks the link without visiting it. The user can copy it without contacting the shop or open it in a browser. A visit can identify the user. The user completes any remaining steps on the site. |
| Quiet the inbox | Where supported, Mailroom offers to activate and remove a filing rule on the selected account. Elsewhere it guides the user through setup. The rule keeps future matches findable outside the inbox with their read state intact. Removing it affects future mail only. |
| Keep | Mailroom remembers the choice locally and stops asking about this subscription until the user clears it. Delivery stays unchanged. |

Mailroom cannot undo a sent request. Acceptance counts as progress. Only verified removal meets the goal of stopping delivery.

The user can follow a link from Subscriptions to manage and retire aliases separately. Retiring an address can affect unrelated mail, so subscription cleanup never disables the alias.
