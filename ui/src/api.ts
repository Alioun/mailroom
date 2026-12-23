import { z } from 'zod'
import { landingReport } from './landing'
import { evidenceView } from './acquisition-evidence'
import { proofDiagnostics, proofGate } from './proof-diagnostics'

export const destination = z.discriminatedUnion('kind', [
  z.object({ kind: z.literal('inbox') }),
  z.object({ kind: z.literal('folder'), name: z.string() }),
])
export const documents = z.object({ preset_yaml: z.string(), override_yaml: z.string() })
export const pin = z.object({ account: z.string(), message_id_hash: z.string(), expected: destination })
const deliverySource = z.object({ account: z.string(), provider: z.string(), identity: z.string(), profile: z.string(), epoch: z.string(), authority: z.string() })
export const recipientEvidence = z.union([
  z.enum(['unknown', 'synthetic_delivered_to', 'synthetic_original_to']),
  z.object({ synthetic_envelope: z.object({ source: deliverySource }) }),
])
export const sample = z.object({
  documents,
  context: z.object({ account: z.string(), engine: z.enum(['mailbox_sieve', 'gmail_backlog']), recipient_evidence: recipientEvidence, capabilities: z.array(z.string()) }),
  messages: z.array(z.object({ id: z.string(), headers: z.string(), current_folder: z.string() })),
  as_of: z.number(), pins: z.array(pin), baseline: z.enum(['current', 'previous']), previous: documents.nullable(),
})
const ruleCount = z.object({ id: z.string(), matched: z.number(), candidates: z.number(), monthly: z.record(z.string(), z.number()), zero_match: z.boolean(), fully_shadowed: z.boolean() })
export const preview = z.object({
  source: z.literal('local_census'), semantics: z.string(),
  artifact: z.object({ identity: z.string(), context: sample.shape.context, executable: z.string(), trace: z.array(z.string()), omissions: z.array(z.object({ rule: z.string(), reason: z.string() })), folders: z.array(z.string()), effective: z.array(z.object({ id: z.string(), origin: z.string(), enabled: z.boolean(), accounts: z.array(z.string()) })) }),
  counts: z.object({ messages: z.number(), filed: z.number(), inbox: z.number(), copies: z.number(), copied_messages: z.number(), review: z.number() }),
  decisions: z.array(z.object({ id: z.string(), message_id_hash: z.string().nullable(), subject: z.string(), from: z.string(), destination, matched_rule: z.string().nullable(), review: z.boolean(), mark_read: z.boolean(), delivery_status: z.enum(['known', 'unavailable', 'unsupported', 'ambiguous', 'incompatible']), keyword_additions: z.array(z.string()), observed_flags: z.array(z.string()).nullable(), delivery_tags: z.array(z.object({ rule: z.string(), status: z.enum(['match', 'no_match', 'unknown', 'omitted', 'held_tagged']), reason: z.string() })), copies: z.array(z.object({ rule: z.string(), recipient: z.string() })), current_folders: z.array(z.string()), copy_eligibility: z.array(z.object({ rule: z.string(), status: z.string(), reason: z.string() })) })),
  baseline: sample.shape.baseline, diff: z.array(z.object({ id: z.string(), before: z.array(z.string()), after: z.string() })),
  rules: z.array(ruleCount), generated_rules: z.array(ruleCount),
  months: z.array(z.string()), unmatched_senders: z.record(z.string(), z.number()), pins: z.array(pin.extend({ status: z.enum(['pass', 'fail', 'stale', 'unknown']), actual: z.array(destination) })),
  gate: proofGate, diagnostics: proofDiagnostics, warnings: z.array(z.string()), runtime_cross_check: z.string(),
})
const operation = z.enum(['preview', 'synthetic_census', 'connect', 'census', 'upload_rules', 'activate_rules', 'create_folder', 'move_messages', 'change_flags', 'change_forwarding', 'send_message', 'unsubscribe'])
const availability = z.array(z.object({ operation, effect: z.enum(['synthetic_read', 'account_read', 'account_write']), allowed: z.boolean(), reason: z.string() }))

export const exactConfirmation = z.object({ request_id: z.string().length(64), protocol: z.literal('mailroom-exact-action-v1'), plan_digest: z.string().length(64), display: z.string(), expires_after_seconds: z.number(), synthetic: z.boolean(),
  // Present when macOS asks for the approval in its own dialog.
  summary: z.object({}).optional() })
