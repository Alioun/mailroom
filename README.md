# mailroom

Mailroom is a local web application at `http://127.0.0.1:4173` for personal mailbox.org and Gmail accounts. It scans message headers into an encrypted census store and compiles Sieve filing rules. It also runs confirmed cleanup tasks for backlogs, subscriptions, invoices, and address tracking.

It targets macOS first. Local-vault mode also runs on Linux, and you can import local Google Takeout `.mbox` files without connecting a mail server. The browser workspace runs in English and German with light and dark WCAG 2.1 AA themes. A bundled CC0 sender catalog in `data/*.csv` version 1.1.0 covers Germany, Austria, Switzerland, and international brands.

Mailroom is a development prototype. Every server launch starts in read-only mode and sets `live_writes` to `false`. Daily use with real accounts requires owner acceptance in the [personal-use readiness guide](docs/personal-readiness.md).

## Quick start

Install Rust with Cargo and Node.js 22.12 or newer with npm before you run Mailroom. On macOS, run `brew install rust node`.

Clone the repository and start the server:

```sh
git clone https://github.com/Alioun/mailroom.git && cd mailroom
./mailroom
```

The `./mailroom` launcher supports these commands:

| Command | Behavior |
| --- | --- |
| `./mailroom` | Builds the project once, starts local-vault mode at `127.0.0.1:4173`, and opens the browser. |
| `./mailroom demo` | Starts a synthetic sandbox with 100 invented messages and no accounts or vault. |
| `./mailroom bg` | Starts the server in the background. Use `status`, `stop`, and `doctor` to manage it. |
| `./mailroom install` | Installs `~/.local/bin/mailroom` and `~/Applications/Mailroom.app` on macOS. The `uninstall` command removes both and keeps your vault and native data. |

You can still call `./scripts/run-local.sh` as an alias for `./mailroom`. Open `http://127.0.0.1:4173`, because the server rejects any other `Host` header.

## Data and authority flow

Mailroom stores message headers in an encrypted census store. It blocks every provider write until you arm live writes with your password and confirm the action.

```mermaid
flowchart LR
	Src["IMAP or Takeout mbox"] -->|"Read-only headers"| DB["Encrypted census store"]
	DB -->|"Local compile and proof"| Rule["YAML rules and Sieve"]
	DB -.->|"Masked summary"| MCP["Optional stdio MCP or T3"]
	MCP -.->|"Schema-checked diff"| Rule
	Rule -->|"Password-armed and confirmed"| Mut["Provider write"]
```

## Capabilities

The browser workspace groups ten views across four workflows:

| Workflow | Views | Behavior |
| --- | --- | --- |
| Inspection | **Overview**, **Senders** | Runs a resumable header-only IMAP census and imports Google Takeout `.mbox` files under `[Mailroom]/Takeout`. Displays monthly volume, cross-account health, and a searchable sender table with sort-stable bulk selection. |
| Rules and deployment | **Recommendations**, **Rules & deploy** | Combines YAML presets and overrides, simulates rules with pins, and exports `rules.sieve`. Provisions IMAP folders, publishes Sieve scripts to mailbox.org in transactions, and compares saved placement against deployed rules. |
| Cleanup and accounting | **Backlog**, **Subscriptions**, **Invoices**, **Activity & undo** | Runs checkpointed backlog moves with stop support and separate confirmed undo. Executes single and multi-account subscription actions, verifies invoice attachments read-only before forwarding originals, and records a cross-account activity log. |
| Addresses and operations | **Addresses & wind-down**, **Settings** | Maintains a private service-address ledger with leak alerts, Gmail forwarding preparation, and account wind-down reports. Configures safety timers, keyboard shortcuts, T3 presets, key rotation, account removal, and encrypted recovery bundles for up to 8 accounts plus the ledger. |

## Agent exchange

AI assistance is optional. Every core workflow runs on your machine without an agent.

- In **Recommendations**, Mailroom builds a reviewed masked summary with approved clear domains and keyed placeholders. The summary contains no message bodies, credentials, or raw addresses. Mailroom writes it to a server-owned exchange and launches T3. Every returned proposal must pass local diff review, rule proof, and your confirmation before it changes an override.
- From the command line, run `mailroom agent init --folder <abs-path>` to create a `0700` exchange directory. Then run `mailroom agent serve --folder <abs-path>` to start the stdio MCP server. The server exposes only `read_reviewed_summary` and `submit_proposal`. It has no access to your accounts, encryption keys, or mail provider. Read the [agent exchange specification](docs/agent-exchange.md) for the full protocol.

## Security model

Mailroom enforces four boundaries during normal operation:

