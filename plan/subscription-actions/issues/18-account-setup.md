# How should the user set up subscription actions?

Status: resolved

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [Which actions should Mailroom offer?](05-methods.md), [Where should Mailroom file future messages?](16-future-filing.md)

## Question

When an account lacks evidence or permission for an action, what can the user check or fix in Mailroom and what requires the provider?

Use the shopping alias that forwards to two accounts. One account receives the offers but cannot send from the alias. The other can send, but its provider cannot activate a filing rule through Mailroom.

Decide what belongs in account settings, what Subscriptions explains in place, and how the user reaches separate alias management. Distinguish missing setup, expired access, and a provider that cannot supply the evidence. What should the user see when a forwarding record changes or access ends?

## Sources

- [Subscriptions, addresses, and account settings](../../../ui/src/workbench/AccountWorkspace.tsx#L397-L442)
- [Provider evidence for one-click requests](../../../src/send/wiring.rs#L153-L165)
- [Limits of forwarded message headers](../../../src/census/report.rs#L27-L33)
- [Current limits on activating server rules](../../../docs/managesieve-transactions.md#L1-L5)

## Comments

2026-12-22. This decides how the user supplies the evidence and permissions that [Which actions should Mailroom offer?](05-methods.md) requires.

### Where setup lives

Each account's settings list what its subscription actions need, with the state, the last check and any fix. **Subscriptions** explains a gap next to the affected choice and links to that exact setting. After the fix, the user returns to the same list.

### Why an action is unavailable

- **Not set up** offers the setup step.
- **Access expired** shows the last successful check and offers to reconnect.
- **Not available from this provider** offers no fix. It names the choices that still work.

If the user can set up a filing rule at the provider, **Quiet the inbox** stays available. It is labeled as guided setup, which [Where should Mailroom file future messages?](16-future-filing.md) describes.

### Connect the alias provider

The user may connect the alias provider with an API key kept in the Keychain. Mailroom uses the key only to read forwarding records and warns that the key itself could also change aliases. Disconnecting deletes the key and keeps past evidence. Without a connection, the shared request stays unavailable.

### Check sending from the alias

In settings, the user can approve one test message from the alias to the account's own address. It needs the same approval as other mail Mailroom sends, as in [What does one approval cover?](07-approval.md). Mailroom checks that the message arrives with the alias as sender. The shop is never contacted.

The proof lasts until the account's login or mail server changes, or a server refuses the alias as sender. Settings show its date, and the user can test again at any time.

### When forwarding changes

Each affected list shows the old and new forwarding with the date Mailroom noticed the change. Mailroom withholds the shared request until it has matching delivery evidence for the new forwarding and the user reviews the request again. Past requests keep the accounts they named.

If the forwarding record shows that the alias no longer forwards to Personal, a **Keep** there stays saved but no longer blocks the request, and the review mentions it. This is an exception to [What should Mailroom recommend or select by default?](06-recommendations.md). The saved **Keep** blocks the request again if forwarding returns.

### When access ends

Settings show **Access expired**. **Needs attention** appears only on pending actions, active filing rules and follow-up that depend on that access. Past results stay. A current state that Mailroom cannot check shows as unknown.

### Manage the alias

The link from a subscription opens the alias in **Addresses**. That page shows the alias's known use and links to the alias provider's site, where the user changes or retires it. Mailroom never does either.

### In the example

The account that cannot send from the alias offers no direct email until a test succeeds. The account whose provider cannot activate a rule through Mailroom offers guided setup.
