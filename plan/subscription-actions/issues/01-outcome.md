# What should subscription cleanup achieve?

Status: resolved

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: None

## Question

When the user wants less mail from a sender, what outcome should Mailroom help the user reach?

Compare stopping delivery at the source, keeping mail out of the inbox, and preparing a request the user finishes elsewhere. Consider a sender that also sends receipts the user needs.

Decide what counts as success and which mail the user needs to keep receiving.

## Sources

- [Candidate report](../../../src/unsubscribe/candidates.rs#L402-L442)
- [Subscription history](../../../ui/src/workbench/Subscriptions.tsx#L884-L916)
- [What does each delivery method prove?](02-delivery-evidence.md)

## Comments

2026-12-17. The user chooses one of two goals for future mail.

- **Stop delivery.** Only verified removal of the receiving address from the selected list meets this goal. An accepted unsubscribe request is progress.
- **Quiet the inbox.** Future matches stay out of the inbox. The user can still find them, and each message keeps its read or unread state.

When Mailroom cannot reliably distinguish a newsletter from wanted mail, it leaves the ambiguous mail alone. It explains what the user could miss, such as a receipt or a security notice.

Mailroom leaves existing messages untouched unless the user makes a separate choice about them.
