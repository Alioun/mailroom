# Subscription actions

Mailroom reviews mailing lists as separate subscriptions. A subscription is one account, one receiving address and one List-Id. The screen groups subscriptions by sender across all accounts. Senders rank by the unread volume of their subscriptions over 12 months, and the sender name breaks a tie. Subscriptions rank by unread volume, then by account and subscription key. Each subscription has its own checkbox and method, and no checkbox approves a whole sender. One confirmation covers exactly the selected list.

## One route

`POST /api/accounts/subscription-review` in `src/server/accounts/subscription_review.rs` serves the whole screen. It takes four commands:

- `open` returns the report, the history and the saved mutes of every account, plus the accounts that still need recovery.
- `preview` shows exactly what the selected actions would do and offers a receipt to confirm.
- `confirm` recomputes the preview, asks for the native confirmation, saves every approval and then carries the requests out.
- `resolve` records what the user found out about a request with an unknown outcome. It never sends the request again.

A confirmed request goes through a `Delivery` from `src/unsubscribe/delivery.rs`. `Live` reaches the sender's server, the user's mail provider and Apple Mail. `Synthetic` serves the made-up mailbox, answers every request with success, and contacts and opens nothing. Both share the same preview, confirmation, saving and history. A live request needs a `policy::WritePermit`, so a server without live writes answers 403 before it reads an account or its credentials.

## Candidate facts

The report reuses census classification and the pinned PSL. It keeps distinct receiving addresses and List-Ids separate, ranks by unread 12-month volume, and uses a stable subscription identifier to break ties. People lists, platform senders, unknown flags, partial census, unresolved recipients and missing relay originals prevent recommendations. The five-message and six-calendar-month boundaries are inclusive. A Seen message's Date is a message date, not an observed read time.

Account-state version 34 keeps what happened to each action as ordered events with a time and a source: Mailroom, the user's provider, the list operator or the user. `unsubscribe::events` derives the current status from them and never changes a saved event. Entries from earlier versions stay as they were saved, and later events are kept beside them. While a message still proves which list such an entry belongs to, Mailroom saves the list and the receiving address, so deleting the mail later keeps the match.

`unsubscribe::subscription_rules` reduces each record to one claim, which says what its evidence proves. The history and Recent actions carry the claim and whether it needs attention. `ui/src/workbench/subscription-wording.ts` holds the English and German sentence for each claim and each follow-up result. A type check and a Rust test fail when a sentence is missing.

Account-state version 5 adds encrypted unsubscribe history and owned mute overrides. Versions 1 through 4 migrate without invented approvals or flag coverage. Each message now records whether its flags were observed. A metadata refresh supplies that evidence. The report displays the last complete census time and its age when available, without inventing a freshness threshold. Existing census, workspace, export, backlog and invoice writers preserve the aggregate.

## Method authority and effects

Caller JSON cannot supply provider evidence or choose a delivery. The made-up mailbox stamps its own newsletters as the provider `mx.fake.test`.

The automatic method parses HTTPS conservatively, rejects credentials and ambiguous authorities, checks every DNS answer for nonpublic IPv4/IPv6 destinations, binds the checked peer addresses, and refuses redirects.

`unsubscribe::one_click` sends the one-click request. It resolves the host once, refuses the whole request when any answer is loopback, private, link-local or otherwise nonpublic, connects to a checked address, verifies the certificate for the host and writes one `POST` of `List-Unsubscribe=One-Click`. A 3xx status is recorded and its Location is never followed. A failure before the request is written records `not_sent`; a missing status after it records `uncertain`. Responses show the status code and the URI host. Tests run it against local TLS fakes through a fixture resolver.

An unsubscribe message goes through the SMTP client described in `docs/invoices.md`. It carries the previewed target, receiving address, subject and body, with framing fixed by the review time `as_of`. The confirmation names the SHA-256 of exactly those bytes, and submission rebuilds and compares them before sending. The accepted outcome is `submitted`. This method needs a second confirmation, because the message leaves from the user's address.

The mail-app path never opens the default `mailto:` handler. Finder opens Apple Mail, which composes a new message with the parsed target, subject and body from the receiving address. The path closes the draft unsaved and fails when Mail does not take that sender. It records `handed_off`, never sent. A `mailto:` link with a literal `#` is refused.

