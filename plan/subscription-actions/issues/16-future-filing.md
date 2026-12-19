# Where should Mailroom file future messages?

Status: resolved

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
- [Current destination fields](../../../ui/src/workbench/Subscriptions.tsx#L566-L588)
- [How the test account checks newly created folders](../../../docs/imap-folder-provisioning.md#L7-L11)
- [Order of filing rules](../../../docs/rules-proof.md#L25-L29)
- [Priority of existing provider rules in the test setup](../../../docs/managesieve-transactions.md#L7-L13)
- [Protection for edited rules](../../../src/unsubscribe/mute.rs#L110-L134)
- [Limits of comparing predicted and observed folders](../../../docs/landing-comparison.md#L15-L19)

## Comments

2026-12-19. This extends **Quiet the inbox** in [Which actions should Mailroom offer?](05-methods.md). The example files the weekly digest in Work only.

### Choose and find the destination

Suggest a newsletter folder or label in Work, such as Newsletters. Let the user choose another folder or label or the account's normal archive. Show the account and full destination before activation. In **Subscriptions**, show both and let the user open or search for that list's messages there.

If the destination is missing, offer to create it with explicit approval or let the user choose an existing one. Verify that the destination is usable before activating the rule.

If the provider can only file by marking mail read, explain the limitation and leave delivery unchanged. Offer any verified alternative that preserves read state.

### Resolve overlaps

| What Mailroom finds | What the user can do |
| --- | --- |
| An existing rule already gives the requested result | Show the rule, its verified effect, and where to manage it. Avoid creating a duplicate. |
| A Shopping rule would file the digest elsewhere | Show where the digest would go under each rule. Offer an explicit exception for this digest alone only if Mailroom can verify that all other mail stays unaffected. |
| The exception could affect a receipt or Mailroom cannot verify its scope | Leave the rules unchanged. Explain the conflict and offer to review the existing rule or choose a compatible destination. |

### Set up and check filing

If only the provider can activate or remove the rule, show the exact match, destination, and steps for setup or removal. Offer to check the result. If Mailroom cannot verify it, let the user record completing the steps. Keep the provider's state unverified and offer to check again.

Apply the evidence rules in [What can each action status claim?](14-status-evidence.md). From **Subscriptions**, the user can open a matching message and inspect its location, evidence of whether its read state changed, and any provider record linking the rule to that delivery.

### Change or stop filing

Mailroom can change or remove only an unchanged rule it can identify as its own. If someone edited the rule, show the differences and guide the user through the provider's settings. Preserve those edits.

- **Change destination.** Preview the new routing, verify the destination, and recheck conflicts. Switching from Newsletters to Reading affects only future matches.
- **Stop filing.** Preview where the next digest should go and explain any uncertainty. Removing the exception may leave the Shopping rule in control.
- **Destination lost.** If the provider confirms the folder or label disappeared, flag the problem and show what Mailroom can verify. Offer to repair or stop the rule with the user's approval.
- **Provider unreachable.** If the user asks to stop filing, keep the request visible as pending. Never send it automatically. Ask the user to recheck the rule before proceeding.
