# What can each action status claim?

Status: resolved

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [What does each delivery method prove?](02-delivery-evidence.md), [What survives an interrupted batch?](03-interruption-evidence.md)

## Question

How should Mailroom distinguish a reply from a server, an outcome the user reports, and an attempt whose result is unknown?

Today, a one-click error response and the user's **Mark sent** choice can both appear as **Confirmed by server**. A batch can also finish while an individual request remains uncertain.

Decide what each action and batch status promises. Compare a rejected request, an accepted email, a draft opened in Mail, and verified removal from a list. Specify when the user needs to see the source of a claim or a next step.

What evidence would verify removal of the receiving address from the selected list? For a quiet inbox, compare a saved rule with an active one. What can Mailroom verify about a message's destination and read state?

## Sources

- [One-click results](https://github.com/Alioun/mailroom/blob/273a082/src/unsubscribe/adapters.rs#L39-L47)
- [Email submission results](../../../src/send/smtp.rs#L74-L86)
- [Opening a draft in Mail](https://github.com/Alioun/mailroom/blob/273a082/src/unsubscribe/adapters.rs#L91-L114)
- [Local effects of preparing a link, saving a rule, and choosing Keep](../../../src/unsubscribe/mod.rs#L353-L378)
- [Outcomes the user records](../../../src/unsubscribe/mod.rs#L534-L560)
- [History labels](../../../ui/src/workbench/status-labels.ts#L25-L44)
- [Batch completion](../../../src/unsubscribe/batch.rs#L166-L185)

## Comments

2026-12-18. Lead with the status of the user's goal for the list and subscribed address. Then name the specific result, its source, and any next step in plain language. Keep reply codes in the details. [Can the user tell what happened and what remains?](12-walkthrough.md) decides the plain sentence that screens lead with for each status below.

### Stop delivery

Show **Removal verified** only when the list operator or its authorized service provides trusted confirmation of removal. The confirmation must identify the exact list and subscribed address. A generic thank-you page or a period without mail leaves removal unverified.

Until then, show **Removal unverified** and explain what happened.

| Evidence | What Mailroom can report |
| --- | --- |
| The shop answers a one-click request | Say whether the shop acknowledged the request, accepted it for later processing, redirected it, rejected it, or reported an error. An interim reply leaves the final result unknown. |
| The sending mail server gives a final reply | Distinguish **Accepted for delivery** from **Rejected by the mail server**. Acceptance means the server took responsibility for delivery. |
| Mailroom can rule out sending | Say **Not started** if execution never began or **Not sent** if it stopped before sending the request. |
| Mailroom cannot establish the result | Show **Outcome unknown** and the last verified step. Warn the user to check before trying again because a second request could duplicate the first. |
| The user records a finding | Show **User marked sent** or **User marked not sent** alongside Mailroom's evidence. If a reply is missing, say so and show the last verified step. Keep the warning to check whether the first request went through before risking a duplicate. |

A saved intent alone leaves the outcome unknown. If Mailroom loses a reply and later receives trusted proof of removal, update the goal to **Removal verified**. Preserve the unknown result of the original request and any user report.

### Manual steps and local choices

Report only the step Mailroom observed. Say **Draft opened** when the mail app confirms it opened the draft. If Mailroom can only confirm preparation, ask the user to check the app before creating another draft. The user still decides whether to send it.

Say whether Mailroom prepared a link, the user copied it, or the browser opened it. Tell the user what remains to finish on the shop's site. Opening a draft or a link leaves submission unconfirmed.

**Keep** records a local preference. Delivery stays unchanged.

### Quiet the inbox

**Saved locally** leaves activation unverified. Show **Active** when the provider confirms activation. If the provider becomes unreachable, show when Mailroom last verified activation, mark the current state unknown, and offer to check again.

Verify a filing result only for a real matching message. The user must be able to find it in the intended destination. It must be absent from the inbox and retain its read state. Report each fact Mailroom can establish. To confirm that the read state stayed the same, use reliable observations before and after filing or an explicit provider record.

Credit the rule only if separate evidence shows it filed that message. The user could have moved the unread digest to the right folder.

### Batches

List each action with every account it affects. Count it once and group the counts by outcome. A shared unsubscribe request names both Personal and Work. Filing the digest in Work brings the total to two actions.

Lead with **Needs attention** if a problem remains or the user has a step to finish. Omit the label otherwise.

A single rejection or a missing reply requires **Needs attention** even after processing finishes. If one rule is active, one request was rejected, and one reply is missing, show all three results under that heading.

If all requests were accepted, all removals remain unverified, and the user has nothing to do, show **Removal unverified** with the accepted count. Processing can finish before the user reaches the goal.
