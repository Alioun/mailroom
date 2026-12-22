# Mailroom subscription actions

Label: wayfinder:map

## Destination

Decide how Mailroom helps the user choose subscriptions, approve actions, deliver requests, and recover interrupted batches. Define which modules own those decisions and how to test the results.

## Notes

Revisit every part of the subscription workflow. The user is open to changing methods, defaults, permissions, confirmation steps, and storage formats.

Use one case across decisions. A shopping alias forwards daily offers from a shop to two accounts. The shop also sends a weekly digest and receipts. The user wants to stop the daily offers, file the digest outside one account's inbox, and keep the receipts. Live writes are off. Suppose the user then authorizes an unsubscribe request for the alias. Mailroom closes after contacting the sender but before saving the response. What can the user see and do after reopening Mailroom?

Start with the [decision tickets](issues/). Use `wayfinder` for one decision per session, `grilling` for product choices, and `improve-codebase-architecture` with `codebase-design` for module ownership. A prototype tests a choice with the user. Record each answer in its ticket and link it below.

## Decisions so far

- [What does each delivery method prove?](issues/02-delivery-evidence.md) The user needs separate evidence to verify removal from a list.
- [What survives an interrupted batch?](issues/03-interruption-evidence.md) A saved intent alone cannot tell the user whether Mailroom contacted the sender.
- [What should subscription cleanup achieve?](issues/01-outcome.md) The user chooses verified removal or a quiet inbox that preserves read state. Existing mail needs a separate choice.
- [Which messages belong to one subscription?](issues/04-identity.md) The user selects lists by account and receiving address, with one unsubscribe choice for a list sent to a shared alias.
- [Which actions should Mailroom offer?](issues/05-methods.md) The user can send a verified request, finish it in another app, file future mail, or keep a subscription.
- [What should Mailroom recommend or select by default?](issues/06-recommendations.md) Mailroom suggests lists with recurring unread inbox mail. Each fresh review starts with no lists or actions selected.
- [What can each action status claim?](issues/14-status-evidence.md) Mailroom leads with the goal's status and names the source of each result. A batch can finish with actions that still need attention.
- [How should the user handle existing mail?](issues/15-existing-mail.md) The user opens Backlog from Subscriptions to review selected inbox messages. Undo protects later edits.
- [Where should Mailroom file future messages?](issues/16-future-filing.md) The user chooses a verified destination per account and sees how other rules affect delivery.
- [What does one approval cover?](issues/07-approval.md) One native confirmation covers a batch's external effects. Any change to what the user saw voids approval for the affected actions.
- [When should a batch stop or continue?](issues/08-partial-delivery.md) A failure stops only the actions that depend on it. Cancel stops new actions, and finished work stays in place.
- [What evidence should Mailroom keep?](issues/09-records.md) Each account's encrypted history keeps an append-only list of sourced events and is the authority for results. The shared journal holds no personal data.
- [How should the user recover interrupted work?](issues/10-recovery.md) Mailroom never resumes on its own. Resume works only within the approval's time limit, and an unknown outcome blocks only another request to the same list from the same address.
- [What if mail keeps arriving?](issues/11-follow-up.md) A new arrival needs attention more than 14 days after an accepted request, at once after verified removal, and whenever mail under a filing rule reaches the inbox.
- [How should Mailroom match older subscription records?](issues/17-older-records.md) An older record joins a list only on proof. An unsettled older request blocks requests to every list it could cover, and older mutes keep working as saved.
- [How should the user set up subscription actions?](issues/18-account-setup.md) Account settings show what each action needs, its state and any fix. Subscriptions explains a gap in place and links to the setting.
- [Can the user tell what happened and what remains?](issues/12-walkthrough.md) Subscriptions groups lists by what they need, and one page reviews the chosen actions. Screens use plain sentences for statuses. The user has not yet tried three fixes for parts they still found unclear.
- [Which modules should own the subscription rules?](issues/13-ownership.md) One module owns every subscription rule, and one server route calls it. The user tries the three fixes with synthetic mail before the screens may send a real request.

## Not yet specified

## Out of scope

- Implementing the changes or sending requests to real mailing lists during planning.
- Redesigning unrelated account jobs, invoice forwarding, or Takeout imports.
