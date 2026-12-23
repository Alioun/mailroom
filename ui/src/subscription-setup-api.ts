import { z } from 'zod'
import { accountPost, exactConfirmation } from './api'

const state = z.enum(['ready', 'not_set_up', 'expired', 'unavailable', 'no_vault', 'unknown'])
const need = z.object({ state, checked_at: z.number().nullable(), succeeded_at: z.number().nullable() })
const forwarding = z.object({
  records: z.array(z.object({ forwards_to: z.array(z.string()), noticed_at: z.number(), checked_at: z.number() })).min(1),
  current: z.boolean(),
  changed: z.boolean(),
})
const alias = z.object({
  address: z.string(), relayed: z.boolean(), messages: z.number(),
  senders: z.array(z.object({ sender: z.string(), messages: z.number() })),
  sending: z.object({ state, blocked: z.enum(['no_mail', 'login']).nullable(), waiting_since: z.number().nullable(), proved_at: z.number().nullable(), refused_at: z.number().nullable() }).nullable(),
  forwarding: forwarding.nullable(),
})
const setupView = z.object({
  account: z.string(),
  setup: z.object({ needs: z.object({ mailbox: need, one_click: need, filing: need, alias_provider: need }), aliases: z.array(alias) }),
  test: z.enum(['sent', 'no_reply', 'sender_refused', 'not_sent']).nullable(),
})
const testPreview = z.object({
  alias: z.string(), to: z.string(), subject: z.string(), body: z.string(),
  code: z.string(), at: z.number(), receipt: z.string().length(64), confirmation: exactConfirmation,
})

export type SetupState = z.infer<typeof state>
export type SetupNeed = z.infer<typeof need>
export type SetupAlias = z.infer<typeof alias>
export type SetupForwarding = z.infer<typeof forwarding>
export type SetupView = z.infer<typeof setupView>
export type TestPreview = z.infer<typeof testPreview>
export type SetupCommand =
  | { action: 'open' | 'check_alias_provider' | 'disconnect_alias_provider' }
  | { action: 'connect_alias_provider'; key: string }
  | { action: 'send_test'; alias: string; code: string; at: number; receipt: string }

export async function subscriptionSetup(account: string, command: SetupCommand): Promise<SetupView> { return setupView.parse(await accountPost('subscription-setup', { account, command })) }
export async function previewSendingTest(account: string, alias: string): Promise<TestPreview> { return testPreview.parse(await accountPost('subscription-setup', { account, command: { action: 'preview_test', alias } })) }
