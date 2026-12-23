# Subscription actions

Mailroom reviews mailing lists as separate subscriptions. A subscription is one account, one receiving address and one List-Id. For mail that SimpleLogin relayed, it is the alias and the sender's original List-Id. One confirmation covers exactly the selected actions. When one alias forwards the same list to several accounts, they share one request, as [Shared requests](#shared-requests) describes.

## The screen

`ui/src/workbench/subscriptions/` holds the page. It shows one entry per list and receiving address, whatever sender names and accounts the mail came through. The server names the list of each row and each history entry with `list_key`, and the browser joins entries by that key alone. A saved action whose list is not proven stays an entry of its own. An entry shows the name that the message with the latest `last_arrival` gives the list in its `List-Id` header. The server leaves out a name with control or text direction characters, and the entry then shows the sender. Once that mail is gone, it shows the saved name in lowercase. The name is only for reading and never matches anything.

While a scan runs, the server refuses `open` with the code `job_running`. The page then says that Mailroom is still scanning and asks again until the lists arrive.

The page sorts the entries into **Needs attention**, **Your choices**, **Worth reviewing**, **In progress or done** and **Everything else**, by unread volume within each group. Nothing is chosen in advance. An opened entry asks whether to stop the list or to decide for each account, and a table shows where the next message goes now and after the approval. A choice that touches an account the page hides goes on hold until the user brings it back. The bar at the bottom names held choices and the ones that a search or the senders chosen under Senders hide. A bulk edit changes only the ticked lists on screen.

A shared request is one choice, one action in the review, one line in a batch and one entry in the history. The page names the alias, the accounts it covers and the other mailboxes behind the alias. While `withheld` or `request_withheld` holds a request back, the opened entry says why and what the user can do, and links to the SimpleLogin setting when that helps. It names a **Keep** that the request lifts, and the review does so again before the approval. A mail that only carries SimpleLogin's own link gets a sentence of its own.

The review page says in one sentence per list what changes in which account. The table and each action with its sender, recipient, link or message open on demand. Emails open at once, because sent mail cannot be undone. A batch with open requests stays at the top of the page until the user continues it, checks it again or leaves the rest.

A choice keeps the account, the row and the method it was made with. If a later scan no longer offers that, the entry asks the user to choose again. "Continue" covers the open requests that have not changed since the approval, and changed ones need a new review. After **No, mark not sent**, the entry and the next review warn that the sender may already have the request. Filing rules and older mutes come from the account, so the user can still change or remove one after the list's mail is gone.

An older problem with a list stops asking once the user took the next step for that list. **Dismiss** settles both. An unknown outcome keeps asking until the user says whether the request arrived.

An entry with a filing rule shows what the rule does as of the last check, one next step and further options. `FilingRuleStatus.tsx` draws it, and `ui/src/workbench/filing-wording.ts` holds the sentence for each status, each step and each reason why a list cannot be filed. The card suggests a folder or Gmail label, offers the ones the account has and takes the name of a new one. An edited rule shows the lines that differ. **Mail since the rule started** shows how many messages are in the destination, how many of them are unread and how many are in the inbox. **Show mail in** the destination lists those messages there, found by account, list and address as the last scan saw them. **Make an exception** appears only next to the reason `rule_elsewhere`, and it opens a new review of the current choices that names the exception.

## One route

`POST /api/accounts/subscription-review` in `src/server/accounts/subscription_review.rs` serves the whole screen. It takes thirteen commands:

