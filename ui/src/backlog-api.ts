import { z } from 'zod'
import { account, accountPost, preview, proofPreview } from './api'

const listScope = z.object({ list_id: z.string(), recipient: z.string() })
const listSelected = z.object({ uid: z.number(), state: z.string(), read: z.boolean(), flagged: z.boolean() })
const listPlacement = z.discriminatedUnion('kind', [z.object({ kind: z.literal('archive') }), z.object({ kind: z.literal('file'), folder: z.string() }), z.object({ kind: z.literal('trash') }), z.object({ kind: z.literal('keep') })])
const listCleanup = z.object({ scope: listScope, placement: listPlacement, mark_read: z.boolean().default(false), uidvalidity: z.number(), messages: z.array(listSelected).default([]) })
const listReason = z.enum(['ambiguous_list', 'ambiguous_address', 'no_list_id', 'receipt', 'system_mail', 'deleted', 'missing_identity', 'left_inbox', 'star_changed', 'read_state_changed', 'changed', 'already_filed', 'unfinished_cleanup', 'moved_since_scan', 'already_read'])
const listUnavailable = z.enum(['no_archive', 'no_folder', 'no_trash', 'no_move']).nullable()
const listMessage = listSelected.extend({ sender: z.string(), subject: z.string(), delivered: z.number().nullable(), read_known: z.boolean(), bulk: z.boolean() })
const listMatches = z.object({ scope: listScope, uidvalidity: z.number(), scanned_at: z.number().nullable(), limit: z.number(), messages: z.array(listMessage), left_out: z.array(listMessage.extend({ reason: listReason })), actions: z.object({ archive: listUnavailable, file: listUnavailable, mark_read: listUnavailable, trash: listUnavailable, folders: z.array(z.string()) }) })
export type ListScope = z.infer<typeof listScope>
export type ListPlacement = z.infer<typeof listPlacement>
export type ListCleanup = z.infer<typeof listCleanup>
export type ListReason = z.infer<typeof listReason>
export type ListUnavailable = NonNullable<z.infer<typeof listUnavailable>>
export type ListMessage = z.infer<typeof listMessage>
export type ListMatches = z.infer<typeof listMatches>
const backlogOptions = z.object({ scope: z.enum(['inbox_unfiled', 'inbox', 'every_folder']), protect_flagged: z.boolean(), selected: z.array(z.string()).nullable(), intent: z.union([z.enum(['sort', 'archive_unmatched']), z.object({ clean_up_list: listCleanup })]).optional() })
export function cleanupOf(options: BacklogOptions): ListCleanup | null { return typeof options.intent === 'object' ? options.intent.clean_up_list : null }
const backlogIdentity = z.object({ folder: z.string(), uidvalidity: z.number(), uid: z.number(), message_id_hash: z.string(), gmail_id: z.string().nullable() })
const backlogOperation = z.discriminatedUnion('kind', [z.object({ kind: z.literal('imap'), method: z.enum(['uid_move', 'copy_uid_expunge']) }), z.object({ kind: z.literal('gmail'), add: z.array(z.string()), remove: z.array(z.string()) }), z.object({ kind: z.literal('keep') })])
const backlogPlan = z.object({
  account: z.string(), provider: account.shape.provider, source: z.string(), state_revision: z.number(), mailbox_revision: z.number().nullable(), semantics: z.string(),
  artifact: preview.shape.artifact, proof_gate: z.string(), options: backlogOptions,
  changes: z.array(z.object({ source: backlogIdentity, flags: z.array(z.string()), original_labels: z.array(z.string()), destination: z.string(), sender: z.string(), operation: backlogOperation })),
  excluded: z.record(z.string(), z.number()), set_aside: z.array(z.object({ uid: z.number(), sender: z.string(), reason: listReason })).default([]), unmatched: z.number(), review: z.number(), groups: z.record(z.string(), z.object({ count: z.number(), selected: z.boolean(), top_senders: z.array(z.tuple([z.string(), z.number()])) })), stopped_folders: z.array(z.string()), diagnostics: z.array(z.string()),
})
const backlogObservation = z.object({ destination: backlogIdentity, commands: z.array(z.string()) })
const backlogOutcome = z.discriminatedUnion('state', [z.object({ state: z.literal('pending') }), z.object({ state: z.literal('intent') }), z.object({ state: z.literal('applied'), observation: backlogObservation }), z.object({ state: z.literal('conflict'), reason: z.string() })])
const backlogUndo = z.discriminatedUnion('state', [z.object({ state: z.literal('not_requested') }), z.object({ state: z.literal('intent') }), z.object({ state: z.literal('restored'), observation: backlogObservation }), z.object({ state: z.literal('conflict'), reason: z.string() })])
const backlogRun = z.object({ id: z.string(), plan: backlogPlan, status: z.enum(['prepared', 'running', 'stopped', 'completed', 'failed', 'uncertain']), outcomes: z.array(backlogOutcome), undo: z.array(backlogUndo), undo_requested: z.boolean(), batches: z.number(), error: z.string().nullable() })
const undoDeadline = z.object({ run: z.string(), completed_at: z.number().nullable(), undo_until: z.number().nullable(), undo_open: z.boolean() })
const readSkip = z.enum(['changed_later', 'moved', 'unproven', 'undo_unproven', 'unapplied', 'unfinished'])
export type ReadSkip = z.infer<typeof readSkip>
const readSkipped = z.partialRecord(readSkip, z.number())
/** What became of the read state, by run. */
const readStates = z.record(z.string(), z.object({ undo_possible: z.boolean(), marked: z.number(), already_read: z.number(), unproven: z.number(), unapplied: z.number(), changed: z.number(), pending: z.number(), uncertain: z.number(), undoable: z.number(), undo: z.object({ restored: z.number(), skipped: readSkipped, pending: z.number(), uncertain: z.number() }).nullable() })).default({})
export type ReadStates = z.infer<typeof readStates>
export type ReadSummary = ReadStates[string]
const backlogView = z.object({ protocol_installed: z.boolean().default(false), protocol_history: z.boolean().default(false), gmail_installed: z.boolean().default(false), gmail_history: z.boolean().default(false), runs: z.array(backlogRun), undo_deadlines: z.array(undoDeadline).default([]), read_state: readStates, synthetic: z.boolean() })
const backlogPreview = z.object({ plan: backlogPlan, receipt: z.string(), execution_available: z.boolean(), read_undo: z.boolean().nullable().default(null) })
const backlogUndoPreview = z.object({ receipt: z.string(), eligible: z.array(z.number()), conflicts: z.record(z.string(), z.string()), warning: z.string() })

