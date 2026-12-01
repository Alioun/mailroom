import { z } from "zod";
import { agentProposal } from "../agent-exchange";
import { apiPost } from "../api";
import type { SummaryBinding } from "../agent-edits-api";

const binding = z.object({
  as_of: z.number(),
  version: z.string(),
  approved: z.array(z.string()),
  receipt: z.string(),
});
const request = z.object({
  id: z.string(),
  summary: binding,
  summary_sha256: z.string(),
  phase: z.enum([
    "prepared",
    "launching",
    "launched",
    "connected",
    "proposal_ready",
    "failed",
  ]),
  thread_id: z.string().nullable(),
  thread_link: z.string().nullable(),
  error: z.string().nullable(),
  proposals: z.array(
    z.object({
      id: z.string(),
      proposal: agentProposal,
      dismissed: z.boolean(),
    }),
  ),
});
const config = z.object({ provider: z.string(), model: z.string() });
const inbox = z.object({ requests: z.array(request), config: config.optional() });
export type AssistantConfig = z.infer<typeof config>;
export type AssistantRequest = z.infer<typeof request>;
export type AssistantInbox = z.infer<typeof inbox>;
type Command =
  | { action: "status" }
  | { action: "config_get" }
  | { action: "config_set"; provider: string; model: string }
  | { action: "prepare"; summary: SummaryBinding; confirmed: true }
  | { action: "launch"; request_id: string; force_new?: boolean }
  | { action: "dismiss"; request_id: string; proposal_id: string };
export async function assistantAction(
  account: string,
  command: Command,
  options: { passive?: boolean } = {},
): Promise<AssistantInbox> {
  return inbox.parse(
    await apiPost(
      "/api/accounts/assistant",
      { account, command },
      "Assistant unavailable",
      options,
    ),
  );
}
export async function getAssistantConfig(account?: string): Promise<AssistantConfig> {
  return z.object({ config }).parse(
    await apiPost(
      "/api/accounts/assistant",
      {
        ...(account ? { account } : {}),
        command: { action: "config_get" },
      },
      "Assistant config unavailable",
    ),
  ).config;
}
export async function saveAssistantConfig(
  account: string | undefined,
  provider: string,
  model: string,
): Promise<AssistantConfig> {
  return z.object({ config }).parse(
    await apiPost(
      "/api/accounts/assistant",
      {
        ...(account ? { account } : {}),
        command: { action: "config_set", provider, model },
      },
      "Invalid assistant config",
    ),
  ).config;
}