- `open` returns the report, the history and the saved mutes of every account, plus the accounts that still need recovery. It also returns every batch, the shared requests as `shared`, who gets the mail of each list as `reaches`, `journal_unreadable` when the batch journal is damaged or missing, and `requests_refused` with the reason when the server sends no request at all. `review_available` says whether the session can save choices.
- `preview` shows exactly what the selected actions would do and offers a receipt to confirm. `set_aside` names each action that cannot run, with its reason, and `input` holds the rest. A selection with `"shared": true` asks for the shared request of that list. It refuses only when nothing is left.
- `confirm` recomputes the preview, asks for the confirmation, saves every approval and then runs the batch. If a fact changed since the preview, it saves and sends nothing. It then answers with what it set aside and a fresh preview of the rest. The same happens when a batch would act outside this Mac and live writes were switched since the preview. `ActionPlan::runs` decides that for this check and for the macOS dialog.
- `progress` returns the running batch.
- `cancel` stops new actions of the running batch. The action in progress finishes.
- `resume` continues an interrupted batch under its original approval. It sends only the actions that `open` marks with `can_continue`. Those still wait, nothing about them changed, and no later batch or **Keep** decided about their list. A shared request continues only while each of its accounts holds a copy that never started.
- `remove_leftovers` removes a saved **Keep**, mute or filing choice that a failed rollback left behind. A mute that the batch had removed stays removed. A filing choice goes back to the one before it, unless the user has made a later one.
- `resolve` records what the user found out about a request with an unknown outcome. It never sends the request again. For a shared request, `resolve` and `dismiss` write to the copy in every account.
- `clear_keep` ends a saved **Keep**, together with every other **Keep** for the same list and address in that account.
- `dismiss` records that the user has seen the problem with an action. The action keeps its sentence and no longer needs attention. An action that still waits is cancelled first. A request with an unknown outcome is settled with `resolve` instead.
- `check_filing` reads the rules at the mail provider of one account and compares them with the saved filing rules.
- `record_filing` records that the user carried out the guided steps for a filing rule in the provider's settings.
- `forget_filing` removes a filing rule from Mailroom's records. It works for a rule that the user set up by hand, and for one that the last check found edited or missing. The provider's rules stay as they are.

`clear_keep`, `dismiss`, `record_filing` and `forget_filing` change only what Mailroom has saved. They need no native confirmation and work with live writes off. `check_filing` changes nothing at the provider and works with live writes off too.

