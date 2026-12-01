import { z } from 'zod'
import { accountPost, exactConfirmation, resolutionSchema, type Resolution } from './api'
import { invoiceDiagnostic, invoiceHandoff, invoiceRole } from './invoice-diagnostics'

const invoiceAttachment = z.object({ name: z.string(), media_type: z.string(), bytes: z.array(z.number()) })
const invoiceEvidence = z.discriminatedUnion('kind', [
  z.object({ kind: z.literal('unknown') }),
  z.object({ kind: z.literal('filename_hint'), names: z.array(z.string()) }),
  z.object({ kind: z.literal('known'), body: z.enum(['receipt', 'link_only', 'other']), attachments: z.array(invoiceAttachment) }),
])
const invoiceSource = z.object({ id: z.string(), folder: z.string(), uidvalidity: z.number(), uid: z.number(), message_id_hash: z.string().nullable(), original: z.string(), evidence: invoiceEvidence })
const invoicePlan = z.object({ account: z.string(), state_revision: z.number(), report_version: z.string(), selection: z.string(), source: invoiceSource, content_digest: z.string(), target_name: z.string(), target: z.string(), sending_address: z.string(), semantics: z.string(), confirmation_action: z.string(), mode: z.string() })
const invoiceRow = z.object({ id: z.string(), subject: z.string(), sender: z.string(), role: invoiceRole, reasons: z.array(invoiceDiagnostic), evidence: invoiceEvidence, predicted_targets: z.array(z.string()), matching_rules: z.array(z.string()), copy_eligibility: z.array(z.object({ rule: z.string(), status: z.string(), reason: z.string() })), handoff: invoiceHandoff, accounting_acceptance: z.literal('unknown'), sender_proposal: z.string().nullable(), send_available: z.boolean() })
const invoiceReport = z.object({ version: z.string(), semantics: z.string(), revision: z.number(), artifact: z.string().nullable(), complete: z.boolean(), count: z.number(), eligible_business: z.number(), unresolved: z.number(), rows: z.array(invoiceRow), warnings: z.array(invoiceDiagnostic) })
const invoiceSend = z.object({ id: z.string(), plan: invoicePlan, status: z.enum(['intent', 'uncertain', 'completed', 'not_sent', 'handed_off']), resolved: resolutionSchema.optional() })
const invoiceView = z.object({ report: invoiceReport, sends: z.array(invoiceSend), synthetic: z.boolean(), targets: z.array(z.string()).default([]), sent_evidence: z.record(z.string(), z.array(z.string())).default({}) })
const invoicePreview = z.object({ plan: invoicePlan, receipt: z.string().length(64), native_available: z.literal(false), confirmation: exactConfirmation.nullable() })

export type InvoiceView = z.infer<typeof invoiceView>
export type InvoicePreview = z.infer<typeof invoicePreview>
export type InvoiceRoute = 'smtp'
const route = (mode: string): InvoiceRoute | undefined => mode === 'smtp' ? 'smtp' : undefined

export async function openInvoices(account: string): Promise<InvoiceView> { return invoiceView.parse(await accountPost('invoices', { account, command: { action: 'open' } })) }
export async function acquireInvoice(account: string, selection: string): Promise<InvoiceView> { return invoiceView.parse(await accountPost('invoices', { account, command: { action: 'acquire', selection } })) }
export async function previewInvoice(account: string, selection: string, target: string, mode?: InvoiceRoute): Promise<InvoicePreview> { return invoicePreview.parse(await accountPost('invoices', { account, command: { action: 'preview', selection, target, ...(mode ? { mode } : {}) } })) }
export async function sendInvoice(account: string, preview: InvoicePreview): Promise<InvoiceView> { const mode = route(preview.plan.mode); return invoiceView.parse(await accountPost('invoices', { account, command: { action: 'send', selection: preview.plan.selection, target: preview.plan.target_name, receipt: preview.receipt, confirmation_action: preview.plan.confirmation_action, ...(mode ? { mode } : {}) } })) }
export async function recoverInvoice(account: string, send: string): Promise<InvoiceView> { return invoiceView.parse(await accountPost('invoices', { account, command: { action: 'recover', send } })) }
export async function resolveInvoice(account: string, send: string, outcome: Resolution): Promise<InvoiceView> { return invoiceView.parse(await accountPost('invoices', { account, command: { action: 'resolve', send, resolution: outcome } })) }
