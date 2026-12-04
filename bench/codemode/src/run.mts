// Runs the benchmark: every (model, setup, task, repetition) is one episode,
// a fresh shop and a fresh conversation. Results append to results/runs.jsonl,
// and episodes already there are skipped, so an interrupted run resumes.
//
//   node src/run.mts --models claude-sonnet-5-5,claude-haiku-5-5 --setups A,B,C,D --reps 3 --concurrency 8
//   node src/run.mts --tasks agg-late-q2 --reps 1        # a smoke test

import Anthropic from "@anthropic-ai/sdk";
import fs from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";
import { fileURLToPath } from "node:url";
import { openSession } from "./server.mts";
import type { Suite } from "./suites.mts";
import { systemPrompt, modelTools, execute, executePython, isPython, callDirect, SETUPS, type SetupId } from "./setups.mts";
import { TASKS, normalize, diffKeys, type Task } from "./tasks.mts";
import { seed } from "./data.mts";
import { expectations, grade, type Expectation } from "./expect.mts";

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const { values: opt } = parseArgs({ options: {
  models: { type: "string", default: "claude-sonnet-5-5,claude-haiku-5-5" },
  suite: { type: "string", default: "standard" },
  setups: { type: "string", default: "A,B,C,D" },
  tasks: { type: "string", default: "" },
  reps: { type: "string", default: "3" },
  concurrency: { type: "string", default: "6" },
  effort: { type: "string", default: "medium" },
  "max-turns": { type: "string", default: "24" },
  out: { type: "string", default: "" },
} });

const MODELS = opt.models!.split(",");
const SUITE = opt.suite as Suite;
if (!opt.out) opt.out = path.join(root, SUITE === "standard" ? "results/runs.jsonl" : `results/runs-${SUITE}.jsonl`);
const SETUP_IDS = opt.setups!.split(",") as SetupId[];
const TASK_LIST = opt.tasks ? TASKS.filter(t => opt.tasks!.split(",").includes(t.id)) : TASKS;
const REPS = Number(opt.reps), MAX_TURNS = Number(opt["max-turns"]);
const client = new Anthropic({ maxRetries: 8, timeout: 600_000 });

export interface RunRecord {
  suite: string; model: string; setup: SetupId; setupName: string; task: string; category: string; rep: number;
  pass: boolean; answer?: string; expected?: unknown; wrongState: string[];
  stop: "answered" | "max_turns" | "refusal" | "max_tokens" | "harness_error"; error?: string;
  badCalls: { tool: string; outcome: string; message?: string; args: unknown }[]; typeErrors: string[]; stateDiff?: Record<string, unknown>;
  turns: number; actions: number;
  serverCalls: number; invalidArgs: number; unknownTool: number; toolErrors: number; badMutatingCalls: number; clientRefusals: number;
  typeErrorRuns: number; typeErrorCount: number; runtimeErrors: number; syntaxErrors: number; timeouts: number;
  inputTokens: number; cacheReadTokens: number; cacheWriteTokens: number; outputTokens: number; costUsd: number; seconds: number;
}

// $ per million tokens (input, output, cache read), from the published price table; cache writes cost 1.25x input.
const PRICE: Record<string, { in: number; out: number; read: number }> = {
  "claude-opus-5-5": { in: 4, out: 20, read: 0.2 },
  "claude-sonnet-5-5": { in: 2, out: 10, read: 0.1 },
  "claude-haiku-5-5": { in: 0.1, out: 0.5, read: 0.01 },
};