In local web mode the page can approve a batch of local choices by itself. When any action of a batch sends a request, changes a rule at the provider or creates a folder, or when the user tests sending from an alias, the server asks through a macOS dialog that names every action. [The confirmation page](macos-confirmation.md#the-dialog-in-local-web-mode) describes it. A cancelled dialog answers with the code `approval_cancelled` and saves nothing.

A confirmed request goes through a `Delivery` from `src/unsubscribe/delivery.rs`. `Live` reaches the sender's server, the user's mail provider and Apple Mail. `Synthetic` serves the made-up mailbox, and contacts and opens nothing. Both share the same preview, confirmation, saving and history. A live request needs a `policy::WritePermit`. A server that never sends live requests answers 403 before it reads an account or its credentials. With an unlocked vault and live writes off, the user can still save local choices such as **Keep**. Requests are then set aside as `live_writes_off`, and `resume` answers 403.

Mailroom sends no real request and changes no real rule yet. The constant `TRIAL_PENDING` in `subscription_review.rs` refuses both with the reason `trial_pending` until the user has tried the screens with made-up mail. That includes creating a folder. Setting the constant to `false` lifts the refusal. Choices that contact nobody still work, and so does saving where a list should go.

The made-up mailbox holds five lists for that trial, defined in `src/acquisition/synthetic/trial.rs`:

- "Garden news" uses two sender names and accepts a request.
- "Book corner" refuses it.
- "Travel deals" never answers, so the outcome is unknown.
- "Music weekly" interrupts its batch once after each start of the server, before its request goes out.
- "Kitchen club" can only be asked by email.

"Garden news", "Travel deals" and "Music weekly" reach both made-up accounts through `alias@home.example.test`. Once SimpleLogin is connected, each of them gets one shared request.

The same lists try out filing rules:

- "Garden news" and "Music weekly" get a plain rule in mailbox.org, and Gmail shows the steps.
- "Book corner" already goes to the folder "Books" through a made-up rule named "Reading", so it needs an exception.
- "Travel deals" loses the answer to its first rule change, and the next check settles it.
- Somebody changes the rule of "Kitchen club" at the provider, and the next check finds that.

Once a rule runs, the next scan finds one new unread message of the list in the destination.

## Batches

`src/server/accounts/subscription_run.rs` runs a confirmed batch. It saves the approvals of every account first. If one account cannot be saved, it restores the others and sends nothing. The local choices take effect with that save. Requests follow, across all accounts, in the order that `subscription_rules::turn` defines. Filing rules can be undone, so they run before the requests.

A failed action never stops an unrelated one. When the mail server cannot be reached or refuses the sign-in, only the remaining mail of that account is set aside. Right before each request, Mailroom checks that:

- the user has not stopped the batch
- live writes are still on
- the exact link or message still matches the approval
- a sending test still proves the sender of a message, unless it is the account's own login
- in a continued batch, the approval still holds
- the check that proves where an alias forwards is still less than 24 hours old, when the request relies on it

Saving, name lookup and TLS setup can each take a while. So Mailroom checks live writes once more as the last step before it writes a one-click request or the content of an email. Folder creation and rule uploads already have an open connection, and Mailroom checks again directly before the command. An action that stops there is recorded as not sent, because no request left the Mac. After the first byte of a request or message, an action without an answer has an unknown outcome. `allowed` in `subscription_run.rs` is the one check that all these calls pass. The request that Mailroom sends is the one it compared with the approval, and it does not build it again.

A running batch holds the operation lock, so no other command can change a list to **Keep** or add a request while it runs. `confirm` and `resume` check for those at their start. A **Keep** always sets the request aside. An added request counts when the user did not know of it. `confirm` compares with what the preview knew. `resume` compares with what the user knew when they approved the batch, by record ID, because two batches can overlap in time. `progress` and `cancel` take no lock that a batch holds.

`subscription-batches.json` records how far each action got. The file is not encrypted, so it holds only IDs, times, states and reason codes. Each action has an ID of its own in every batch, so a second attempt never shares a record with a failed first one. An action is `waiting`, `started`, `done` or `not_sent`. Mailroom saves `started` before it contacts anyone, and `done` after the account holds the result. A set-aside action also gets a `not_sent` event in the encrypted account. The event comes from the user when they stopped the batch, and from Mailroom otherwise.

The journal and the accounts together decide what an interrupted batch may still do:

- A `waiting` action can continue for five minutes after its approval. The account must hold that approval with nothing after it. The action shows as not started, and becomes not sent when the time is over.
- A `started` action without a result has an unknown outcome. Mailroom never sends it again.
- After a cancel, nothing continues. If the journal cannot save the cancel, the batch still stops, and the answer says that the user could still continue the rest if Mailroom closes before the batch ends.
- Without a readable journal, every request without a result has an unknown outcome and nothing continues. The next batch moves a damaged file to `subscription-batches.damaged-<batch id>.json` and starts a new one.
- If Mailroom closed while it saved the approvals, the batch never started, and its requests become not sent. `remove_leftovers` removes a mute only while it is still the latest one for its subscription.

Mailroom never continues a batch on its own. Batches from versions that kept one status per account still load, but nobody can continue them.

## Shared requests

An alias can forward one list to several of the user's accounts. The sender knows only the alias, so one request ends the list in all of them. `src/unsubscribe/shared.rs` offers that request once, names every account it affects, and says why when Mailroom withholds it. Each account still files, mutes or keeps its own copy.

Mailroom offers the request only when all of these hold:

- A connected alias provider confirmed within the past 24 hours where the alias forwards, and the last checks of all accounts agree. When two accounts hold different records, one of them is out of date and nothing shows which one, so Mailroom withholds the request.
- The alias forwards to at least two connected accounts. Mailroom compares the full addresses and ignores only upper and lower case.
- Each of these accounts has a complete scan and mail that proves both the alias and the list. After a forwarding change, that mail must have arrived after Mailroom noticed the change.
- None of these accounts keeps the list, and no earlier request with an unknown outcome could have reached it.
- The mail allows a request for the alias. SimpleLogin adds the one-click header by itself. For mail that it relayed, Mailroom therefore offers only one-click, and only when the link and the offer match the sender's original headers and the provider confirmed the signature that covers them.

`withheld` names the first condition that fails:

| Code | Meaning |
| --- | --- |
| `not_connected` | No account has a connected alias provider. |
| `check_failed`, `check_too_old` | The last check failed, or it is more than 24 hours old. |
| `not_listed` | The connected provider does not list the alias. |
| `records_disagree` | The accounts hold different forwarding for the alias. |
| `one_account` | The alias no longer forwards to more than one account. |
| `forwarding_changed` | The forwarding changed, and an account has no later mail through the alias. |
| `delivery_unproven` | An account has no mail that proves the list came through the alias. |
| `account_recovering`, `scan_incomplete` | An account waits for its recovery or a full scan. |
| `kept` | An account keeps the list. |
| `earlier_request` | A request with an unknown outcome may have reached the list. |
| `no_method` | The mail names no request that Mailroom can verify for the alias. |

While Mailroom offers the shared request, no account can send its own to the same list and alias. That also holds while only `kept` or `earlier_request` withholds it. It holds with every other code too, as long as a check from the past 24 hours proves that the alias forwards to more than one of the user's accounts, because that request would stop the list in an account that the user never approved it for. The row then carries the code in `request_withheld`, which is `delivery_unproven` when the mail names no list. When no current check proves such a forwarding, each account's own methods follow their usual rules. Mailroom checks this again right before a review runs or continues, and a set-aside request names the code in `withheld`.

A **Keep** stops blocking once a current check proves that the alias no longer forwards to its account. It stays saved, and it blocks again when the forwarding returns. That holds without a shared request too. The review names it in `lifted_keeps`.

A manual unsubscribe link, or a request from one account, ends the list for everyone who gets the mail of the alias. `shared::proven` answers who that is: the connected accounts, the other mailboxes, and when the proof ends. The proof ends 24 hours after the check. `open` sends the answer in `reaches`, under the `list_key` of each list, and every action that stops a list carries it too. The Subscriptions page, the review, the exact confirmation and the macOS dialog all read this answer.

- Without `reaches`, no current check proves where the alias forwards.
- An empty `reaches` means that the alias forwards to nobody, for example because it is switched off. The page and both confirmations say so.
- A `reaches` with only the account of the action is saved as well, and the confirmations leave it out.

The approval covers only the people it named, so a forwarding change after it sets the action aside as `changed`. When the proof ends before a request goes out, the batch runner doesn't send it.

The account with the newest mail of the list sends the request. The batch runner saves the approval in every account under one action ID, contacts the list once, and writes the same result to each copy. Each copy saves the whole approval: the alias, the list, the accounts, the account that sends, everyone it reaches, and the lifted **Keep** choices. The native confirmation names those people and choices. Right before the request, every copy must still hold its approval with nothing after it, and the approval must still match the current facts. If anything differs, the request is set aside as `changed`. A cancelled or set-aside request becomes not sent in every account. An interrupted one continues only while every account still holds its approval and the request never started. Each copy keeps the accounts it named, also after the forwarding changes or one of the accounts is removed.

A crash between two saves can leave copies that differ. Mailroom compares them before each command and contacts nobody for it. When it observed one result itself, it adds that event with its source and time to the copies that lack it. When it observed different results, or when only the user's marks differ, the outcome is unknown and `versions` shows what each copy says. **Mark sent** or **Mark not sent** then settles every copy.

The workspace overview counts a shared request that needs attention once in `uncertain_actions`. Each account's own `uncertain_actions` still counts its copy.

## Relayed mail

SimpleLogin delivers mail to the account's login. It moves the sender's `List-Id` to `X-SimpleLogin-Original-List-ID`, and it can replace the link in `List-Unsubscribe` with its own. That link can switch the alias off instead of leaving the list.

A row of relayed mail therefore carries `relayed`, with the alias and the sender's original List-Id. Mailroom uses both to tell lists apart, to look for earlier requests and to match a **Keep**. A request made before the delivery changed blocks the list after it, in either direction. Records from before this change still count for their list.

The browser method opens only the sender's original link. When the mail names only the relay's link, the row has `relay_link_only` and offers no link. The user can still keep the list. Mailroom writes no filing rule for relayed mail yet and names the reason `relayed`. It prepares no message for relayed mail, because the sender knows only the alias.

Account-state version 39 adds the shared approvals, everyone a request reaches, the origin of relayed mail and the rule conditions for it. Earlier versions refuse a state that holds one.

## Candidate facts

The report reuses census classification and the pinned PSL. It keeps distinct receiving addresses and List-Ids separate, ranks by unread 12-month volume, and uses a stable subscription identifier to break ties. A Seen message's Date is a message date, not an observed read time.

Account-state version 36 adds the events for a cleared **Keep** and a dismissed action. Version 34 keeps what happened to each action as ordered events with a time and a source: Mailroom, the user's provider, the list operator or the user. `unsubscribe::events` derives the current status from them and never changes a saved event. Entries from earlier versions stay as they were saved, and later events are kept beside them. While a message still proves which list such an entry belongs to, Mailroom saves the list and the receiving address, so deleting the mail later keeps the match.

`unsubscribe::subscription_rules` reduces each record to one claim, which says what its evidence proves. The history and Recent actions carry the claim and whether it needs attention. `ui/src/workbench/subscription-wording.ts` holds the English and German sentence for each claim, each follow-up result, each reason for setting an action aside, each reason for a suggestion and each `withheld` code. A type check and a Rust test fail when a sentence is missing.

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

An accepted or unknown request, a saved filing rule, a **Keep** and a rejected request leave the list out. A dismissal ends that for a rejected request. A list also stays out while a stop is pending or unknown, because the rule may still run. Once a filing rule is removed, or the user records its removal in the provider's settings, only later deliveries count. Once the user clears **Keep**, the list can be chosen by hand at once. Mailroom suggests it again after a delivery that is later than the clearing and that it had not seen by then.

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

**Alias provider.** The user can connect SimpleLogin to one account with an API key. The key could also change and delete aliases. `src/unsubscribe/setup/simplelogin.rs` can only ask for the alias list, with a GET request. The key lives beside the account password in the credential store. The account state only names which of two places holds it. A new key goes into the free place, and Mailroom deletes the old one once the state is saved. The next request deletes any key that the state does not name. Mailroom reads the list when the user connects or checks it, and records only aliases that received mail in this account. A change starts a new dated record and keeps the old one. The forwarding counts as `changed` until mail arrives through the alias after Mailroom noticed the change. Disconnecting saves the change first, then deletes the key. It keeps the records. Forgetting the account deletes both.

Subscriptions links each list to its alias under **Addresses & wind-down**, which shows the senders that use it, its forwarding and a link to its provider. Mailroom never changes an alias.

Account-state version 37 adds these records. The made-up mailbox contacts nothing: it delivers the test message at its next scan, and `shop@alias.example.test` moves to another mailbox at the first check after connecting. `alias@home.example.test` forwards to every made-up account and to `family@example.test`, which Mailroom does not know. To try a shared request, add both made-up accounts, scan them and connect SimpleLogin in one of them.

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

A mute creates an owned `user.mute.*` override. It matches the full List-Id header with Sieve `header :is` and ASCII casemap semantics, or exact From with a List-Id-absent guard when List-Id is absent. For relayed mail it also matches the alias in `X-SimpleLogin-Envelope-To` through the rule condition `relayed_to_address`, because every alias delivers to the same login. It then matches the full `X-SimpleLogin-Original-List-ID` header through `original_list_id_exact`, or requires that header to be absent through `original_list_id_absent`. Rules saved without these conditions keep working. When that header is missing while other mail from the same sender through the alias names its list, Mailroom offers no mute. A mute also restricts the receiving address and account. It never substitutes a domain match. Duplicate List-Id evidence remains a distinct ambiguous subscription and prevents mute availability. Gmail observations combine Seen flags. Pin conflicts block confirmation.

The folder segment is configurable for each role and sits beneath the configured role root. Mutes mark future messages read. Recipient safety and guards retain precedence; invoice copies remain independent before filing. Missing flag capability omits the entire read-marking rule. Production deployment and retroactive movement/read marking remain unavailable.

Mute writes preserve unrelated configuration semantics but serialize the override document canonically. YAML comments and original formatting are not preserved. Removal previews the compiled rules without the unchanged owned override. A changed rule or patch causes rejection so user edits survive. Removing the rule changes future routing only.

## Filing rules

A filing rule puts the future mail of one list at one receiving address into a folder or Gmail label and leaves it unread. It moves no mail that has already arrived. `src/unsubscribe/filing.rs` plans and records the change, `src/server/accounts/subscription_filing.rs` carries it out, and `subscription_rules::filing_status` derives the status. The methods are `file`, which also changes the destination, and `stop_filing`.

Mailroom offers filing when the mail names exactly one list and carries one `Delivered-To` header with one address. All mail of the list from the last 90 days that may have reached this address has to fit that. The rule itself files only such messages. Forwarded mail can carry the record of an earlier address too, and it stays where it was. The account's `filing.access` says who writes the rule:

| Mode | Meaning |
| --- | --- |
| `mailroom` | Mailroom writes the rule into the active Sieve script of a mailbox.org account, as [ManageSieve transactions](managesieve-transactions.md) describes. |
| `made_up` | The made-up mailbox has one other rule, named "Reading". The change takes effect at once and contacts nothing. |
| `user` | Gmail, or a mailbox.org account that Mailroom cannot write rules for. The preview shows the match, the destination and the steps for the provider's settings. |

**What the preview checks.** In `mailroom` mode Mailroom compares the choice with the provider's rules from the last rule check, so it needs a current one. An action is set aside with an `obstacle` in these cases:

- An alias service such as SimpleLogin relayed the mail. The code is `relayed`.
- A saved message of the list looks like a receipt.
- An existing rule already files the list in the chosen folder. Mailroom adds no duplicate.
- An existing rule sends the list elsewhere. The user can approve an exception, which matches only this list at this address and runs before that rule. All other mail lands where it did before.
- Mailroom cannot tell what an existing rule does with the list, or the rule does more than file. A rule that sets a flag and lets the message go on counts as well, because the filed message could then arrive as read. A `fileinto` or `keep` with `:flags` counts for the same reason.
- The provider's Sieve server does not announce `relational` and `comparator-i;ascii-numeric`, which the rule needs to count `List-Id` and `Delivered-To` headers. The code is `rules_unsupported`. Mailroom never writes a weaker rule instead.
- The destination does not exist and the user has not approved creating it.
- The rule at the provider differs from the one Mailroom wrote, or an earlier change has an unknown outcome.
- An approved exception has to run before the user's own rules, but one of them stands before Mailroom's. The code is `exception_blocked`. This applies when an exception is added or changed, and stopping one is always possible.
- A new rule would run before rules of the user that can act on the same mail, because they stand behind Mailroom's. The code is `rule_behind`. `rules` names all of them, so the user can move them before Mailroom's in one step.
- The list, the address or the folder contains `${`. With the Sieve extensions `variables` and `encoded-character`, a server could read that as something else. Mailroom refuses new mutes with such a value too, also when only the folder contains it.

The preview judges a rule at the place where the upload will put it. Mailroom never moves the user's own rules. It judges the rules in front by the headers of the saved mail, so if the list changes its sender later, the user's own rule acts as the user wrote it. A rule behind the new one could lose mail without notice, so Mailroom judges it only by what the new rule tests: the identifier at the end of `List-Id`, the one receiving address, and that each of the two headers appears once. Every other header counts as unknown, and a rule that could then act is in the way. A later rule for another list is harmless when it compares the whole identifier or its end. With `:contains` it is in the way, because the display name before the identifier can hold the same text.

**Running the change.** Mailroom creates a missing folder only when the preview showed that, checks that it exists, and then activates the rule. If the user cancels the batch before the upload starts, a new folder stays and the rule is not activated. The action therefore records the folder separately as `folder`, with the outcome `created`, `not_created` or `no_answer`. The next rule check reads the folder list and settles `no_answer`. A stop runs only while the user's own rules are the ones in the preview, because they decide where the next message goes. When Mailroom has no current rule check, it saves the stop as pending, and the user approves the removal after the next check. An interrupted batch continues with a filing action only while the saved choice still comes from that action. A later change to the same rule decides instead. A batch belongs to the live-write session it was approved in. When live writes go off, or off and on again, the remaining requests and rule changes are set aside as `live_writes_off`. `resume` takes the session in which the user continues. With live writes off, the preview offers to save the choice only. Mailroom never activates a saved choice later by itself. A provider that refuses one change does not hold up the account's other rules. A connection or sign-in problem does.

**Status.** A saved rule, an active rule and a message in the folder are three separate facts:

| Status | Meaning |
| --- | --- |
| `saved` | Only Mailroom holds the choice. |
| `active` | The last check found Mailroom's rule, unchanged, in the active script. |
| `change_pending`, `stop_pending` | The earlier rule still runs, because the change or the removal did not go through. |
| `outcome_unknown` | The provider did not answer a change. Only the next rule check settles it. |
| `edited`, `missing` | The rule at the provider was changed or is gone. Mailroom leaves an edited rule alone and shows both versions. A stop without an answer counts as done only when the check no longer finds the rule, also without Mailroom's markers around it. A rule of the user for the same list that was there before does not count as such a leftover. |
| `destination_missing` | The rule runs, but a newer complete scan no longer finds its folder. The user can choose the same destination again and approve creating it. |
| `needs_setup`, `needs_removal` | The guided steps are still open. |
| `set_up_unverified`, `removed_unverified` | The user recorded the steps. Nothing proves the state at the provider. |

`installed.checked_at` is the time of the last successful check. When a later check fails, `installed.check_failed_at` holds its time and the rule needs attention. The status stays what the last successful check found, and the current state at the provider is unknown. The page then says what that check saw, and it does the same when Mailroom has lost its access.

**Where the next message goes.** `outlook` in `ui/src/workbench/subscriptions/model.ts` gives one answer for each list and account. The status of the rule, the sentences in the review and both columns of the table only word this answer, so none of them promises more than the others. For `now`, the first state that applies counts:

1. `reaches` proves that the address no longer forwards to the account. The page says that the mail no longer arrives there, and no text promises a folder.
2. The filing rule decides: its folder is gone, someone edited it, nobody knows what it does now, it runs, it is gone, or the user recorded a filter or its removal.
3. An older mute decides.
4. The mail arrives as before.

Three more facts limit what a text may say:

- `arrives` is `unproven` when the alias has no current check. Every promise then says "if it still arrives here".
- `first` names the user's own rules that can act before Mailroom's. It comes from `installed.may_act_first`, and from the plan in a review. The card itself cannot name them for a list that has no rule yet, so the review does.
- `change` is `nothing` while Mailroom has no access, has not read the current rules, or live writes are off. The table then says that the approval changes nothing there.

A rule is Mailroom's own only when Mailroom activated it or tried to. A rule at the provider that merely equals the saved choice is not.

**Guided changes.** The history shows a removal that the user recorded as `recorded`, because no check proved it. When the user has recorded a filter and then picks another destination, the steps change that filter. `guide.previous_destination` names the folder or label it uses now. The steps to find a filter name its list, its address and its folder. `guide.query` holds Gmail's search text. It is `null` when the list or the address contains a character that Gmail's search could read as an operator, and the steps then name both values.

`arrivals` counts the list's mail since the rule started, in the destination and in the inbox. It never changes the status.

**Older mutes.** A mute keeps marking mail as read until the user files the same list. Mailroom removes the mute once the new rule is active or the user has recorded setting it up.

Account-state version 40 adds the filing rules. Older versions of Mailroom refuse a state that contains them.

## Follow-up

Follow-up starts only when a reply proves that a request was accepted and the request names exactly one list. A changed sender address keeps the follow-up when the list identifier and the receiving address stay the same. Each new message counts by its own arrival date. One that arrives within 14 days of the request is expected, and a later one needs attention. Refreshing old mail does not qualify. Missing acceptance or arrival evidence stays unknown.

A saved filing rule for the list settles late mail in the account that holds the rule, because the user has then decided where that mail goes. New mail that arrives after the rule was saved and is in the inbox needs attention again, and the page offers to check the rule. Once the user removes the rule, the late mail counts again.

A **Keep** ends follow-up for its list and address, and it blocks a new request to that list and address in every account until the user clears it. A **Keep** that an older version saved appears in the history and has no effect.

## Verification entry points

- `cargo test --locked` covers candidate boundaries, provider evidence, URL, DNS and peer refusal, confirmation, migration of saved state, one-click and SMTP outcomes against local TLS servers, blocking across accounts, stopped and interrupted batches, shared requests and copies that disagree, mute proof, later arrivals, and filing rules against the fake ManageSieve and folder servers.
- `./scripts/verify-sieve.sh` compares emitted Sieve with independent check-sieve and Pigeonhole executions. It includes exact, other, substring and case-varied lists; recipient safety; guards; read capability; From fallback; and copy preservation. Fresh-cache cases do not establish persistent provider cache behavior.
- `ui/scripts/verify-workbench.mjs` drives the built interface against the made-up mailbox. `verify-subscriptions.mjs` and `verify-filing-rules.mjs` beside it hold the checks of the Subscriptions page.

The confirmation checks the whole list before it saves any approval, and it saves all approvals before the first request. Each account keeps its own history. The accounts do not share one atomic transaction. After a crash while Mailroom saves the approvals, the batch journal still says that nothing started, so the saved approvals become not sent.