export type BacklogOptions = z.infer<typeof backlogOptions>
export type BacklogView = z.infer<typeof backlogView>
export type BacklogPreview = z.infer<typeof backlogPreview>

/** Filing and read state are undone separately. */
export type UndoPart = 'filing' | 'read_state'
type UndoAction = { action: 'undo_preview' | 'resume_undo'; run: string; part?: UndoPart } | { action: 'undo'; run: string; receipt: string; confirmed: boolean; part?: UndoPart }
type BacklogAction = { action: 'open' } | { action: 'list'; scope: ListScope; folder?: string } | { action: 'preview'; options: BacklogOptions } | { action: 'start'; options: BacklogOptions; receipt: string; confirmed: boolean; without_undo: boolean } | { action: 'advance' | 'resume' | 'stop'; run: string } | UndoAction
async function backlogPost(account: string, command: BacklogAction): Promise<unknown> { return accountPost('backlog', { account, command }) }
export async function openBacklog(account: string): Promise<BacklogView> { return backlogView.parse(await backlogPost(account, { action: 'open' })) }
/** The messages of a list in the inbox, or in `folder` when it is given. */
export async function listMessages(account: string, scope: ListScope, folder?: string): Promise<ListMatches> { return listMatches.parse(await backlogPost(account, { action: 'list', scope, folder })) }
export async function previewBacklog(account: string, options: BacklogOptions): Promise<BacklogPreview> { return backlogPreview.parse(await backlogPost(account, { action: 'preview', options })) }
export async function startBacklog(account: string, options: BacklogOptions, receipt: string, withoutUndo: boolean): Promise<BacklogView> { return backlogView.parse(await backlogPost(account, { action: 'start', options, receipt, confirmed: true, without_undo: withoutUndo })) }
export async function advanceBacklog(account: string, run: string): Promise<BacklogView> { return backlogView.parse(await backlogPost(account, { action: 'advance', run })) }
export async function previewBacklogUndo(account: string, run: string): Promise<z.infer<typeof backlogUndoPreview>> { return backlogUndoPreview.parse(await backlogPost(account, { action: 'undo_preview', run })) }
export async function undoBacklog(account: string, run: string, receipt: string, part: UndoPart = 'filing'): Promise<BacklogView> { return backlogView.parse(await backlogPost(account, { action: 'undo', run, receipt, confirmed: true, part })) }
export async function resumeBacklogUndo(account: string, run: string, part: UndoPart = 'filing'): Promise<BacklogView> { return backlogView.parse(await backlogPost(account, { action: 'resume_undo', run, part })) }
export async function stopBacklog(account: string, run: string): Promise<BacklogView> { return backlogView.parse(await backlogPost(account, { action: 'stop', run })) }
export async function resumeBacklog(account: string, run: string): Promise<BacklogView> { return backlogView.parse(await backlogPost(account, { action: 'resume', run })) }

