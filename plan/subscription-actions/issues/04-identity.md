# Which messages belong to one subscription?

Status: resolved

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [What should subscription cleanup achieve?](01-outcome.md)

## Question

What should the user be able to select separately when a sender reaches several accounts, aliases, or mailing lists?

Consider the same list at two receiving addresses and two lists from the same sender. If the list identifier changes or is missing, what evidence separates a newsletter from a receipt or security notice?

Decide when grouping changes the scope of an action. Identify which messages Mailroom must leave alone and how to explain the risk to the user.

## Sources

- [Subscription grouping](../../../src/unsubscribe/candidates.rs#L217-L281)
- [Visible accounts](../../../ui/src/workbench/Subscriptions.tsx#L209-L274)
- [Current bulk selection](../../../ui/src/workbench/Subscriptions.tsx#L618-L630)

## Comments

2026-12-17. The user can select each mailing list separately for each receiving address in each account. Aliases count as distinct addresses. The shop's daily offers and weekly digest remain separate even when they share a sender.

Selecting the shop adds only eligible lists visible on the current page. Mailroom shows each included list with its account and receiving address.

If one subscribed alias forwards a newsletter to two accounts, the user can file each account's copy independently. Mailroom shows one unsubscribe choice for that list and alias. It names both accounts and explains that removing the alias from the list stops that newsletter for both.

When the sender address changes, Mailroom keeps one subscription and its history if reliable evidence still identifies the same list. If the list identifier changes, Mailroom joins the histories only when reliable evidence links both identifiers to the same list. A matching sender and subject alone cannot establish that link. If the identifier is missing, selection requires equally reliable evidence specific to that list.

Mailroom blocks every subscription action that could affect a receipt. For example, a newsletter and a receipt may share a list identifier or arrive through the same alias. Mailroom explains the conflict and what the user could miss. Independently verified choices remain available.