export const resolutionSchema = z.enum(['sent', 'not_sent'])
export type Resolution = z.infer<typeof resolutionSchema>
/** What a record proves about a subscription action, as the server's rules module derives it. */
export const subscriptionClaim = z.enum([
  'acknowledged', 'accepted_for_processing', 'redirected', 'refused', 'server_error',
  'mail_accepted', 'mail_rejected', 'sign_in_failed', 'simulated', 'not_sent', 'not_started', 'outcome_unknown', 'marked_sent', 'marked_not_sent',
  'link_prepared', 'draft_prepared', 'prepared', 'draft_opened', 'kept', 'keep_cleared', 'rule_saved', 'rule_removed',
])
export type SubscriptionClaim = z.infer<typeof subscriptionClaim>
/** An account by its login, which still names it once it is removed. */
export const accountName = z.object({ account: z.string(), login: z.string() })
/** Why Mailroom set an approved or selected subscription action aside. */
export const subscriptionReason = z.enum([
  'changed', 'unavailable', 'kept', 'earlier_request', 'same_list', 'account_recovering', 'scan_incomplete', 'trial_pending',
  'live_writes_off', 'sign_in_failed', 'server_unreachable', 'sender_unproven', 'cancelled', 'approval_expired', 'not_saved',
])
export type SubscriptionReason = z.infer<typeof subscriptionReason>
/** What the mail since a request means. */
export const followUp = z.enum([
  'no_request', 'kept', 'outcome_unknown', 'acceptance_unproven', 'needs_attention', 'reached_inbox', 'filed', 'expected_arrival', 'unknown_arrival', 'no_new_arrival',
])
export type FollowUp = z.infer<typeof followUp>
const inboxMail = { count: z.number(), dates: z.array(z.string()) }
/** Whether a list is worth suggesting, with the inbox mail that counts and its UTC delivery dates. */
export const suggestion = z.discriminatedUnion('state', [
  z.object({ state: z.literal('suggested'), ...inboxMail }),
  z.object({ state: z.literal('not_suggested'), ...inboxMail }),
  z.object({ state: z.literal('evidence_missing'), reason: z.enum(['scan_incomplete', 'scan_too_old', 'list_unproven', 'delivery_date_unknown', 'read_state_unknown', 'read_elsewhere']), ...inboxMail }),
  z.object({ state: z.literal('left_out'), reason: z.enum(['request', 'rule', 'keep', 'rejection']), ...inboxMail }),
])
export type Suggestion = z.infer<typeof suggestion>

export class ApiError extends Error {
  constructor(
    message: string,
    readonly code?: string,
    readonly status?: number,
    readonly body?: unknown,
  ) {
    super(message)
  }
}
async function responseJson(response: Response, fallbackMessage?: string): Promise<unknown> {
  const value: unknown = await response.json().catch(() => null)
  if (!response.ok) {
    const error = z.object({ error: z.string(), code: z.string().optional() }).safeParse(value)
    throw new ApiError(
      error.success ? error.data.error : (fallbackMessage ?? `HTTP ${response.status}`),
      error.success ? error.data.code : undefined,
      response.status,
      value,
    )
  }
  return value
}
let sessionToken: Promise<string> | undefined
async function localFetch(path: string, options: RequestInit & { passive?: boolean } = {}): Promise<Response> {
  const run = async () => {
    sessionToken ??= fetch('/api/session').then(r => responseJson(r)).then(value => z.object({ token: z.string().length(64) }).parse(value).token).catch(() => {
      sessionToken = undefined
      throw new Error('Local session unavailable. Reload the page.')
    })
    const { passive, ...init } = options
    const headers = new Headers(init.headers)
    headers.set('X-Mailroom-Token', await sessionToken)
    if (passive) headers.set('X-Mailroom-Passive', '1')
    return fetch(path, { ...init, headers })
  }
  const response = await run()
  if (response.status === 403 && !options.signal?.aborted) {
    const body = await response.clone().json().catch(() => null)
    const parsed = z.object({ code: z.string().optional() }).safeParse(body)
    if (parsed.success && parsed.data.code === 'session_token_invalid') {
      sessionToken = undefined
      return run()
    }
  }
  return response
}
async function apiJson(
  path: string,
  options: RequestInit & { passive?: boolean } = {},
  fallbackMessage?: string,
): Promise<unknown> {
  return responseJson(await localFetch(path, options), fallbackMessage)
}
export async function apiPost(
  path: string,
  body: unknown,
  fallbackMessage?: string,
  options?: { passive?: boolean },
): Promise<unknown> {
  return apiJson(
    path,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
      passive: options?.passive,
    },
    fallbackMessage,
  )
}
export async function load() {
  const [a, b] = await Promise.all([localFetch('/api/sample'), localFetch('/api/availability')])
  return { sample: sample.parse(await responseJson(a)), availability: availability.parse(await responseJson(b)) }
}