const moveMailbox = z.object({ name: z.object({ decoded: z.string(), wire: z.string() }), uidvalidity: z.number().int().positive() })
const moveMetadata = z.object({ message_id_hash: z.string(), size: z.number(), internal_date: z.string(), flags: z.array(z.string()) })
const moveIntent = z.object({ purpose: z.union([z.literal('conditional_undo'), z.object({ filing: z.object({ protect_flagged: z.boolean() }) })]), source: moveMailbox, destination: moveMailbox, messages: z.record(z.string(), moveMetadata) })
const copyUid = z.object({ uidvalidity: z.number().int().positive(), pairs: z.record(z.string(), z.number().int().positive()) })
const moveReadback = z.object({ identity: moveMailbox, messages: z.record(z.string(), moveMetadata) })
const moveEvidence = z.object({ intent: moveIntent, attempted: z.boolean(), mapping: z.discriminatedUnion('kind', [z.object({ kind: z.literal('missing') }), z.object({ kind: z.literal('validated'), mapping: copyUid }), z.object({ kind: z.literal('rejected'), prior: copyUid.nullable() })]), completion: z.discriminatedUnion('kind', [z.object({ kind: z.literal('lost') }), z.object({ kind: z.literal('tagged'), status: z.enum(['ok', 'no', 'bad']), code: z.string().nullable() })]).nullable(), readback: z.tuple([moveReadback, moveReadback]).nullable() })
const modSeq = z.string().regex(/^[1-9][0-9]{0,19}$/).refine(value => value.length < 20 || value <= '18446744073709551615').brand<'ModSeq'>()
const versionedMetadata = z.object({ metadata: moveMetadata, modseq: modSeq }).strict()
const copyReadback = z.object({ identity: moveMailbox, highest_modseq: modSeq, messages: z.record(z.string(), versionedMetadata) }).strict()
const flagIntent = z.object({ before: copyReadback, change: z.enum(['add_deleted', 'remove_owned_deleted']) }).strict()
const storeResult = z.discriminatedUnion('kind', [
  z.object({ kind: z.literal('lost') }).strict(),
  z.object({ kind: z.literal('rejected') }).strict(),
  z.object({ kind: z.literal('tagged'), status: z.enum(['ok', 'no', 'bad']), modified: z.array(z.number().int().positive()).nullable(), updated: z.record(z.string(), modSeq) }).strict(),
])
const flagEvidence = z.object({ intent: flagIntent, result: storeResult.nullable(), readback: copyReadback.nullable() }).strict()
const copyJournal = z.object({
  before: copyReadback, copy: moveEvidence,
  readback: z.object({ source: copyReadback, destination: copyReadback }).strict().nullable(),
  deletions: z.array(z.object({
    evidence: z.object({ flag: flagEvidence, expunge: z.object({ before: copyReadback, completion: moveEvidence.shape.completion, readback: copyReadback.nullable() }).strict().nullable() }).strict(),
    destination: copyReadback, final_destination: copyReadback.nullable(),
  }).strict()),
}).strict()
const protocolEvidence = z.union([
  z.object({ kind: z.literal('copy_uid_expunge'), evidence: copyJournal }).strict().transform(batch => ({ ...batch.evidence.copy, copy_journal: batch.evidence })),
  moveEvidence.strict().transform(batch => ({ ...batch, copy_journal: null })),
])
const reverseMove = z.object({ forward: z.number().int().nonnegative(), evidence: protocolEvidence })
const runSummary = z.object({ id: z.string(), receipt: z.string(), status: z.enum(['complete', 'undone']), completed_at: z.number(), compacted_at: z.number(), messages: z.number(), batches: z.number(), applied: z.number(), restored: z.number(), copies_removed: z.number().int().nonnegative().default(0), folders: z.record(z.string(), z.record(z.string(), z.number())) })
export type UndoDeadline = z.infer<typeof undoDeadline>
export type RunSummary = z.infer<typeof runSummary>
const retained = { undo_deadlines: z.array(undoDeadline).default([]), undo_window_days: z.number().default(90), closable: z.array(z.string()).default([]), read_state: readStates }
const closure = z.object({ at: z.number(), receipt: z.string().length(64) })
const compensationCounts = z.object({ restored: z.number().int().nonnegative(), copies_removed: z.number().int().nonnegative(), deleted_cleared: z.number().int().nonnegative(), pending: z.number().int().nonnegative(), uncertain: z.number().int().nonnegative(), conflicts: z.number().int().nonnegative() }).strict()
const copyReceipt = z.string().regex(/^[a-f0-9]{64}$/)
const copyUndoTarget = z.discriminatedUnion('kind', [
  z.object({ kind: z.literal('initial'), run: copyReceipt }).strict(),
  z.object({ kind: z.literal('after_clear'), run: copyReceipt, forward: z.number().int().nonnegative(), clear: z.number().int().nonnegative() }).strict(),
])
const copyWorkflow = z.object({ installed: z.literal(false), revision: z.number().int().nonnegative(), targets: z.array(copyUndoTarget) }).strict()
const protocolRun = z.object({ id: z.string(), receipt: z.string(), plan: z.object({ filing: backlogPlan, binding: z.object({ account: z.string(), source: z.string(), authority: z.string(), workspace: z.string(), material: z.string() }), saved_proof: z.string(), execution_proof: z.string() }), status: z.enum(['prepared', 'running', 'stopped', 'complete', 'uncertain', 'conflict', 'undo_running', 'undone']), stop_requested: z.boolean(), batches: z.array(protocolEvidence), reverse: z.array(reverseMove), compensation: compensationCounts.optional(), undo_receipt: z.string().nullable(), undo_conflicts: z.number().int().nonnegative().default(0), read: z.object({ conditional: z.boolean() }).optional(), completed_at: z.number().optional(), closed: closure.optional() })
const protocolView = z.object({ installed: z.boolean(), recovery_hold: z.boolean(), copy_workflow: copyWorkflow.default({ installed: false, revision: 0, targets: [] }), journal: z.object({ runs: z.array(protocolRun), summaries: z.array(runSummary).default([]) }), ...retained, limitations: z.string() })
const protocolPreview = z.object({ operation: protocolRun, receipt: z.string(), saved: proofPreview, execution: preview, limitations: z.string() })
const affectedMessage = z.object({ sender: z.string(), subject: z.string().nullable(), delivered: z.number().nullable() })
const readUndo = z.object({ run: z.string(), messages: z.array(affectedMessage), skipped: readSkipped, receipt: z.string() })
export type ReadUndo = z.infer<typeof readUndo>
const protocolUndo = z.object({ run: z.string(), messages: z.array(affectedMessage), reverse: z.array(reverseMove), conflicts: z.number(), receipt: z.string(), limitations: z.string() })
export type ProtocolView = z.infer<typeof protocolView>
export type ProtocolPreview = z.infer<typeof protocolPreview>
export type ProtocolUndo = z.infer<typeof protocolUndo>
type ProtocolRun = ProtocolView['journal']['runs'][number]
function isCopyProtocolRun(run: ProtocolRun): boolean { return run.batches.some(batch => batch.copy_journal !== null) }

