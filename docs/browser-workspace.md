# Browser workspace

The unified interface uses React and Base UI with code-split route chunks, WCAG 2.1 AA light and dark themes (`Auto` / `Light` / `Dark`), and instant push status updates (`/api/accounts/events`). Every workflow shares one selected account and sidebar navigation:

- **Overview** — mailbox summary, scan progress, quick next steps, and (when multiple accounts are connected) a cross-account health strip. Adding an account starts a read-only scan and opens saved findings automatically. Running another scan keeps previous findings visible.
- **Senders** — searchable, filterable, paginated sender inventory with detail dialogs.
- **Recommendations** — T3 assistant exchange with exact masked summary preview, automatic proposal arrival, and local rule review before saving.
- **Rules & deploy** — four sub-tabs: *Local rules & proof* (saved YAML, deterministic proposals, simulation, searchable message decisions, pins, and downloadable `rules.sieve`), *Folders* (IMAP folder provisioning), *Sieve deploy* (mailbox.org ManageSieve discovery, auto-recommended `Block` vs. `Include` placement, preview, deploy, rollback, and removal), and *Placement check* (observed vs. predicted folders). Gmail hides IMAP/Sieve tabs and links directly to Backlog & Forwarding.
- **Backlog** — mailbox.org IMAP `MOVE` and Gmail label backlog sorting with dry-run preview, live stop banner, confirmed resume/undo/close modals, 90-day undo deadlines, and compacted run summaries. Opened from Subscriptions, it cleans up one mailing list at one receiving address.
- **Invoices** — missed-invoice detection, read-only preview & resolution, and confirmed accounting send-on / Mail.app handoff with inline live-writes arming.
- **Subscriptions** — subscription review across accounts, sticky action bar, search/pagination, read-only local prep/mute actions, one-click HTTPS / mailto unsubscribe previews, action history, and a link to clean up each mailing list in the inbox.
- **Addresses & wind-down** — four sub-tabs: *Address ledger* (roles, services, leaks, validation), *Aliases* (known use, forwarding, link to the provider), *Gmail forwarding* (step-by-step setup guide), and *Account wind-down* (comparison-account picker, blockers, readiness bar, and quiet-history report).
- **Activity & undo** — cross-account health cards and a unified persisted audit trail across backlog runs, Sieve deploys, folder provisioning, invoice sends, and subscription actions, with filters for open 90-day undo windows and items needing attention.
- **Settings** — session Safety Mode & auto-disarm / vault idle auto-lock timers, account connection & rotate/forget, what each subscription action needs with its fix, own-address confirmation, local Google Takeout `.mbox` header-only import (with native macOS Finder picker), configurable T3 provider & model presets, local vault lock & master password change, and passphrase-encrypted recovery backup, drag-and-drop bundle upload, & restore.

The legacy `/advanced.html` entry and old Svelte UI have been retired.

## Session safety mode

Every server launch starts in **Read-only** mode (`live_writes: false`). Real provider writes (ManageSieve upload/activate, IMAP folder creation, backlog moves/labels, invoice send-on, and unsubscribe execution) remain blocked until the user explicitly arms **Live writes** in Settings, the top bar, or an in-place modal, and every mutation still requires its own exact preview and confirmation. Live writes auto-disarm after a configurable timer (default 15 minutes, paused while a job is running, shown as a live countdown in the top bar) and immediately disarm on vault lock or server restart. The local vault also auto-locks after 30 minutes of inactivity by default (configurable in Settings).

## T3 assistant exchange

The T3 adapter uses the installed `/opt/homebrew/bin/t3` CLI with the provider and model configured in Settings (defaulting to `codex_home_v2` and `gpt-6.1-sol`, stored in `assistant-settings.json`). It registers an isolated project for each request. The exchange contains only the reviewed summary, packaged instructions, MCP configuration, and returned proposals. It never receives the browser session token, account credentials, raw mail, or private rule documents.

The displayed states distinguish a prepared request, a T3 launch, an actual MCP summary read, and received proposals. Interrupted launches reconcile existing threads before retrying. An uncertain result never starts another thread blindly (and offers an explicit "Start fresh T3 thread" escape hatch). A thread link appears only when the installed CLI returns one.

## Verification

`npm --prefix ui run check` runs TypeScript strict checking (`tsc --noEmit`). `npm --prefix ui run build` produces the code-split React + Base UI production bundle.

`node ui/scripts/verify-workbench.mjs <mailroom-binary> <artifact-directory>` runs 21 end-to-end checks in Chromium against the real server with local-vault and synthetic accounts (covering vault setup/lock/unlock, 0-account Settings/Recovery, dark & light WCAG 2.1 AA contrast, safety timer countdown, recovery bundle upload, Takeout import, Activity & undo, cleanup of one mailing list with Undo, Base UI keyboard navigation, responsive 320/768/1440px EN+DE layouts, and automated DOM accessibility checks across all 10 views). Port 4173 must be free. The test intercepts only the T3 launch action, then uses the real MCP client to submit a proposal. Rust dummy-CLI tests cover launch, retry reconciliation, configurable provider/model, and environment handling.
