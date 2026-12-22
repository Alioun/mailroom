# Can the user tell what happened and what remains?

Status: resolved

Type: HITL prototype

Label: wayfinder:prototype

Blocked by: [What should Mailroom recommend or select by default?](06-recommendations.md), [How should the user recover interrupted work?](10-recovery.md), [What if mail keeps arriving?](11-follow-up.md), [How should the user set up subscription actions?](18-account-setup.md)

## Question

Can the user predict which lists will change, then tell which actions still need attention after an interruption?

Compare alternative workflows with the user in a prototype using invented subscriptions. Cover the two-account case in the map, a changed selection, and a new arrival after recovery. Include the state before approval and the first view after restart.

The user reads the digest in Personal and leaves it unread in Work. Can the user tell why only Work qualifies for review and what **Keep** in Personal protects?

Add a Shopping rule in Work and an exception that files the digest in Newsletters, as in [Where should Mailroom file future messages?](16-future-filing.md). Have the user find the Work digest in Newsletters from Subscriptions. Can the user tell whether a provider record links the rule to this delivery? Preview removing the digest exception. Can the user predict that the next digest will go to Shopping and find the earlier copy again?

Have the user hide a selection with a filter, edit several lists, then switch to one account and refresh. Can the user predict which choices changed, which need restoring, and which will reach approval?

With live writes off, have the user review **Keep**, a filing rule, and a shared unsubscribe request. Can the user tell which choices took effect and why the others are blocked?

Have the user cancel a batch halfway through its requests. Can the user tell which requests went out, which were not sent, and which changes remain in place?

One account receives mail through the alias but lacks permission to send from it. Can the user tell why direct email is unavailable and find a verified alternative? Can the user reach the setting in [How should the user set up subscription actions?](18-account-setup.md), run the test and return to the same list?

The user skips cleanup of existing mail. Can the user find the unread newsletter and the shop's receipt, then check that older messages stayed untouched?

Then open Backlog from Subscriptions for 80 offers across four pages. Include a starred coupon and an offer with no reliable date. Can the user tell which messages each bulk selection covers? Have the user move one offer on another device before approval. Can the user explain what changed and which messages remain selected?

Show one shared request with a missing reply, one rejected request, and one active filing rule. Can the user identify the affected accounts and which actions need attention? Then show trusted proof of removal for the shared alias. Can the user distinguish the verified removal from the unknown outcome of the original request?

Show Recent actions after the user sends the shared request, copies a link and clears **Keep**. Can the user find the copied link and the cleared **Keep** in Subscriptions?

Have Mailroom close after the user approves a batch, then reopen once within the approval's time limit and once after it. Can the user tell when **Resume** continues the batch and when a fresh review is needed?

Show one daily offer that arrives 20 days after an accepted request and one that arrives after verified removal. Can the user tell why both need attention and which next steps apply to each?

Show an older unsettled request that may cover both the daily offers and the weekly digest, as in [How should Mailroom match older subscription records?](17-older-records.md). Can the user tell why both lists are blocked and how to settle the request? Then show an older mute that could catch a receipt. Can the user tell what the rule covers and what each offered change would do?

Have the alias stop forwarding to Personal, where the user chose **Keep**. Can the user tell what changed and why the shared request needs a new review?

Record where the user expects to review, stop, or resume work. Link the prototype and the evidence behind the chosen interaction.

## Sources

- [Subscription review](../../../ui/src/workbench/Subscriptions.tsx#L807-L880)
- [Action history](../../../ui/src/workbench/Subscriptions.tsx#L884-L1018)
- [Prototype with all four workflows](https://github.com/Alioun/mailroom/blob/71ccaf18d7aa0fa8e5c9652985cb9aa525bcc790/plan/subscription-actions/prototype/subscription-walkthrough.html), on a throwaway branch. Download the file and open it in a browser.

## Comments

2026-12-22. The user tried three workflows and marked every area as unclear. They asked to combine two of them, and the result became workflow D. The user chose D and still found three areas unclear: which mail will change, stopping and resuming, and results. The fixes below answer the biggest problem the user named in each area. The user has not tried these fixes. [Which modules should own the subscription rules?](13-ownership.md) says when they will.

### Where the user works

- **Choose.** Subscriptions is one list grouped into **Needs attention**, **Your choices**, **Worth reviewing**, **In progress or done** and **Everything else**. Opening a list shows its card in place. Checkboxes change several lists at once.
- **Card.** The card asks one question: stop the list, or decide for each account. A small table shows where the next message goes in each account, now and after approval.
- **Your choices.** One bar says how many choices are ready, which ones a search hides and which are set aside, as in [What should Mailroom recommend or select by default?](06-recommendations.md). The screen calls the set-aside choices "on hold" and offers a way to bring them back.
- **Review.** The user checks the chosen actions on one page, then approves them as [What does one approval cover?](07-approval.md) requires.
- **Stop and resume.** Progress and unfinished work sit at the top of Subscriptions, sorted into **Done**, **Needs you** and **Did not go out**.

### Words on screen

Screens lead with a plain sentence, such as "Waiting for Larkfield" or "Did Larkfield get your request?". Larkfield is the prototype's invented shop. The exact status names from [What can each action status claim?](14-status-evidence.md) and [How should the user recover interrupted work?](10-recovery.md) stay in the records and in each action's history. A plain sentence never claims more than the status does.

One button replaces **Resume** and **Review again**. It reads "Continue with 3" while the approval holds. It reads "Check 3 and continue" after the approval expires or the user stops the batch. The approval rules stay the same.

A problem with a clear best step shows that step first and the rest under "Other options".

### Fixes the user has not tried

| Still unclear in workflow D | Fix |
| --- | --- |
| The review page is too much to read. | One sentence per list says what changes in which account. The table and the single actions open on demand. |
| The user cannot tell why they must check again. | The page says when the user approved and what changed since, or that nothing changed. It explains that approvals last a few minutes because mail and rules can change. |
| The user cannot tell whether they are finished. | After an accepted request, the list says "You're done for now." It gives the date after which a new message moves the list to **Needs attention**. |
