# Subscription actions

Mailroom reviews mailing lists as separate subscriptions. A subscription is one account, one receiving address and one List-Id. One confirmation covers exactly the selected actions.

## The screen

`ui/src/workbench/subscriptions/` holds the page. It shows one entry per list and receiving address, whatever sender names and accounts the mail came through. The server names the list of each row and each history entry with `list_key`, and the browser joins entries by that key alone. A saved action whose list is not proven stays an entry of its own. An entry shows the name that the message with the latest `last_arrival` gives the list in its `List-Id` header. The server leaves out a name with control or text direction characters, and the entry then shows the sender. Once that mail is gone, it shows the saved name in lowercase. The name is only for reading and never matches anything.

While a scan runs, the server refuses `open` with the code `job_running`. The page then says that Mailroom is still scanning and asks again until the lists arrive.

The page sorts the entries into **Needs attention**, **Your choices**, **Worth reviewing**, **In progress or done** and **Everything else**, by unread volume within each group. Nothing is chosen in advance. An opened entry asks whether to stop the list or to decide for each account, and a table shows where the next message goes now and after the approval. A choice that touches an account the page hides goes on hold until the user brings it back. The bar at the bottom names held choices and the ones that a search or the senders chosen under Senders hide. A bulk edit changes only the ticked lists on screen.

The review page says in one sentence per list what changes in which account. The table and each action with its sender, recipient, link or message open on demand. Emails open at once, because sent mail cannot be undone. A batch with open requests stays at the top of the page until the user continues it, checks it again or leaves the rest.

A choice keeps the account, the row and the method it was made with. If a later scan no longer offers that, the entry asks the user to choose again. "Continue" covers the open requests that have not changed since the approval, and changed ones need a new review. After **No, mark not sent**, the entry and the next review warn that the sender may already have the request. A saved filing rule comes from the account's `mutes`, so the user can remove it after the list's mail is gone.

An older problem with a list stops asking once the user took the next step for that list. **Dismiss** settles both. An unknown outcome keeps asking until the user says whether the request arrived.

## One route

`POST /api/accounts/subscription-review` in `src/server/accounts/subscription_review.rs` serves the whole screen. It takes ten commands:

- `open` returns the report, the history and the saved mutes of every account, plus the accounts that still need recovery. It also returns every batch, `journal_unreadable` when the batch journal is damaged or missing, and `requests_refused` with the reason when the server sends no request at all. `review_available` says whether the session can save choices.
- `preview` shows exactly what the selected actions would do and offers a receipt to confirm. `set_aside` names each action that cannot run, with its reason, and `input` holds the rest. It refuses only when nothing is left.
- `confirm` recomputes the preview, asks for the confirmation, saves every approval and then runs the batch. If a fact changed since the preview, it saves and sends nothing. It then answers with what it set aside and a fresh preview of the rest. The same happens when a batch holds a request and live writes were switched since the preview.
- `progress` returns the running batch.
- `cancel` stops new actions of the running batch. The action in progress finishes.
- `resume` continues an interrupted batch under its original approval. It sends only the actions that `open` marks with `can_continue`. Those still wait, nothing about them changed, and no later batch or **Keep** decided about their list.
- `remove_leftovers` removes a saved **Keep** or mute that a failed rollback left behind. A mute that the batch had removed stays removed.
- `resolve` records what the user found out about a request with an unknown outcome. It never sends the request again.
- `clear_keep` ends a saved **Keep**, together with every other **Keep** for the same list and address in that account.
- `dismiss` records that the user has seen the problem with an action. The action keeps its sentence and no longer needs attention. An action that still waits is cancelled first. A request with an unknown outcome is settled with `resolve` instead.

`clear_keep` and `dismiss` change only the saved history. They need no native confirmation and work with live writes off.

