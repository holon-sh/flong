import Anthropic from "@anthropic-ai/sdk";
import path from "node:path";
import { connect, writeWorkspace } from "./servers.mts";
import { ARMS, runEpisode } from "./agent.mts";
const client = new Anthropic();
const server = path.resolve("../codemode/src/server-stdio.mts");
for (const arm of ARMS) {
  const s = await connect({ name: "shop", command: "node", args: [server] });
  const ws = `/tmp/claude-0/s/613653166136/scratchpad/ws-${arm}`;
  writeWorkspace(ws, arm, [s]);
  const ep = await runEpisode({ client, model: "claude-haiku-5-5", arm, system: "", prompt: "How many open support tickets belong to customers tagged vip? End with a line ANSWER: <number>.", servers: [s], workspace: ws, maxTurns: 20, effort: "medium" });
  console.log(arm, ep.stop, "turns", ep.turns, "calls", ep.toolCalls, "programs", ep.programs, "reads", ep.reads, "$" + ep.costUsd.toFixed(5), JSON.stringify(ep.finalText.slice(-60)), ep.error ?? "");
  for (const m of ep.messages) if (m.role === "assistant" && Array.isArray(m.content)) for (const b of m.content as any[]) if (b.type === "tool_use") console.log("   ", b.name, JSON.stringify(b.input).slice(0, 160));
  await s.close();
}
