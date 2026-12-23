import { load, openWorkspace, saveWorkspace } from "../api";
import type { WorkspaceView } from "../api";

/** Reads the revision first, because other pages save account state too. */
export async function createLocalRules(
  account: string,
): Promise<WorkspaceView> {
  const [sample, current] = await Promise.all([load(), openWorkspace(account)]);
  if (current.workspace) return current;
  return saveWorkspace(account, current.revision, {
    documents: sample.sample.documents,
    pins: [],
    as_of: Math.floor(Date.now() / 1000),
    baseline: "current",
  });
}
