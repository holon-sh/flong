// A benchmark with no servers and no grader of its own, for src/offline-check.mts to drive the runner end to end
// against a stand-in model: six tasks that pass when the answer says "done".

import type { Adapter } from "./run.mts";

const adapter: Adapter = {
  name: "selfcheck",
  system: "You are a careful agent.",
  maxTurns: 10,
  maxTokens: 4096,
  tasks: async (ids) => (ids.length ? ids : ["check/one", "check/two", "check/three", "check/four", "check/five", "check/six"]).map((id) => ({ id, prompt: `List the workspace, then say done. (${id})` })),
  prepare: async () => ({ servers: [], cleanup: async () => {} }),
  grade: async (_task, episode) => ({ pass: /done/.test(episode.finalText) }),
};
export default adapter;
