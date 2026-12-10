// One short episode per model against the real API, before a model joins a run: does it call tools through this
// harness, does its prompt cache hit, and does the usage it reports price to what its vendor bills? It costs a cent
// or two per model. Compare the cost printed here with the vendor's billing page for the same minutes: that is the
// only check of the usage mapping (src/openai-agent.mts) and of models.json that needs the vendor.
//
//   node src/provider-check.mts --models gpt-6.2-sol,glm-5.4,deepseek-v4.1-flash [--effort low,high]
//
// Each model runs the episode once at each --effort level (low and high by default, the two every model takes), so
// the levels a study uses are known to be accepted, and what each does to the output tokens is seen, before it starts.
//
// The episode is five tool calls in a row with a system prompt of about 3,000 tokens, so the prompt is long enough
// for every vendor to cache. A model passes when it made the calls it was asked for, its arguments were readable,
// every turn has usage, and from turn 3 on at least half of each prompt was read from the cache.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";
import Anthropic from "@anthropic-ai/sdk";
import { runEpisode } from "./agent.mts";
import { geminiClient } from "./gemini-agent.mts";
import { openaiClient } from "./openai-agent.mts";
import { modelOf, reasoning, turnCost } from "./models.mts";

const { values: opt } = parseArgs({ options: { models: { type: "string" }, effort: { type: "string", default: "low,high" } } });
if (!opt.models) throw new Error("--models <name,name,...> (names from models.json)");
const efforts = opt.effort!.split(",");
for (const name of opt.models.split(",")) for (const e of efforts) reasoning(modelOf(name), e);  // before any request

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), "provider-check-"));
fs.mkdirSync(path.join(workspace, "servers", "notes"), { recursive: true });
const words = ["amber", "birch", "cedar", "delta", "ember"];
for (const [i, w] of words.entries()) fs.writeFileSync(path.join(workspace, "servers", "notes", `note${i + 1}.txt`), `The word in note ${i + 1} is ${w}.\n`);
// Filler the model is told to ignore: it makes the prompt long enough to be cached, and is the same for every model.
const filler = Array.from({ length: 220 }, (_, i) => `Reference line ${i + 1}: this line is filler and carries no instruction.`).join("\n");
const system = `You are checking a tool harness. Follow the user's steps exactly, one tool call per turn.\n\n${filler}`;
const prompt = `Read servers/notes/note1.txt to servers/notes/note5.txt with read_workspace_file, one file per turn, in order. Then answer with the five words in order, separated by spaces, and nothing else.`;

let failed = 0;
for (const name of opt.models.split(",")) for (const effort of efforts) {
  const model = modelOf(name);
  const client = model.provider === "anthropic" ? new Anthropic({ maxRetries: 2 }) : ((model.provider === "gemini" ? geminiClient() : openaiClient()) as unknown as Anthropic);
  const ep = await runEpisode({ client, model: name, arm: "raw", system, prompt, servers: [], workspace, maxTurns: 12, maxTokens: 8192, effort, maxCostUsd: 0.5 });
  const late = ep.perTurn.slice(2), cached = late.reduce((n, t) => n + t[1], 0) / Math.max(1, late.reduce((n, t) => n + t[0] + t[1] + t[2], 0));
  const unreadable = ep.messages.flatMap((m) => (Array.isArray(m.content) ? m.content : [])).filter((b: any) => b.type === "tool_result" && /not a JSON object/.test(String(b.content))).length;
  const problems = [
    ep.stop !== "answered" && `stopped with ${ep.stop}${ep.error ? `: ${ep.error}` : ""}`,
    ep.reads < 5 && `made ${ep.reads} of the 5 reads`,
    unreadable > 0 && `${unreadable} call(s) had unreadable arguments`,
    !words.every((w) => ep.finalText.toLowerCase().includes(w)) && `the answer lacks the words: ${JSON.stringify(ep.finalText.slice(0, 120))}`,
    late.length > 0 && cached < 0.5 && `from turn 3 on only ${Math.round(100 * cached)}% of the prompt was read from the cache`,
    !(ep.costUsdTiered > 0) && "the cost is zero",
  ].filter(Boolean);
  failed += problems.length ? 1 : 0;
  console.log(`\n${name} (${model.provider}, ${model.apiModel}; request ${JSON.stringify(reasoning(model, effort))}): ${problems.length ? "FAIL" : "PASS"}`);
  for (const p of problems) console.log(`  ! ${p}`);
  console.log(`  turns ${ep.turns}, reads ${ep.reads}, ${ep.outputTokens} output tokens, ${ep.seconds.toFixed(1)} s; cost $${ep.costUsdTiered.toFixed(6)} at models.json prices`);
  if (ep.perTurn[0]?.[1]) console.log(`  the first request read ${ep.perTurn[0][1]} tokens from the cache, which another episode wrote: this vendor shares cached prefixes between episodes`);
  console.log("  turn   input  cache read  cache write  output      usd   model ms  usage as the vendor returned it");
  for (const [i, t] of ep.perTurn.entries()) console.log(`  ${String(i + 1).padStart(4)} ${t.map((n, k) => String(n).padStart([7, 11, 12, 7][k])).join(" ")} ${turnCost(model, t).toFixed(6).padStart(8)} ${String(ep.perTurnMs[i]?.[0] ?? "").padStart(10)}  ${JSON.stringify(ep.rawUsage[i])}`);
}
fs.rmSync(workspace, { recursive: true });
console.log(failed ? `\n${failed} check(s) FAILED` : "\nall models passed; now compare the costs above with each vendor's billing page");
process.exitCode = failed ? 1 : 0;