In local web mode the page can approve a batch of local choices by itself. When any action of a batch is a request, or the user tests sending from an alias, the server asks through a macOS dialog that names every action. [The confirmation page](macos-confirmation.md#the-dialog-in-local-web-mode) describes it. A cancelled dialog answers with the code `approval_cancelled` and saves nothing.

A confirmed request goes through a `Delivery` from `src/unsubscribe/delivery.rs`. `Live` reaches the sender's server, the user's mail provider and Apple Mail. `Synthetic` serves the made-up mailbox, and contacts and opens nothing. Both share the same preview, confirmation, saving and history. A live request needs a `policy::WritePermit`. A server that never sends live requests answers 403 before it reads an account or its credentials. With an unlocked vault and live writes off, the user can still save local choices such as **Keep**. Requests are then set aside as `live_writes_off`, and `resume` answers 403.

Mailroom sends no real request yet. The constant `TRIAL_PENDING` in `subscription_review.rs` refuses each one with the reason `trial_pending` until the user has tried the screens with made-up mail. Setting it to `false` lifts the refusal. Choices that contact nobody still work.

The made-up mailbox holds five lists for that trial, defined in `src/acquisition/synthetic/trial.rs`:

- "Garden news" uses two sender names, reaches both accounts and accepts a request.
- "Book corner" refuses it.
- "Travel deals" never answers, so the outcome is unknown.
- "Music weekly" interrupts its batch once after each start of the server, before its request goes out.
- "Kitchen club" can only be asked by email.

## Batches

`src/server/accounts/subscription_run.rs` runs a confirmed batch. It saves the approvals of every account first. If one account cannot be saved, it restores the others and sends nothing. The local choices take effect with that save. Requests follow, across all accounts, in the order that `subscription_rules::turn` defines.

A failed action never stops an unrelated one. When the mail server cannot be reached or refuses the sign-in, only the remaining mail of that account is set aside. Right before each request, Mailroom checks that:

- the user has not stopped the batch
- live writes are still on
- the exact link or message still matches the approval
- a sending test still proves the sender of a message, unless it is the account's own login
- in a continued batch, the approval still holds

Mailroom looks up the mail server before it checks live writes for the last time, because a lookup can take a while.

A running batch holds the operation lock, so no other command can change a list to **Keep** or add a request while it runs. `confirm` and `resume` check for those at their start. A **Keep** always sets the request aside. An added request counts when the user did not know of it. `confirm` compares with what the preview knew. `resume` compares with what the user knew when they approved the batch, by record ID, because two batches can overlap in time. `progress` and `cancel` take no lock that a batch holds.

`subscription-batches.json` records how far each action got. The file is not encrypted, so it holds only IDs, times, states and reason codes. Each action has an ID of its own in every batch, so a second attempt never shares a record with a failed first one. An action is `waiting`, `started`, `done` or `not_sent`. Mailroom saves `started` before it contacts anyone, and `done` after the account holds the result. A set-aside action also gets a `not_sent` event in the encrypted account. The event comes from the user when they stopped the batch, and from Mailroom otherwise.

The journal and the accounts together decide what an interrupted batch may still do:

- A `waiting` action can continue for five minutes after its approval. The account must hold that approval with nothing after it. The action shows as not started, and becomes not sent when the time is over.
- A `started` action without a result has an unknown outcome. Mailroom never sends it again.
- After a cancel, nothing continues. If the journal cannot save the cancel, the batch still stops, and the answer says that the user could still continue the rest if Mailroom closes before the batch ends.
- Without a readable journal, every request without a result has an unknown outcome and nothing continues. The next batch moves a damaged file to `subscription-batches.damaged-<batch id>.json` and starts a new one.
- If Mailroom closed while it saved the approvals, the batch never started, and its requests become not sent. `remove_leftovers` removes a mute only while it is still the latest one for its subscription.

Mailroom never continues a batch on its own. Batches from versions that kept one status per account still load, but nobody can continue them.

## Candidate facts

The report reuses census classification and the pinned PSL. It keeps distinct receiving addresses and List-Ids separate, ranks by unread 12-month volume, and uses a stable subscription identifier to break ties. A Seen message's Date is a message date, not an observed read time.

Account-state version 36 adds the events for a cleared **Keep** and a dismissed action. Version 34 keeps what happened to each action as ordered events with a time and a source: Mailroom, the user's provider, the list operator or the user. `unsubscribe::events` derives the current status from them and never changes a saved event. Entries from earlier versions stay as they were saved, and later events are kept beside them. While a message still proves which list such an entry belongs to, Mailroom saves the list and the receiving address, so deleting the mail later keeps the match.

`unsubscribe::subscription_rules` reduces each record to one claim, which says what its evidence proves. The history and Recent actions carry the claim and whether it needs attention. `ui/src/workbench/subscription-wording.ts` holds the English and German sentence for each claim, each follow-up result, each reason for setting an action aside and each reason for a suggestion. A type check and a Rust test fail when a sentence is missing.

Account-state version 5 adds encrypted unsubscribe history and owned mute overrides. Versions 1 through 4 migrate without invented approvals or flag coverage. Each message now records whether its flags were observed. A metadata refresh supplies that evidence. The report displays the last complete census time and its age when available, and suggestions apply the limit described below. Existing census, workspace, export, backlog and invoice writers preserve the aggregate.

## Suggestions

Mailroom suggests a list and never selects it, and it never picks a method. `subscription_rules::suggestion` applies the rule to one list at one receiving address in one account. A changed sender address or list name starts a new row, so the rule joins the messages of all rows with the same list identifier and address, and each of those rows shows the same result. Follow-up joins the same rows over all accounts, so one late message counts for the whole entry. All of these must hold:

- At least 5 messages from the past 90 days are in the inbox.
- They arrived on at least 3 different UTC dates, and at least one arrived in the past 30 days.
- All of them are marked unread.
- The list is sent in bulk, and no person writes to it.
- At least 5 of the messages prove their list and their receiving address with their own headers. The dates above come from these messages.

Arrival means the provider's delivery time (`INTERNALDATE`), never the Date header. In Gmail the `\Inbox` label marks inbox mail. Mail from an imported archive does not count. A message that names the list but leaves its receiving address or its list open never counts toward a suggestion. It prevents one when it is marked read, or when it shows that people can write to the list.

Each row carries the state, the number of messages that count and their dates. The state is `suggested`, `not_suggested`, `evidence_missing` with a gap, or `left_out` with a cause. Mailroom reports a gap when the last full scan is missing or ended more than 15 minutes before the page loaded the lists, when too few messages prove their list and address, when a delivery date or read state is unknown, or when messages of the list that are now outside the inbox are marked read.

An accepted or unknown request, a saved filing rule, a **Keep** and a rejected request leave the list out. A dismissal ends that for a rejected request. Once the user removes a filing rule, only later deliveries count. Once the user clears **Keep**, the list can be chosen by hand at once. Mailroom suggests it again after a delivery that is later than the clearing and that it had not seen by then.

The census records where a message is now. It cannot show that a message reached the inbox and was then moved or deleted. A review needs a check for changes, and a full scan is that check. The page offers one when the last scan is too old.

## What an account needs

`src/unsubscribe/setup.rs` keeps the evidence for each account and says what state each need is in. Account settings list the needs under **What subscriptions need**, with the last check and the fix. The opened list in Subscriptions names a way to ask that is missing, links to that setting and takes the user back to the same place. One account is enough to send a request, so each way appears once. The choice to file mail says for each account what its rule still needs. A way that an account can never use has no link. An account whose access expired appears once at the top of the page. `ui/src/workbench/SubscriptionSetup.tsx` holds these explanations.

| State | Meaning |
| --- | --- |
| Ready | The action can use it. |
| Not set up | The setting offers the setup step. |
| Access expired | The server refused the latest sign-in or key, or the saved password is missing. A lost connection does not count. The setting shows the last successful check and offers to reconnect. Earlier results stay. |
| Not available from this provider | There is no fix. The setting names the choices that still work. |
| Not available for this account | The account is not in the encrypted vault, for example because it uses the installed macOS setup. Mailroom only reads it. The setting gives the reason and offers no sending test, rule setup or SimpleLogin key. |
| Unknown | Mailroom could not check it, or the last check no longer holds. A rule change at the provider needs a new rule check before sorting counts as ready. |

**Sending from an alias.** Mailroom offers **Request by email** from the account's own login, or from an alias whose test message arrived. The user confirms one message from the alias to the account's login in the same way as other mail. Each message carries a random code, so nobody can predict its Message-ID. Only a complete scan that started after the preview can find the message. It must read the folder from this login's provider, so imported Takeout mail never counts. The scan also checks that the alias is still the sender. Mailroom saves the result together with the scan, so the next preview already uses it.

A preview belongs to the live-writes session it was opened in. Turning live writes on needs a fresh preview. Mailroom checks the session again right before it sends.

The proof holds for one login name and one mail server. It ends when a server refuses the alias as sender, even if the refusal comes only after `RCPT TO` or after the whole message, or does not name the address. A refused recipient leaves the proof and any test message on its way alone. A review sets aside a message as `sender_unproven` when the proof is the only thing missing. After the last mail to an alias is gone, its result stays visible and a new test waits until mail arrives there again. Mailroom checks the proof again right before each message, also in a continued batch, so a refusal stops the next approved message from that address. A new password for the same login keeps the proof.

**Alias provider.** The user can connect SimpleLogin to one account with an API key. The key could also change and delete aliases. `src/unsubscribe/setup/simplelogin.rs` can only ask for the alias list, with a GET request. The key lives beside the account password in the credential store. The account state only names which of two places holds it. A new key goes into the free place, and Mailroom deletes the old one once the state is saved. The next request deletes any key that the state does not name. Mailroom reads the list when the user connects or checks it, and records only aliases that received mail in this account. A change starts a new dated record and keeps the old one. Disconnecting saves the change first, then deletes the key. It keeps the records. Forgetting the account deletes both.

Subscriptions links each list to its alias under **Addresses & wind-down**, which shows the senders that use it, its forwarding and a link to its provider. Mailroom never changes an alias.

Account-state version 37 adds these records. The made-up mailbox contacts nothing: it delivers the test message at its next scan, and its alias moves to a second mailbox at the first check after connecting.

`POST /api/accounts/subscription-setup` serves the settings with `open`, `connect_alias_provider`, `check_alias_provider`, `disconnect_alias_provider`, `preview_test` and `send_test`.

## Method authority and effects

Caller JSON cannot supply provider evidence or choose a delivery. The made-up mailbox stamps its own newsletters as the provider `mx.fake.test`.

The automatic method parses HTTPS conservatively, rejects credentials and ambiguous authorities, checks every DNS answer for nonpublic IPv4/IPv6 destinations, binds the checked peer addresses, and refuses redirects.

`unsubscribe::one_click` sends the one-click request. It resolves the host once, refuses the whole request when any answer is loopback, private, link-local or otherwise nonpublic, connects to a checked address, verifies the certificate for the host and writes one `POST` of `List-Unsubscribe=One-Click`. A 3xx status is recorded and its Location is never followed. A failure before the request is written records `not_sent`; a missing status after it records `uncertain`. Responses show the status code and the URI host. Tests run it against local TLS fakes through a fixture resolver.

An unsubscribe message goes through the SMTP client described in `docs/invoices.md`. It carries the previewed target, receiving address, subject and body, with framing fixed by the review time `as_of`. The confirmation names the SHA-256 of exactly those bytes, and submission rebuilds and compares them before sending. The accepted outcome is `submitted`. This method needs a second confirmation, because the message leaves from the user's address.

The mail-app path never opens the default `mailto:` handler. Finder opens Apple Mail, which composes a new message with the parsed target, subject and body from the receiving address. The path closes the draft unsaved and fails when Mail does not take that sender. It records `handed_off`, never sent. A `mailto:` link with a literal `#` is refused.

The confirmation names these requests as `one_click_post`, `smtp_send` and `mail_app_handoff`. Mailroom prepares the endpoint of each request right before it sends, so a missing endpoint sets aside only the actions that need it. The screen takes `requests_refused` from the server.

One-click authority comes from the census's recorded provider evidence (`unsubscribe::authority`). The topmost Authentication-Results header must carry the provider's authserv-id, no other header may claim it, a `dkim=pass` result there must name the message's DKIM-Signature by `header.d` (and `header.s` and a `header.b` prefix where recorded), and every signature it names must cover both List-Unsubscribe and List-Unsubscribe-Post, each present exactly once. Gmail's authserv-id is `mx.google.com`. mailbox.org's is not yet established, so its mail offers no one-click POST. Anything missing or unknown offers none.

The one-click POST carries no cookies, no referrer and no unrelated headers. A mailto copy card contains the exact recipient, receiving identity, subject and body. Browser and alias-retirement preparation launch nothing.

A dedicated full HMAC binds state, census, workspace revision, exact subscriptions, source/header digests, methods, hosts, roles, destinations, displayed effects and compiled proof. The server recomputes the preview before accepting confirmation. Invoice and proof-download receipts cannot authorize unsubscribe.

Mailroom saves each approval before the request starts and saves the result after it. A request without a saved result stays uncertain, unless the batch journal proves that it never started. An uncertain request blocks only another request to the same list at the same address, as `unsubscribe::subscription_rules` defines. The block holds in every account, because one list can reach one address through two of them. Of two requests in one review that could reach the same list, the one selected first stays and the other is set aside. A request in the same review as **Keep** for that list is set aside too. When the saved record cannot name its list, it blocks every list it could mean. Messages without a list identifier count as any list from their sender to that address. The user lifts the block by recording what happened. HTTP status, mail handoff and actual unsubscribe success remain separate. Success stays unknown. A request to a list has no Undo.

The encrypted account keeps the exact approved link, or the sender, recipient and subject of the approved message. It never keeps a message body. Responses and logs leave the link out and contain hosts and opaque digests. Transient exact copy cards stay in protected responses and component memory. Browser storage is unused. The encrypted original census retains original headers.

## Mutes

A mute creates an owned `user.mute.*` override. It matches the full List-Id header with Sieve `header :is` and ASCII casemap semantics, or exact From with a List-Id-absent guard when List-Id is absent. It also restricts the receiving address and account. It never substitutes a domain match. Duplicate List-Id evidence remains a distinct ambiguous subscription and prevents mute availability. Gmail observations combine Seen flags. Pin conflicts block confirmation.

The folder segment is configurable for each role and sits beneath the configured role root. Mutes mark future messages read. Recipient safety and guards retain precedence; invoice copies remain independent before filing. Missing flag capability omits the entire read-marking rule. Production deployment and retroactive movement/read marking remain unavailable.

Mute writes preserve unrelated configuration semantics but serialize the override document canonically. YAML comments and original formatting are not preserved. Removal previews the compiled rules without the unchanged owned override. A changed rule or patch causes rejection so user edits survive. Removing the rule changes future routing only.

## Follow-up

Follow-up starts only when a reply proves that a request was accepted and the request names exactly one list. A changed sender address keeps the follow-up when the list identifier and the receiving address stay the same. Each new message counts by its own arrival date. One that arrives within 14 days of the request is expected, and a later one needs attention. Refreshing old mail does not qualify. Missing acceptance or arrival evidence stays unknown.

A saved filing rule for the list settles late mail in the account that holds the rule, because the user has then decided where that mail goes. New mail that arrives after the rule was saved and is in the inbox needs attention again, and the page offers to check the rule. Once the user removes the rule, the late mail counts again.

A **Keep** ends follow-up for its list and address, and it blocks a new request to that list and address in every account until the user clears it. A **Keep** that an older version saved appears in the history and has no effect.

## Verification entry points

- `cargo test --locked` covers candidate boundaries, provider evidence, URL, DNS and peer refusal, confirmation, migration of saved state, one-click and SMTP outcomes against local TLS servers, blocking across accounts, stopped and interrupted batches, mute proof and later arrivals.
- `./scripts/verify-sieve.sh` compares emitted Sieve with independent check-sieve and Pigeonhole executions. It includes exact, other, substring and case-varied lists; recipient safety; guards; read capability; From fallback; and copy preservation. Fresh-cache cases do not establish persistent provider cache behavior.
- `ui/scripts/verify-workbench.mjs` drives the built interface against the made-up mailbox.

The confirmation checks the whole list before it saves any approval, and it saves all approvals before the first request. Each account keeps its own history. The accounts do not share one atomic transaction. After a crash between two saves, the batch journal still says that nothing started, so the saved approvals become not sent.