type ProtocolAction = { action: 'status' | 'cancel' } | { action: 'preview' | 'label_preview'; options: BacklogOptions } | { action: 'confirm'; options: BacklogOptions; receipt: string; confirmed: boolean; without_undo: boolean } | { action: 'label_confirm'; options: BacklogOptions; receipt: string; confirmed: boolean } | { action: 'reconcile' | 'resume' | 'close_preview'; run: string } | { action: 'close'; run: string; receipt: string; confirmed: boolean } | UndoAction | { action: 'label_reconcile'; operation: string }
const closePreview = z.object({ run: z.string(), reason: z.enum(['nothing_to_undo', 'undo_ended', 'undo_unavailable']), receipt: z.string().length(64) })
export type ClosePreview = z.infer<typeof closePreview>
export type BacklogKind = 'protocol' | 'gmail'
export async function sortingPost(kind: BacklogKind, account: string, command: ProtocolAction): Promise<unknown> { return accountPost(`backlog/${kind}`, { account, command }) }
export async function previewClose(kind: BacklogKind, account: string, run: string): Promise<ClosePreview> { return closePreview.parse(await sortingPost(kind, account, { action: 'close_preview', run })) }
export async function protocolAction(account: string, command: ProtocolAction): Promise<void> { await accountPost('backlog/protocol', { account, command }) }
export async function openProtocolBacklog(account: string): Promise<ProtocolView> { return protocolView.parse(await accountPost('backlog/protocol', { account, command: { action: 'status' } })) }
function checkedProtocolPreview(account: string, result: ProtocolPreview): ProtocolPreview {
  if (result.operation.plan.binding.account !== account || result.operation.plan.filing.account !== account || result.receipt !== result.operation.receipt || result.operation.plan.saved_proof !== result.saved.receipt) throw new Error('Filing preview does not match its account or receipts')
  copyReceipt.parse(result.receipt)
  return result
}
export async function previewProtocolBacklog(account: string, options: BacklogOptions): Promise<ProtocolPreview> { return checkedProtocolPreview(account, protocolPreview.parse(await accountPost('backlog/protocol', { account, command: { action: 'preview', options } }))) }
export async function confirmProtocolBacklog(account: string, options: BacklogOptions, preview: ProtocolPreview, withoutUndo: boolean): Promise<void> {
  const review = checkedProtocolPreview(account, preview)
  if (review.operation.status !== 'prepared' || review.operation.stop_requested || review.operation.closed || review.operation.undo_receipt || (review.operation.batches.length === 0 && cleanupOf(options)?.placement.kind !== 'keep') || review.operation.plan.filing.changes.length === 0) throw new Error('Filing preview is not ready for confirmation')
  await accountPost('backlog/protocol', { account, command: { action: isCopyProtocolRun(review.operation) ? 'copy_confirm' : 'confirm', options, receipt: review.receipt, confirmed: true, ...(withoutUndo && { without_undo: true }) } })
}
export async function previewProtocolUndo(account: string, run: string): Promise<ProtocolUndo> { return protocolUndo.parse(await accountPost('backlog/protocol', { account, command: { action: 'undo_preview', run } })) }
/** What an Undo of the read state would do, in a demo or a real run. */
export async function previewReadUndo(kind: BacklogKind | 'synthetic', account: string, run: string): Promise<ReadUndo> {
  const command = { action: 'undo_preview', run, part: 'read_state' } as const
  return readUndo.parse(await (kind === 'synthetic' ? backlogPost(account, command) : sortingPost(kind, account, command)))
}

