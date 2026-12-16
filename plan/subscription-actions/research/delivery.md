# What does each delivery method prove?

None of these methods verifies that the list operator removed a particular address. That would take separate evidence from the operator, such as a membership record or an explicit confirmation for that list and address. [RFC 2369 §3.2](https://www.rfc-editor.org/rfc/rfc2369.html#section-3.2) defines an unsubscribe command. [RFC 8058 §3](https://www.rfc-editor.org/rfc/rfc8058.html#section-3) defines how to request automatic removal. Neither defines a removal receipt.

Google [recommends 48 hours](https://support.google.com/a/answer/14229414?hl=en#howlong-unsubscribe) and explains that [other lists from the same sender can continue](https://support.google.com/a/answer/14229414?hl=en#prevent-unsubscribe-all). Elapsed time, silence, or mail to a second account cannot establish the first account's membership.

## One-click eligibility

[RFC 8058 §3.1](https://www.rfc-editor.org/rfc/rfc8058.html#section-3.1) specifies one `List-Unsubscribe` field with one HTTPS URI identifying the list and recipient. Other non-HTTP schemes may accompany it. One `List-Unsubscribe-Post` field carries only `List-Unsubscribe=One-Click`. Under [§4](https://www.rfc-editor.org/rfc/rfc8058.html#section-4), one valid DKIM signature must cover both fields in its `h=` list. Without it, receivers SHOULD NOT offer one-click.

The sender MUST NOT redirect the POST. [Section 3.2](https://www.rfc-editor.org/rfc/rfc8058.html#section-3.2) requires consent before the receiver posts the pair as form data. The request must omit cookies, HTTP authorization, and other context. A [manual visit](https://www.rfc-editor.org/rfc/rfc8058.html#section-1) can require another step.

Mailroom [checks the headers and recipient](../../../src/unsubscribe/candidates.rs#L318-L356) and requires one trusted `Delivered-To`, [unambiguous or absent List-Id](../../../src/unsubscribe/candidates.rs#L284-L293), and [no recognized alias markers](../../../src/unsubscribe/candidates.rs#L100-L117). The [authentication check](../../../src/unsubscribe/authority.rs#L123-L171) matches a provider's recorded `dkim=pass` to signatures that cover both fields. Mailroom [trusts `mx.google.com` for Gmail and has no configured identifier for mailbox.org](../../../src/send/wiring.rs#L153-L165). This depends on the provider filtering forged results, as [RFC 8601 §5](https://www.rfc-editor.org/rfc/rfc8601.html#section-5) requires.

## What the real adapters observe

With live writes off, [Mailroom blocks confirmation](../../../src/server/accounts/subscription_review.rs#L318-L343) of any selection containing a POST, SMTP submission, or Mail handoff. A vault account can still preview actions and confirm local changes under the [write policy](../../../src/policy.rs#L55-L79).

| Result | Evidence and limits |
| --- | --- |
| [HTTPS POST](../../../src/unsubscribe/one_click.rs#L63-L120) | Destination, connection, or TLS failure before writing gives `NotSent`. A write failure or unreadable reply gives `Uncertain`. [`HttpObserved`](../../../src/unsubscribe/adapters.rs#L31-L47) records the code from the [first line only](../../../src/unsubscribe/one_click.rs#L166-L177), even an interim 1xx. Mailroom follows no redirect and ignores the response body. |
| [Local email submission](../../../src/send/smtp.rs#L367-L405) | Mailroom submits the [confirmed message](../../../src/unsubscribe/adapters.rs#L64-L78) from the receiving address. Failure before the message body leaves it unsent, even if the server saw the addresses. A final 2xx after the end of data gives `Submitted`. Both an earlier failure and a final rejection give `NotSent`. The stored SMTP outcome distinguishes them. A failed message write or lost final reply gives `Uncertain`. |
| [Mail draft](../../../src/unsubscribe/adapters.rs#L91-L114) | `HandedOff` means the [Mail script](../../../src/send/handoff.rs#L80-L138) reported success after checking the sender and requesting a visible draft. A launcher error leaves `Prepared`, even if Mail already created the draft. The user can [edit, send, or discard it](https://www.rfc-editor.org/rfc/rfc6068.html#section-3). Mailroom observes none of those choices. |
| [Browser link](../../../src/unsubscribe/mod.rs#L353-L365) | Mailroom prepared a URL for copying. It [makes no browser request](../../../src/server/accounts/unsubscribe.rs#L89-L98). A visit or submission remains unknown. |
| [Local mute](../../../src/unsubscribe/mute.rs#L42-L69) | Mailroom [saves a rule](../../../src/unsubscribe/mute.rs#L93-L133) for the account and recipient, matching the full List-Id or exact From when List-Id is absent. It requests filing and marking future matches read. [Saving it](../../../src/unsubscribe/mod.rs#L369-L376) neither deploys it nor changes existing mail or list membership. |

## How far a reply goes

[HTTP status codes](https://www.rfc-editor.org/rfc/rfc9110.html#section-15) describe the server's response. [200](https://www.rfc-editor.org/rfc/rfc9110.html#section-15.3.1) reports success and [204](https://www.rfc-editor.org/rfc/rfc9110.html#section-15.3.5) reports fulfillment without content. [202](https://www.rfc-editor.org/rfc/rfc9110.html#section-15.3.3) accepts work that might never finish. [Redirects](https://www.rfc-editor.org/rfc/rfc9110.html#section-15.4) require further action. A [4xx](https://www.rfc-editor.org/rfc/rfc9110.html#section-15.5) or [5xx](https://www.rfc-editor.org/rfc/rfc9110.html#section-15.6) reports an error without establishing membership.

[SMTP 354](https://www.rfc-editor.org/rfc/rfc5321.html#section-4.1.1.4) invites the message body. [RFC 5321 §4.2.5](https://www.rfc-editor.org/rfc/rfc5321.html#section-4.2.5) assigns delivery responsibility to the server only after final acceptance. A final 4xx or 5xx forbids that server from delivering this attempt. Even a later [delivery notification](https://www.rfc-editor.org/rfc/rfc3464.html#section-2.3.3) establishes delivery to the address, leaving list processing unknown.

## Lost replies and duplicates

Mailroom [rejects replay of a recorded review](../../../src/unsubscribe/mod.rs#L452-L489). It [saves the result after the external action](../../../src/server/accounts/unsubscribe.rs#L109-L147). A crash before sending and a crash after receiving a reply can leave the same saved `Intent`. A [user resolution](../../../src/unsubscribe/mod.rs#L534-L560) can set `HttpObserved`, `Submitted`, or `NotSent` without a reply. The `resolved` field identifies that source.

Neither [the POST](../../../src/unsubscribe/one_click.rs#L124-L137) nor [SMTP submission](../../../src/unsubscribe/adapters.rs#L65-L71) supplies the review ID for duplicate detection. [RFC 9110 §9.2.2](https://www.rfc-editor.org/rfc/rfc9110.html#section-9.2.2) discourages automatic POST retries unless the client knows repetition is safe or the first request had no effect. [RFC 5321 §4.5.3.2.6](https://www.rfc-editor.org/rfc/rfc5321.html#section-4.5.3.2.6) warns that retrying after a final reply timeout can deliver multiple copies. Any suppression of duplicate commands depends on the list operator.
