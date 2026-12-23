import { z } from 'zod'
import { accountPost, ApiError, exactConfirmation, followUp, preview, resolutionSchema, subscriptionClaim, subscriptionReason, suggestion, type Resolution } from './api'

const unsubscribeMethod = z.enum(['one_click', 'browser_preparation', 'mail_app_preparation', 'local_mail', 'retirement_preparation', 'mute', 'keep', 'remove_mute'])
const unsubscribeInput = z.object({ as_of: z.number(), selections: z.array(z.object({ subscription: z.string(), method: unsubscribeMethod })), folders: z.object({ personal: z.string(), business: z.string() }) })
const unsubscribeRow = z.object({ id: z.string(), account: z.string(), sender: z.string(), domain: z.string().nullable(), recipient: z.string(), recipient_evidence: z.string(), alias: z.string().nullable(), list_id: z.string().nullable(), list_name: z.string().nullable(), last_arrival: z.number().nullable(), list_evidence: z.string(), class: z.string(), count_12_months: z.number(), read_share: z.number().nullable(), newest_dated_seen_message: z.number().nullable(), unread_volume: z.number(), rank: z.number(), suggestion, flags_known: z.boolean(), authentication: z.string(), original_header_survives: z.boolean(), relay_alias_initially_selected: z.literal(false), methods: z.array(unsubscribeMethod), needs_sender_proof: z.boolean(), role: z.string(), source: z.string(), header_digest: z.string(), source_ids: z.array(z.string()), follow_up: followUp, follow_up_request: z.string().nullable(), follow_up_from: z.number().nullable(), list_key: z.string(), request_blocked_by: z.array(z.string()) })
const unsubscribeEntry = z.object({ id: z.string(), subscription: z.string(), sender_key: z.string(), method: unsubscribeMethod, time: z.number(), status: z.string(), host: z.string().nullable(), payload_digest: z.string(), http_status: z.number().nullable(), success: z.string(), resolved: resolutionSchema.optional(), claim: subscriptionClaim, needs_attention: z.boolean(), earlier: z.boolean(), events: z.array(z.object({ at: z.number(), source: z.enum(['mailroom', 'provider', 'list_operator', 'user']) })), list_key: z.string(), list_name: z.string().nullable(), list: z.object({ recipient: z.string(), list_id: z.string().nullable() }).nullable() })
const subscriptionAccount = z.object({ account: z.string(), report: z.object({ version: z.string(), complete: z.boolean(), revision: z.number(), as_of: z.number(), last_completed_at: z.number().nullable(), census_age_seconds: z.number().nullable(), rows: z.array(unsubscribeRow), warnings: z.array(z.string()) }), history: z.array(unsubscribeEntry), mutes: z.record(z.string(), z.object({ subscription: z.string(), rule: z.object({ id: z.string() }) })) })
const unsubscribePreview = z.object({ account: z.string(), state_revision: z.number(), workspace_revision: z.number().nullable(), semantics: z.string(), receipt: z.string().length(64), confirmation_action: z.string(), local_mail_confirmation: z.string().nullable(), scope: z.string(), proof: preview.nullable(), actions: z.array(z.object({ subscription: z.string(), account: z.string(), sender: z.string(), recipient: z.string(), list_id: z.string().nullable(), source: z.string(), header_digest: z.string(), method: unsubscribeMethod, host: z.string().nullable(), payload_digest: z.string(), role: z.string(), destination: z.string().nullable(), effect: z.string(), copy_card: z.object({ uri: z.string().nullable(), to: z.string().nullable(), from: z.string().nullable(), subject: z.string().nullable(), body: z.string().nullable() }).nullable() })) })
const subscriptionReviewInput = unsubscribeInput.extend({ selections: z.array(z.object({ account: z.string(), subscription: z.string(), method: unsubscribeMethod })) })
// `subscription`, `open`, `changed` and `can_continue` are missing when the account holds no record of the action.
const batchAction = z.object({ entry: z.string(), account: z.string(), state: z.enum(['waiting', 'started', 'done', 'not_sent']), reason: subscriptionReason.optional(), subscription: z.string().optional(), open: z.boolean().default(false), changed: subscriptionReason.nullable().default(null), can_continue: z.boolean().default(false) })
const subscriptionBatch = z.object({ id: z.string(), approved_at: z.number(), approval_ends_at: z.number(), running: z.boolean(), cancelled: z.boolean(), leftovers: z.boolean(), actions: z.array(batchAction) })
const subscriptionReviewView = z.object({ accounts: z.array(subscriptionAccount), recovering_accounts: z.array(z.string()).default([]), synthetic: z.boolean(), review_available: z.boolean(), requests_refused: subscriptionReason.nullable(), batches: z.array(subscriptionBatch), journal_unreadable: z.boolean() })
const subscriptionProgress = z.object({ batch: subscriptionBatch.nullable() })
const subscriptionSetAside = z.object({ account: z.string(), subscription: z.string(), method: unsubscribeMethod, reason: subscriptionReason })
const subscriptionReviewPreview = z.object({ input: subscriptionReviewInput, set_aside: z.array(subscriptionSetAside), confirmation: exactConfirmation, previews: z.array(unsubscribePreview), receipt: z.string().length(64), confirmation_action: z.string(), local_mail_confirmation: z.string().nullable() })
// A fact changed since the review, so nothing ran. `review` holds the rest for a new confirmation.
const subscriptionReviewChange = z.object({ set_aside: z.array(subscriptionSetAside), review: subscriptionReviewPreview.nullable() })

