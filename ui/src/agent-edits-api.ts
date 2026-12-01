import { z } from 'zod'
import { accountPost, documents, proofPreview, workspaceView } from './api'

const agentEditReview = z.object({
  semantics: z.literal('mailroom-agent-rule-edits-v1'), account: z.string(), revision: z.number(), workspace_revision: z.number(), summary_sha256: z.string(),
  edits: z.array(z.object({ kind: z.enum(['patch', 'addition']), requested: z.string(), target: z.string(), digest: z.string().length(64) })).min(1).max(20),
  changes: z.record(z.string(), z.json()), original_documents: documents, resulting_documents: documents, document_diff: z.string(),
  current: proofPreview, resulting: proofPreview, accept_receipt: z.string().length(64).nullable(), reject_receipt: z.string().length(64).nullable(),
  rejection_history: z.object({ recorded: z.number().int().nonnegative(), limit: z.number().int().positive() }),
  effects: z.object({ accept: z.string(), reject: z.string() }),
})
const agentEditSaved = z.object({ status: z.enum(['local_rules_saved', 'edits_rejected']), workspace: workspaceView })

export type AgentEditReview = z.infer<typeof agentEditReview>
export type SummaryBinding = { as_of: number; version: string; approved: string[]; receipt: string }

export async function previewAgentEdits(account: string, summary: SummaryBinding, proposal: unknown): Promise<AgentEditReview> {
  return agentEditReview.parse(await accountPost('agent-edits', { account, summary, proposal, command: { action: 'preview' } }))
}
export async function confirmAgentEdits(account: string, summary: SummaryBinding, proposal: unknown, disposition: 'accept' | 'reject', receipt: string) {
  return agentEditSaved.parse(await accountPost('agent-edits', { account, summary, proposal, command: { action: 'confirm', disposition, receipt, confirmed: true } }))
}