const gmailLabel = z.object({ decoded: z.string(), wire: z.string() })
const gmailSnapshot = z.object({ gmail_id: z.string(), message_id_hash: z.string(), size: z.number(), internal_date: z.string(), flags: z.array(z.string()), labels: z.array(z.string()) })
const gmailIntent = z.object({ archive_only: z.boolean().optional(), purpose: moveIntent.shape.purpose, context: moveMailbox, destination: gmailLabel, messages: z.record(z.string(), gmailSnapshot) })
const gmailStep = z.object({ kind: z.enum(['add_label', 'remove_inbox', 'restore_inbox', 'remove_label', 'move_to_trash', 'restore_from_trash']), uids: z.array(z.number().int().positive()), attempted: z.boolean(), completion: moveEvidence.shape.completion, readback: z.object({ identity: moveMailbox, messages: z.record(z.string(), gmailSnapshot) }).nullable() })
const gmailBatch = z.object({ intent: gmailIntent, steps: z.array(gmailStep) })
const gmailReverse = z.object({ forward: z.number().int().nonnegative(), batch: gmailBatch })
const gmailRun = protocolRun.extend({ batches: z.array(gmailBatch), reverse: z.array(gmailReverse) })
const gmailOutcome = z.enum(['pending', 'verified', 'changed', 'unapplied', 'uncertain', 'unproven', 'conflict'])
const gmailOutcomes = z.record(z.string(), z.object({ forward: z.array(z.array(z.record(z.string(), gmailOutcome))), reverse: z.array(z.array(z.record(z.string(), gmailOutcome))) }))
const gmailView = z.object({ installed: z.boolean(), recovery_hold: z.boolean(), journal: z.object({ runs: z.array(gmailRun), summaries: z.array(runSummary).default([]) }), outcomes: gmailOutcomes, ...retained, labels: z.object({ history: z.array(z.any()) }).default({ history: [] }), label_limitations: z.string().default(''), limitations: z.string() })
export const missingLabel = z.object({ name: z.string(), messages: z.number().int().positive(), blocked: z.string().nullable() })
const gmailPreview = z.object({ operation: gmailRun, receipt: z.string(), saved: proofPreview, execution: preview, missing_labels: z.array(missingLabel).default([]), limitations: z.string() })
const undoSkip = z.enum(['unresolved', 'label_removed', 'back_in_inbox', 'left_trash', 'unfinished', 'changed_again', 'unrecognized', 'unproven'])
export type UndoSkip = z.infer<typeof undoSkip>
const gmailUndo = z.object({ run: z.string(), messages: z.array(affectedMessage), reverse: z.array(gmailReverse), conflicts: z.number(), skipped: z.partialRecord(undoSkip, z.number()), receipt: z.string(), limitations: z.string() })
export type GmailView = z.infer<typeof gmailView>
export type GmailPreview = z.infer<typeof gmailPreview>
export type GmailUndo = z.infer<typeof gmailUndo>
export async function gmailAction(account: string, command: ProtocolAction): Promise<void> { await accountPost('backlog/gmail', { account, command }) }
export async function openGmailBacklog(account: string): Promise<GmailView> { return gmailView.parse(await accountPost('backlog/gmail', { account, command: { action: 'status' } })) }
export async function previewGmailBacklog(account: string, options: BacklogOptions): Promise<GmailPreview> { return gmailPreview.parse(await accountPost('backlog/gmail', { account, command: { action: 'preview', options } })) }
export async function previewGmailUndo(account: string, run: string): Promise<GmailUndo> { return gmailUndo.parse(await accountPost('backlog/gmail', { account, command: { action: 'undo_preview', run } })) }