export type UnsubscribeMethod = z.infer<typeof unsubscribeMethod>
export type SubscriptionRow = z.infer<typeof unsubscribeRow>
export type SubscriptionRecord = z.infer<typeof unsubscribeEntry>
export type SubscriptionBatch = z.infer<typeof subscriptionBatch>
export type BatchAction = z.infer<typeof batchAction>
export type SubscriptionReviewInput = z.infer<typeof subscriptionReviewInput>
export type SubscriptionReviewView = z.infer<typeof subscriptionReviewView>
export type SubscriptionReviewPreview = z.infer<typeof subscriptionReviewPreview>
export type SubscriptionSetAside = z.infer<typeof subscriptionSetAside>

/** The actions a refused review names, or none for any other error. */
export function refusedActions(error: unknown): SubscriptionSetAside[] {
  const body = z.object({ set_aside: z.array(subscriptionSetAside) }).safeParse(error instanceof ApiError ? error.body : null)
  return body.success ? body.data.set_aside : []
}

export async function resolveUnsubscribe(account: string, entry: string, outcome: Resolution, as_of: number): Promise<SubscriptionReviewView> { return subscriptionReviewView.parse(await accountPost('subscription-review', { command: { action: 'resolve', account, entry, resolution: outcome, as_of } })) }
/** Ends a saved Keep, so the user can act on the list again. */
export async function clearKeep(account: string, entry: string, as_of: number): Promise<SubscriptionReviewView> { return subscriptionReviewView.parse(await accountPost('subscription-review', { command: { action: 'clear_keep', account, entry, as_of } })) }
/** Records that the user has seen the problem with an action. */
export async function dismissAction(account: string, entry: string, as_of: number): Promise<SubscriptionReviewView> { return subscriptionReviewView.parse(await accountPost('subscription-review', { command: { action: 'dismiss', account, entry, as_of } })) }
export async function openSubscriptionReview(as_of: number): Promise<SubscriptionReviewView> { return subscriptionReviewView.parse(await accountPost('subscription-review', { command: { action: 'open', as_of } })) }
export async function previewSubscriptionReview(input: SubscriptionReviewInput): Promise<SubscriptionReviewPreview> { return subscriptionReviewPreview.parse(await accountPost('subscription-review', { command: { action: 'preview', input } })) }
export async function confirmSubscriptionReview(plan: SubscriptionReviewPreview): Promise<SubscriptionReviewView | z.infer<typeof subscriptionReviewChange>> { return z.union([subscriptionReviewChange, subscriptionReviewView]).parse(await accountPost('subscription-review', { command: { action: 'confirm', input: plan.input, receipt: plan.receipt, confirmation_action: plan.confirmation_action, mail_confirmation_action: plan.local_mail_confirmation } })) }
/** The running batch, or none. */
/** A `passive` read does not count as activity, so the vault can still lock itself. */
export async function readSubscriptionProgress(passive: boolean): Promise<SubscriptionBatch | null> { return subscriptionProgress.parse(await accountPost('subscription-review', { command: { action: 'progress' } }, { passive })).batch }
/** Stops new actions of a running batch. The one in progress finishes. */
export async function cancelBatch(batch: string): Promise<SubscriptionBatch | null> { return subscriptionProgress.parse(await accountPost('subscription-review', { command: { action: 'cancel', batch } })).batch }
/** Continues an interrupted batch while its approval holds. */
export async function resumeBatch(batch: string, as_of: number): Promise<SubscriptionReviewView> { return subscriptionReviewView.parse(await accountPost('subscription-review', { command: { action: 'resume', batch, as_of } })) }
/** Removes what a batch that never started left in the accounts. */
export async function removeLeftovers(batch: string, as_of: number): Promise<SubscriptionReviewView> { return subscriptionReviewView.parse(await accountPost('subscription-review', { command: { action: 'remove_leftovers', batch, as_of } })) }
