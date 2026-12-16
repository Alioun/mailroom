# Mailroom subscription actions

Label: wayfinder:map

## Destination

Decide how Mailroom helps the user choose subscriptions, approve actions, deliver requests, and recover interrupted batches. Define which modules own those decisions and how to test the results.

## Notes

Revisit every part of the subscription workflow. The user is open to changing methods, defaults, permissions, confirmation steps, and storage formats.

Use one case across decisions. Two accounts receive mail from the same sender. The user wants to mute one list and unsubscribe from another. Live writes are off. Suppose the user then authorizes delivery. Mailroom closes after contacting the sender but before saving the response. What can the user see and do after reopening Mailroom?

Start with the [decision tickets](issues/). Use `wayfinder` for one decision per session, `grilling` for product choices, and `improve-codebase-architecture` with `codebase-design` for module ownership. A prototype tests a choice with the user. Record each answer in its ticket and link it below.

## Decisions so far

- [What does each delivery method prove?](issues/02-delivery-evidence.md) The user needs separate evidence to verify removal from a list.
- [What survives an interrupted batch?](issues/03-interruption-evidence.md) A saved intent alone cannot tell the user whether Mailroom contacted the sender.

## Not yet specified

- How older histories and pending actions fit the chosen subscription identity and recovery model.
- What changes outside Subscriptions the chosen workflow will need in account settings, activity history, or filing rules.

## Out of scope

- Implementing the changes or sending requests to real mailing lists during planning.
- Redesigning unrelated account jobs, invoice forwarding, or Takeout imports.