const censusStatus = z.object({
  source: z.literal('synthetic'), state: z.enum(['idle', 'running', 'cancelled', 'complete', 'failed']),
  completed: z.number(), total: z.number(), error: z.string().nullable(), storage: z.string(), summary: z.string(),
  addresses: z.array(z.object({ address: z.string(), evidence: z.array(z.string()), confirmed: z.boolean() })),
  messages: z.array(z.object({ uid: z.number(), direction: z.enum(['received', 'sent']), subject: z.string(), sender: z.string(), dkim: z.literal('unknown') })),
})

export const account = z.object({ id: z.string(), provider: z.enum(['mailbox_org', 'gmail']), login: z.string(), connection: z.enum(['unverified', 'observed', 'failed']) })
const accountStatus = z.object({
  synthetic: z.boolean(),
  source: z.enum(['native', 'unavailable', 'installed', 'synthetic', 'vault']),
  live_writes: z.boolean().default(false),
  live_writes_expires_in_secs: z.number().nullable().optional().default(null),
  live_writes_timeout_secs: z.number().optional().default(900),
  vault_idle_timeout_secs: z.number().optional().default(1800),
  vault_locks_in_secs: z.number().nullable().optional().default(null),
  vault: z.enum(['absent', 'locked', 'unlocked', 'unavailable']).nullable(),
  vault_problem: z.enum(['unsafe_file', 'damaged', 'unsupported_version']).nullable(),
  interrupted: z.array(z.string()),
  job: z.object({ operation: z.string().optional(), account: account.nullable(), progress: z.object({ state: z.enum(['idle', 'running', 'cancelled', 'complete', 'failed']), saved: z.number(), folders: z.number() }), error: z.string().nullable() }).nullable(),
})
const accountView = z.object({
  landing: landingReport,
  evidence: evidenceView,
  addresses: censusStatus.shape.addresses,
  census: z.object({ account: z.string(), acquisition_state: censusStatus.shape.state, folders: z.record(z.string(), z.object({
    uidvalidity: z.number(), state: censusStatus.shape.state,
    messages: z.record(z.string(), z.object({ uid: z.number(), headers: z.object({ subject: z.string(), direction: z.enum(['received', 'sent']) }) })),
  })) }),
}).superRefine((view, context) => {
  if (view.landing.kind === 'compared' && view.landing.account !== view.census.account) context.addIssue({ code: 'custom', message: 'Placement comparison belongs to another account' })
})
export type Account = z.infer<typeof account>
export type AccountStatus = z.infer<typeof accountStatus>
export type AccountView = z.infer<typeof accountView>
export async function accountPost(action: string, input: unknown, options: { passive?: boolean } = {}): Promise<unknown> {
  return responseJson(await localFetch(`/api/accounts/${action}`, { ...options, method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) }))
}
export async function readAccountStatus(): Promise<AccountStatus> { return accountStatus.parse(await responseJson(await localFetch('/api/accounts/status'))) }
export async function listAccounts(): Promise<Account[]> { return z.array(account).parse(await accountPost('list', {})) }
export async function connectAccount(input: { provider: Account['provider']; login: string; password: string }): Promise<AccountStatus> { return accountStatus.parse(await accountPost('connect', input)) }
export async function reconnectAccount(account: string, password?: string): Promise<AccountStatus> { return accountStatus.parse(await accountPost('reconnect', password === undefined ? { account } : { account, password })) }
export async function finishInterrupted(account: string): Promise<AccountStatus> { return accountStatus.parse(await accountPost('interrupted', { account })) }
/** A refused vault action, named by the server's fixed code. */
export class VaultRefusal extends Error {
  constructor(readonly code: string) { super(code) }
}
async function vaultPost(action: 'create' | 'unlock' | 'lock' | 'change-password', input: unknown): Promise<AccountStatus> {
  const response = await localFetch(`/api/vault/${action}`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(input) })
  const value: unknown = await response.json().catch(() => null)
  if (!response.ok) {
    const refusal = z.object({ code: z.string() }).safeParse(value)
    throw new VaultRefusal(refusal.success ? refusal.data.code : 'unavailable')
  }
  return accountStatus.parse(value)
}
export async function createVault(password: string, confirmation: string): Promise<AccountStatus> { return vaultPost('create', { password, confirmation }) }
export async function unlockVault(password: string): Promise<AccountStatus> { return vaultPost('unlock', { password }) }
export async function lockVault(): Promise<AccountStatus> { return vaultPost('lock', {}) }
export async function changeVaultPassword(current: string, password: string, confirmation: string): Promise<AccountStatus> { return vaultPost('change-password', { current, password, confirmation }) }
export async function setWriteMode(
  live_writes: boolean,
  confirmed = false,
  timeout_secs?: number,
  password?: string,
): Promise<AccountStatus> {
  return accountStatus.parse(
    await accountPost('write-mode', {
      live_writes,
      confirmed,
      ...(timeout_secs === undefined ? {} : { timeout_secs }),
      ...(password === undefined ? {} : { password }),
    }),
  )
}
export async function setSafetySettings(input: { live_writes_timeout_secs?: number; vault_idle_timeout_secs?: number }): Promise<AccountStatus> {
  return accountStatus.parse(await accountPost('safety-settings', input))
}
const pickFileResult = z.object({ supported: z.boolean(), cancelled: z.boolean().optional(), path: z.string().nullable() })
export async function pickTakeoutFile(): Promise<z.infer<typeof pickFileResult>> {
  return pickFileResult.parse(await accountPost('pick-file', { kind: 'takeout_mbox' }))
}
const accountEvents = z.object({ seq: z.number(), status: accountStatus })
export async function pollAccountEvents(since?: number, signal?: AbortSignal): Promise<{ seq: number; status: AccountStatus }> {
  const qs = since === undefined ? '' : `?since=${encodeURIComponent(String(since))}`
  return accountEvents.parse(await responseJson(await localFetch(`/api/accounts/events${qs}`, { signal })))
}
const accountOverviewRow = z.object({
  id: z.string(),
  provider: account.shape.provider,
  login: z.string(),
  connection: z.string(),
  scan_state: censusStatus.shape.state,
  saved_messages: z.number(),
  folders: z.number(),
  recovery_pending: z.boolean(),
  active_undo_windows: z.number(),
  nearest_undo_until: z.number().nullable(),
  uncertain_actions: z.number(),
  sieve_deployed: z.boolean(),
  pending_backlog_runs: z.number(),
})
const recentAction = z.object({
  id: z.string(),
  account: z.string(),
  account_login: z.string(),
  kind: z.enum(['backlog', 'sieve', 'invoice', 'unsubscribe', 'folders', 'safety']),
  status: z.string(),
  summary: z.string(),
  timestamp: z.number().nullable(),
  undo_open: z.boolean(),
  undo_until: z.number().nullable(),
  page: z.enum(['backlog', 'rules', 'invoices', 'subscriptions', 'settings']),
  subscription: z.object({ claim: subscriptionClaim, needs_attention: z.boolean(), late_mail: z.boolean(), sender: z.string(), recipient: z.string().nullable(), accounts: z.array(accountName).optional() }).optional(),
})
const accountsOverview = z.object({
  accounts: z.array(accountOverviewRow),
  /** Counts a request that several accounts share once. */
  uncertain_actions: z.number(),
  recent_actions: z.array(recentAction),
})
export type AccountOverviewRow = z.infer<typeof accountOverviewRow>
export type RecentAction = z.infer<typeof recentAction>
export type AccountsOverview = z.infer<typeof accountsOverview>
export async function readAccountsOverview(): Promise<AccountsOverview> {
  return accountsOverview.parse(await accountPost('overview', {}))
}
const takeoutSummary = z.object({ summary: z.object({ imported: z.number(), skipped: z.number(), folders: z.number(), labels: z.number(), folder: z.string(), truncated: z.boolean().default(false) }) })
export type TakeoutSummary = z.infer<typeof takeoutSummary>['summary']
export async function importTakeout(account: string, path: string): Promise<TakeoutSummary> { return takeoutSummary.parse(await accountPost('takeout', { account, path })).summary }
export async function syntheticAccount(gmail = false): Promise<AccountStatus> { return accountStatus.parse(await accountPost(gmail ? 'synthetic-gmail' : 'synthetic', {})) }
export async function scanAccount(account: string): Promise<AccountStatus> { return accountStatus.parse(await accountPost('scan', { account })) }
export async function cancelAccount(): Promise<AccountStatus> { return accountStatus.parse(await accountPost('cancel', {})) }
export async function openAccount(account: string): Promise<AccountView> { return accountView.parse(await accountPost('open', { account })) }
export async function confirmAccount(account: string, address: string, confirmed: boolean): Promise<AccountView> { return accountView.parse(await accountPost('confirm', { account, address, confirmed })) }

