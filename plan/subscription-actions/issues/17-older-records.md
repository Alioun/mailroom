# How should Mailroom match older subscription records?

Status: open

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
- [How a mute matches mail without a list identifier](../../../src/unsubscribe/mute.rs#L42-L58)