The confirmation names these requests as `one_click_post`, `smtp_send` and `mail_app_handoff`. Mailroom prepares the endpoints of every selected account before it saves any approval, so a missing endpoint stops the whole review. The screen takes the availability of a review from the server.

One-click authority comes from the census's recorded provider evidence (`unsubscribe::authority`). The topmost Authentication-Results header must carry the provider's authserv-id, no other header may claim it, a `dkim=pass` result there must name the message's DKIM-Signature by `header.d` (and `header.s` and a `header.b` prefix where recorded), and every signature it names must cover both List-Unsubscribe and List-Unsubscribe-Post, each present exactly once. Gmail's authserv-id is `mx.google.com`. mailbox.org's is not yet established, so its mail offers no one-click POST. Anything missing or unknown offers none.

The one-click POST carries no cookies, no referrer and no unrelated headers. A mailto copy card contains the exact recipient, receiving identity, subject and body. Browser and alias-retirement preparation launch nothing.

A dedicated full HMAC binds state, census, workspace revision, exact subscriptions, source/header digests, methods, hosts, roles, destinations, displayed effects and compiled proof. The server recomputes the preview before accepting confirmation. Invoice and proof-download receipts cannot authorize unsubscribe.

Mailroom saves each approval before the request starts and saves the result after it. A request without a saved result stays uncertain. An uncertain request blocks only another request to the same list at the same address, as `unsubscribe::subscription_rules` defines. The block holds in every account, because one list can reach one address through two of them. One review also refuses two requests that could reach the same list. When the saved record cannot name its list, it blocks every list it could mean. Messages without a list identifier count as any list from their sender to that address. The user lifts the block by recording what happened. HTTP status, mail handoff and actual unsubscribe success remain separate. Success stays unknown. A request to a list has no Undo.

The encrypted account keeps the exact approved link, or the sender, recipient and subject of the approved message. It never keeps a message body. Responses and logs leave the link out and contain hosts and opaque digests. Transient exact copy cards stay in protected responses and component memory. Browser storage is unused. The encrypted original census retains original headers.

## Mutes

A mute creates an owned `user.mute.*` override. It matches the full List-Id header with Sieve `header :is` and ASCII casemap semantics, or exact From with a List-Id-absent guard when List-Id is absent. It also restricts the receiving address and account. It never substitutes a domain match. Duplicate List-Id evidence remains a distinct ambiguous subscription and prevents mute availability. Gmail observations combine Seen flags. Pin conflicts block confirmation.

The folder segment is configurable for each role and sits beneath the configured role root. Mutes mark future messages read. Recipient safety and guards retain precedence; invoice copies remain independent before filing. Missing flag capability omits the entire read-marking rule. Production deployment and retroactive movement/read marking remain unavailable.

Mute writes preserve unrelated configuration semantics but serialize the override document canonically. YAML comments and original formatting are not preserved. Removal previews the compiled rules without the unchanged owned override. A changed rule or patch causes rejection so user edits survive. Removing the rule changes future routing only.

## Follow-up

Follow-up starts only when a reply proves that a request was accepted and the request names exactly one list. A changed sender address keeps the follow-up when the list identifier and the receiving address stay the same. Each new message counts by its own arrival date. One that arrives within 14 days of the request is expected, and a later one needs attention. Refreshing old mail does not qualify. Missing acceptance or arrival evidence stays unknown.

## Verification entry points

- `cargo test --locked` covers candidate boundaries, provider evidence, URL, DNS and peer refusal, confirmation, migration of saved state, one-click and SMTP outcomes against local TLS servers, blocking across accounts, mute proof and later arrivals.
- `./scripts/verify-sieve.sh` compares emitted Sieve with independent check-sieve and Pigeonhole executions. It includes exact, other, substring and case-varied lists; recipient safety; guards; read capability; From fallback; and copy preservation. Fresh-cache cases do not establish persistent provider cache behavior.
- `ui/scripts/verify-workbench.mjs` drives the built interface against the made-up mailbox.

The confirmation checks the whole list before it saves any approval, and it saves all approvals before the first request. Each account keeps its own history. The accounts do not share one atomic transaction, so a crash between two saves can leave an uncertain record for a request that never started.