const reportCounts = z.object({
  messages: z.number(), seen: z.number(), flagged: z.number(), answered: z.number(),
  monthly: z.record(z.string(), z.number()), invalid_dates: z.number(), future_dates: z.number(),
  latest_read_message_date: z.number().nullable(), first_date: z.number().nullable(), last_date: z.number().nullable(),
  last_12_months: z.number(), last_13_months: z.number(), read_last_6_months: z.number(),
})
const report = z.object({
  acquisition: evidenceView,
  version: z.string(), analysis_version: z.string(), as_of: z.number(), state: censusStatus.shape.state, complete: z.boolean(),
  folders: z.array(z.object({ folder: z.string(), state: censusStatus.shape.state, inventory: z.number(), saved: z.number() })),
  saved_records: z.number(), canonical_messages: z.number(), received: reportCounts, sent: z.number(),
  own_addresses: censusStatus.shape.addresses, own_domains: z.array(z.string()),
  senders: z.array(z.object({
    sender: z.string().nullable(), domain: z.string().nullable(), class: z.enum(['bulk', 'platform', 'list_with_people', 'person', 'unknown']), wrote_to_sender: z.boolean(), counts: reportCounts,
    raw_from: z.array(z.string()), relay_claims: z.array(z.string()), one_click_pair: z.number(), list_unsubscribe: z.number(), list_id_messages: z.number(), list_ids: z.array(z.string()),
    esp_observations: z.array(z.string()), folders: z.array(z.string()), gmail_labels: z.array(z.string()), recipient_addresses: z.array(z.string()), subject_keywords: z.record(z.string(), z.number()),
  })),
  domains: z.record(z.string(), reportCounts), gmail_arrivals: z.record(z.string(), z.number()), invalid_arrival_dates: z.number(), future_arrival_dates: z.number(),
  clear_candidates: z.array(z.object({ id: z.string(), domain: z.string() })), limitations: z.array(z.enum(['unknown_authentication', 'current_flags_and_dates', 'gmail_topology', 'subject_tokens', 'classification'])),
})
const summaryPreview = z.object({ summary: z.string(), receipt: z.string() })
export type CensusReport = z.infer<typeof report>
export type SummaryPreview = z.infer<typeof summaryPreview>
export async function readReport(account: string, as_of: number): Promise<CensusReport> { return report.parse(await accountPost('report', { account, as_of })) }
export async function reviewSummary(account: string, report: CensusReport, approved: string[]): Promise<SummaryPreview> {
  return summaryPreview.parse(await accountPost('summary/review', { account, as_of: report.as_of, version: report.version, approved }))
}

