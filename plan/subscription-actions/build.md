# Build the subscription actions

This is the build order for the decisions in the [map](map.md). The decision tickets hold the rules. This file holds only the order and the state.

Each step lands on `main` by itself with its tests. Mailroom sends no real request through the new screens until the user has tried them with synthetic mail, as [Which modules should own the subscription rules?](issues/13-ownership.md) requires.

## Steps

| Step | Result | Needs | State |
| --- | --- | --- | --- |
| 1. Rules module | One module decides which lists an unknown outcome blocks and what a new arrival means. A subscription action blocks neither sorting nor invoices, and an uncertain invoice blocks no subscription action. An unfinished invoice still blocks sorting. | | Done |
| 2. Event history | Each action keeps its sourced events, and the rules module derives the status. Older entries stay unchanged as **Earlier record**. | 1 | Done |
| 3. One route | The route for several accounts also settles unknown outcomes. The single-account route and the separate synthetic path are gone. An unknown outcome blocks the same list and address in every account. | 2 | Done |
| 4. Batch runner | Actions run in the decided order. A failure or a changed fact sets aside only what depends on it. The user can stop, and can continue while the approval holds. | 3 | Done |
| 5. Wording | One workbench file holds the English and German sentence for each status. Recent actions uses it. | 2 | Done |
| 6. New screens | Subscriptions shows the grouped list, the card, the choices bar, the review page and unfinished work, with the three untested fixes. | 4, 5 | Done |
| 7. User trial | The user tries the new screens with synthetic mail. | 6 | Open |
| 8. Suggestions and Keep | Suggestions follow the 90-day rule. The user can clear **Keep**, and it ends follow-up. | 3 | Done |
| 9. Setup states | Account settings show what each action needs. The user can test sending from an alias. | 3 | Done |
| 10. Filing rules | Mailroom activates, checks, changes and removes a filing rule that keeps the read state, or guides the user through setup. | 4, 9 | Open |
| 11. Shared alias | The alias provider's forwarding record allows one request for both accounts. | 3, 9 | Open |
| 12. Existing mail | Subscriptions opens Backlog for one list and address, with Archive, File, Trash in mailbox.org and Undo. | 3 | Done |
| 13. Mark as read and Gmail Trash | Cleaning up existing mail can also mark messages as read, alone or with Archive or File, and move Gmail messages to Trash. Undo treats filing and read state separately. | 12 | Done |
| 14. macOS dialog | In local web mode, macOS asks in its own dialog before a batch or a sending test contacts anyone, as [What does one approval cover?](issues/07-approval.md) requires. | 6 | Done |
