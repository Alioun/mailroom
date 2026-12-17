# Where should Mailroom file future messages?

Status: open

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [Which messages belong to one subscription?](04-identity.md), [Which actions should Mailroom offer?](05-methods.md), [What can each action status claim?](14-status-evidence.md)

## Question

Where should the user find a newsletter that skips the inbox, and what should happen when another rule matches it?

Today's mute saves a local rule that marks matching messages as read. Saving the rule does not activate it on the mail server.

Decide how the user chooses or discovers the destination and how to stop filing future matches. What steps does the user need when only the provider can activate or remove a rule? Consider a conflicting rule, a missing folder, and an account that cannot file mail without changing its read state.

The digest is unread in the right folder. How can the user check whether the rule filed it or someone moved it later? Include a provider that stops responding after confirming activation.

## Sources

- [Current mute rule](../../../src/unsubscribe/mute.rs#L42-L91)
- [What the mute preview promises](../../../src/unsubscribe/mod.rs#L369-L375)
- [Order of filing rules](../../../docs/rules-proof.md#L25-L29)
