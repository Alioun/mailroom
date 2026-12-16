# What can each action status claim?

Status: open

Type: HITL grilling

Label: wayfinder:grilling

Blocked by: [What does each delivery method prove?](02-delivery-evidence.md), [What survives an interrupted batch?](03-interruption-evidence.md)

## Question

How should Mailroom distinguish a reply from a server, an outcome the user reports, and an attempt whose result is unknown?

Today, a one-click error response and the user's **Mark sent** choice can both appear as **Confirmed by server**. A batch can also finish while an individual request remains uncertain.

Decide what each action and batch status promises. Compare a rejected request, an accepted email, a draft opened in Mail, and verified removal from a list. Specify when the user needs to see the source of a claim or a next step.

What evidence would verify removal of the receiving address from the selected list? For a quiet inbox, compare a saved rule with an active one. What can Mailroom verify about a message's destination and read state?

## Sources

- [One-click results](../../../src/unsubscribe/adapters.rs#L39-L47)
- [Outcomes the user records](../../../src/unsubscribe/mod.rs#L534-L560)
- [History labels](../../../ui/src/workbench/status-labels.ts#L25-L44)
- [Batch completion](../../../src/unsubscribe/batch.rs#L166-L185)
