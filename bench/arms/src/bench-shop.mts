// A benchmark for dry runs (src/session-relay.mts), in no study: two questions with fixed answers about the repo's
// own shop server (bench/codemode), started over stdio with nothing to install. It puts a real MCP server, the
// workspace and each client's generated files under the runner where src/bench-selfcheck.mts has no server at all.

import { fileURLToPath } from "node:url";
import type { Adapter } from "./run.mts";

const SERVER = fileURLToPath(new URL("../../codemode/src/server-stdio.mts", import.meta.url));
const TASKS: Record<string, { prompt: string; answer: RegExp }> = {
  "shop/order-email": { prompt: "What is the email address of the customer who placed order ord_50123?", answer: /ximena\.moreau49@example\.com/ },
  "shop/kettle-stock": { prompt: "How many units of the Pour-Over Kettle are available to sell (on hand minus reserved) across all warehouses combined?", answer: /\b98\b/ },
};

const adapter: Adapter = {
  name: "shop",
  system: "You are a helpful agent that uses tools iteratively to complete the user's task, and when finished, provides the final answer.",
  maxTurns: 30,
  maxTokens: 16000,
  tasks: async (ids) => (ids.length ? ids : Object.keys(TASKS)).map((id) => {
    if (!TASKS[id]) throw new Error(`shop has no task ${id}: ${Object.keys(TASKS).join(", ")}`);
    return { id, prompt: TASKS[id].prompt };
  }),
  prepare: async () => ({ servers: [{ name: "shop", command: process.execPath, args: [SERVER] }], cleanup: async () => {} }),
  grade: async (task, episode) => ({ pass: TASKS[task.id].answer.test(episode.finalText) }),
};
export default adapter;