- Live writes stay off at startup because the server sets `live_writes` to `false`. In local-vault mode, you re-enter your master password to arm live writes for the current session. The server disarms live writes after a configurable timeout that defaults to 15 minutes, and it pauses that timer while a job runs. Locking the vault, reaching the 30-minute default idle timeout, or restarting the server disarms live writes.
- Every provider mutation requires an exact preview and a separate confirmation. This gate covers ManageSieve publishing, IMAP folder creation, backlog moves, backlog undo, invoice forwarding, and unsubscribe execution.
- Local-vault mode encrypts account credentials and census keys in `~/.config/mailroom-web/vault.mrv` with Argon2id v0x13 and AES-256-GCM. Native macOS mode stores secrets in the macOS Keychain behind a pinned confirmation helper.
- The HTTP server binds only to `127.0.0.1:4173` and sends no CORS headers. It validates exact `Host`, `Origin`, and same-origin `Sec-Fetch-Site` headers and serves a strict CSP without `unsafe-inline` or `unsafe-eval`. Every `/api/*` route requires a per-launch token and caps JSON bodies at 256 KiB. Browser checks block remote origins. While the vault is unlocked, a local loopback process can fetch the token from `GET /api/session` and call read routes. Arming live writes in local-vault mode still requires the master password.

<details>
<summary>Alternative runtimes and recovery wizard</summary>

Mailroom provides two stricter runtimes and a terminal recovery wizard alongside `./mailroom`:

- The pinned SHA-256 web runtime builds a single commit in a cleared environment and publishes `~/Library/Application Support/Mailroom Web Runtime/start`. Read the [local web setup guide](docs/local-web.md) before you run it:

```sh
COMMIT=$(git rev-parse HEAD)
/usr/bin/env -i HOME="$HOME" PATH=/usr/bin:/bin \
	/usr/bin/git --no-replace-objects -C "$PWD" show "$COMMIT:scripts/local-web.sh" \
	| /usr/bin/env -i HOME="$HOME" PATH=/usr/bin:/bin /bin/bash -s -- approve "$PWD" "$COMMIT"
```

- The native macOS runtime builds a signed binary in `build/local/<commit>` with Keychain storage and a pinned confirmation helper. Preview the steps with `scripts/setup.sh --plan`, then run `scripts/setup.sh run`. Read the [macOS confirmation guide](docs/macos-confirmation.md) for details.
- Preview the terminal recovery wizard with `bash scripts/recovery-wizard.sh --plan`.

</details>

<details>
<summary>Verification commands</summary>

Run these commands from the repository root to verify the Rust core, browser workspace, Sieve output, and shell launchers. Before you run Playwright, free port `4173` and run `npm --prefix ui exec playwright install chromium` once.

```sh
# Rust core
cargo fmt --check
cargo check --locked
cargo test --locked

# UI build and Playwright end-to-end suite
npm --prefix ui run check
npm --prefix ui run build
cargo build --locked --bin mailroom
mkdir -m 0700 -p target/wb-verify && MAILROOM_DISABLE_NATIVE_PICKER=1 \
	node ui/scripts/verify-workbench.mjs "$PWD/target/debug/mailroom" "$PWD/target/wb-verify"

# Sieve container proof and shell launcher checks
./scripts/verify-sieve.sh
./scripts/verify-sieve-file.sh path/to/rules.sieve
scripts/verify-local-web-launcher.sh
bash -n mailroom scripts/run-local.sh scripts/connect-account.sh \
	&& shellcheck mailroom scripts/run-local.sh \
	&& shellcheck -e SC2329 scripts/connect-account.sh
```

`ui/scripts/verify-workbench.mjs` runs 19 headless Chromium checks against local-vault and synthetic sessions without contacting a real mail provider. It checks vault locking, sender bulk selection, light and dark WCAG 2.1 AA contrast, and strict CSP enforcement. It also verifies English and German layout at `320`, `390`, `768`, and `1440` pixels and runs accessibility checks across all 10 views. `./scripts/verify-sieve.sh` runs `check-sieve` and Dovecot Pigeonhole in an isolated `--network none` container.

</details>

## Documentation and layout

Read the specifications in `docs/` for protocol and workflow details:

| Area | Documents |
| --- | --- |
| Readiness and setup | [Personal-use readiness](docs/personal-readiness.md), [Local web setup](docs/local-web.md), [macOS confirmation](docs/macos-confirmation.md), [Browser workspace](docs/browser-workspace.md) |
| Census, rules, and Sieve | [Census](docs/census.md), [Census reports](docs/census-reports.md), [Rules and proof](docs/rules-proof.md), [ManageSieve transactions](docs/managesieve-transactions.md), [Placement comparison](docs/landing-comparison.md), [IMAP folders](docs/imap-folder-provisioning.md) |
| Mail workflows | [Backlog sorting](docs/backlog.md), [Invoices](docs/invoices.md), [Subscriptions](docs/unsubscribe.md), [Address ledger](docs/address-ledger.md), [Gmail forwarding](docs/gmail-forwarding.md), [Wind-down](docs/winddown.md) |
| Lifecycle, recovery, and UI | [Account lifecycle](docs/account-lifecycle.md), [Encrypted recovery](docs/recovery-format.md), [Agent exchange](docs/agent-exchange.md), [Design system](DESIGN.md) |

The repository organizes code and assets into five top-level directories:

- `src/` contains the Rust core and HTTP server.
- `ui/` contains the React and `@base-ui/react` browser workspace.
- `data/` contains the CC0 starter sender catalog.
- `scripts/` contains launchers, macOS setup scripts, and Sieve verifiers.
- `docs/` contains the protocol and architecture specifications.

## License

Application code uses the [MIT License](LICENSE). The starter sender catalog in `data/` uses CC0, as [`data/SOURCES.md`](data/SOURCES.md) documents.