async function episode(model: string, setup: SetupId, task: Task, rep: number, exp: Expectation): Promise<RunRecord> {
  const started = Date.now();
  const s = await openSession(SUITE);
  const rec: RunRecord = {
    suite: SUITE, model, setup, setupName: SETUPS[setup], task: task.id, category: task.category, rep, pass: false, wrongState: [], stop: "max_turns", badCalls: [], typeErrors: [],
    turns: 0, actions: 0, serverCalls: 0, invalidArgs: 0, unknownTool: 0, toolErrors: 0, badMutatingCalls: 0, clientRefusals: 0,
    typeErrorRuns: 0, typeErrorCount: 0, runtimeErrors: 0, syntaxErrors: 0, timeouts: 0,
    inputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0, outputTokens: 0, costUsd: 0, seconds: 0,
  };
  const system: Anthropic.TextBlockParam[] = [{ type: "text", text: systemPrompt(setup, SUITE), cache_control: { type: "ephemeral" } }];
  const tools = modelTools(setup, SUITE) as Anthropic.Tool[];
  const messages: Anthropic.MessageParam[] = [{ role: "user", content: task.prompt }];
  let finalText = "";
  try {
    while (rec.turns < MAX_TURNS) {
      rec.turns++;
      const res = await client.messages.create({
        model, max_tokens: 16000, system, tools, messages,
        cache_control: { type: "ephemeral" },
        output_config: { effort: opt.effort as "low" | "medium" | "high" },
      } as Anthropic.MessageCreateParamsNonStreaming);
      const u = res.usage;
      rec.inputTokens += u.input_tokens; rec.outputTokens += u.output_tokens;
      rec.cacheReadTokens += u.cache_read_input_tokens ?? 0; rec.cacheWriteTokens += u.cache_creation_input_tokens ?? 0;
      messages.push({ role: "assistant", content: res.content });
      if (res.stop_reason === "refusal") { rec.stop = "refusal"; break; }
      const uses = res.content.filter((b): b is Anthropic.ToolUseBlock => b.type === "tool_use");
      if (!uses.length) {
        finalText = res.content.filter((b): b is Anthropic.TextBlock => b.type === "text").map(b => b.text).join("\n");
        rec.stop = res.stop_reason === "max_tokens" ? "max_tokens" : "answered";
        break;
      }
      const results: Anthropic.ToolResultBlockParam[] = [];
      for (const use of uses) {
        rec.actions++;
        if (setup === "A") {
          const r = await callDirect(s.client, use.name, use.input);
          results.push({ type: "tool_result", tool_use_id: use.id, content: r.output, is_error: r.isError });
        } else {
          const code = String((use.input as { code?: unknown }).code ?? "");
          const r = isPython(setup) ? await executePython(setup, code, s.url, SUITE) : await execute(setup, code, s.client, SUITE);
          rec.clientRefusals += r.refusals.length;
          for (const refusal of r.refusals) rec.badCalls.push({ tool: refusal.tool, outcome: "refused_by_client", message: refusal.message.slice(0, 300), args: refusal.args });
          if (r.kind === "type_error") { rec.typeErrorRuns++; rec.typeErrorCount += r.typeErrors!.length; rec.typeErrors.push(...r.typeErrors!.slice(0, 5).map(e => e.slice(0, 300))); }
          if (r.kind === "runtime_error") rec.runtimeErrors++;
          if (r.kind === "syntax_error") rec.syntaxErrors++;
          if (r.kind === "timeout") rec.timeouts++;
          results.push({ type: "tool_result", tool_use_id: use.id, content: r.output, is_error: r.isError });
        }
      }
      messages.push({ role: "user", content: results });
    }
  } catch (e) {
    rec.stop = "harness_error"; rec.error = (e as Error).message.slice(0, 500);
  }
  for (const c of s.log) {
    rec.serverCalls++;
    if (c.outcome === "invalid_args") rec.invalidArgs++;
    if (c.outcome === "unknown_tool") rec.unknownTool++;
    if (c.outcome === "tool_error") rec.toolErrors++;
    if (c.mutating && c.outcome !== "ok") rec.badMutatingCalls++;
    if (c.outcome !== "ok") rec.badCalls.push({ tool: c.tool, outcome: c.outcome, message: c.message?.slice(0, 300), args: c.args });
  }
  const tdir = path.join(path.dirname(opt.out!), "transcripts");
  fs.mkdirSync(tdir, { recursive: true });
  fs.writeFileSync(path.join(tdir, `${SUITE}__${model}__${setup}__${task.id}__${rep}.json`), JSON.stringify({ system: setup, task: task.prompt, messages, finalText }));
  Object.assign(rec, grade(task, exp, s, finalText));
  // Keep the parts of the final state that differ from the seed, so a grader fix can re-grade without rerunning.
  const fin = normalize(s.db, task), base = normalize(seed(), task);
  rec.stateDiff = Object.fromEntries(diffKeys(fin, base).map(k => [k, fin[k]]));
  const p = PRICE[model] ?? { in: 0, out: 0, read: 0 };
  rec.costUsd = (rec.inputTokens * p.in + rec.cacheWriteTokens * p.in * 1.25 + rec.cacheReadTokens * p.read + rec.outputTokens * p.out) / 1e6;
  rec.seconds = (Date.now() - started) / 1000;
  await s.close();
  return rec;
}

const exp = await expectations();
fs.mkdirSync(path.dirname(opt.out!), { recursive: true });
const done = new Set(fs.existsSync(opt.out!) ? fs.readFileSync(opt.out!, "utf8").split("\n").filter(Boolean).map(l => { const r = JSON.parse(l); return r.stop === "harness_error" ? "" : `${r.model}|${r.setup}|${r.task}|${r.rep}`; }) : []);
const jobs: [string, SetupId, Task, number][] = [];
for (let rep = 0; rep < REPS; rep++) for (const m of MODELS) for (const t of TASK_LIST) for (const s of SETUP_IDS)
  if (!done.has(`${m}|${s}|${t.id}|${rep}`)) jobs.push([m, s, t, rep]);
console.log(`${jobs.length} episodes to run (${done.size} already done)`);

let next = 0, finished = 0;
const t0 = Date.now();
await Promise.all(Array.from({ length: Number(opt.concurrency) }, async () => {
  while (next < jobs.length) {
    const [m, s, t, rep] = jobs[next++];
    const r = await episode(m, s, t, rep, exp.get(t.id)!);
    fs.appendFileSync(opt.out!, JSON.stringify(r) + "\n");
    finished++;
    console.log(`[${finished}/${jobs.length} ${Math.round((Date.now() - t0) / 1000)}s] ${m} ${s} ${t.id} #${rep}: ${r.pass ? "PASS" : "fail"} ${r.stop} turns=${r.turns} invalid=${r.invalidArgs} typeErr=${r.typeErrorRuns} $${r.costUsd.toFixed(4)}${r.error ? ` ${r.error}` : ""}`);
  }
}));