export type Documents = z.infer<typeof documents>
export type Pin = z.infer<typeof pin>

const workspaceInput = z.object({ documents, pins: z.array(pin), as_of: z.number(), baseline: sample.shape.baseline })
const exportInfo = z.object({ identity: z.string(), semantics: z.string(), proof_semantics: z.string(), exported_at: z.number(), provenance: z.string(), usable: z.boolean() })
export const workspaceView = z.object({ revision: z.number(), workspace: z.object({ revision: z.number(), input: workspaceInput }).nullable(), exports: z.array(exportInfo), engine: sample.shape.context.shape.engine })
export const proofPreview = z.object({ proof: preview, receipt: z.string().length(64), revision: z.number(), workspace_revision: z.number(), as_of: z.number(), download_available: z.boolean(), previous: exportInfo.nullable(), filename: z.literal('rules.sieve') })
export type WorkspaceView = z.infer<typeof workspaceView>
export type ProofPreview = z.infer<typeof proofPreview>
export async function openWorkspace(account: string): Promise<WorkspaceView> { return workspaceView.parse(await accountPost('workspace/open', { account })) }
export async function saveWorkspace(account: string, revision: number, input: z.infer<typeof workspaceInput>): Promise<WorkspaceView> { return workspaceView.parse(await accountPost('workspace/save', { account, revision, input })) }
export async function previewWorkspace(account: string): Promise<ProofPreview> { return proofPreview.parse(await accountPost('proof/preview', { account })) }
export async function downloadSieve(account: string, receipt: string) {
  return z.object({ filename: z.literal('rules.sieve'), sieve: z.string(), identity: z.string(), workspace: workspaceView }).parse(await accountPost('proof/download', { account, receipt, confirmed: true }))
}
