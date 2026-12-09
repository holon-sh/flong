// Runs a benchmark's tasks in every arm. Each (model, task, run) is done in all arms back to back,
// so the arms see the same servers, data and API conditions. The order of the arms within a job is
// balanced: a task's runs take the cyclic rotations of the arm list (reversed for every other task),
// so over three runs each arm holds each position once in every task, and position effects cancel
// out of arm contrasts within the task. Each record keeps its position. Records append to <out>/runs.jsonl
// (finished episodes are skipped, so an interrupted run resumes); transcripts go to <out>/transcripts/.
// Every model must be listed in models.json. After each record the rules of src/tripwires.mts are checked; one that
// fires stops new episodes, is written to <out>/pauses.jsonl, and ends the run with exit code 2 (--ack <rule,...>
// runs on past rules that have been looked into). BUDGET_USD ends it with exit code 3.
//
//   node src/run.mts --bench mcpmark --tasks <id,id,...> --models claude-haiku-5-5 --reps 1 --out results/pilot

import fs from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";
import { geminiClient } from "./gemini-agent.mts";
import { keyFor, openaiClient } from "./openai-agent.mts";
import { modelOf, pricedAsOf } from "./models.mts";
import { check, type Rec } from "./tripwires.mts";
import Anthropic from "@anthropic-ai/sdk";
import { ARMS, runEpisode, type Arm, type Episode } from "./agent.mts";
import { pythonRuntime } from "./sandbox.mts";
import { connect, writeWorkspace, flongBinary, language, type ServerSpec, type Connected } from "./servers.mts";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";

export interface BenchTask { id: string; prompt: string; [k: string]: unknown }
export interface Prepared { servers: ServerSpec[]; cleanup: () => Promise<void> }
export interface Grade { pass: boolean; score?: number; details?: unknown }
export interface Adapter {
  name: string;
  system: string;     // the benchmark's own system prompt, unchanged
  maxTurns: number;   // the benchmark's own limit
  maxToolCalls?: number;  // the benchmark's own cap on tool calls, if it has one
  maxTokens: number;      // output tokens per model turn: the benchmark's own, or one that never binds
  toolTimeoutMs?: number; // the benchmark's own limit on one tool call
  tasks(ids: string[]): Promise<BenchTask[]>;
  prepare(task: BenchTask, slot: string): Promise<Prepared>;
  grade(task: BenchTask, episode: Episode, prepared: Prepared): Promise<Grade>;
}

const { values: opt } = parseArgs({ options: {
  bench: { type: "string" }, tasks: { type: "string", default: "" }, models: { type: "string", default: "claude-haiku-5-5" },
  arms: { type: "string", default: ARMS.join(",") }, reps: { type: "string", default: "1" }, out: { type: "string", default: "results/pilot" },
  effort: { type: "string", default: "medium" }, concurrency: { type: "string", default: "1" },
  "thinking-display": { type: "string", default: "" }, ack: { type: "string", default: "" },
} });

// Before anything else, so a failure costs nothing: every model is priced (models.json) and its vendor's key is set.
const models = opt.models!.split(",").map(modelOf);
for (const m of models) {
  const key = m.provider === "anthropic" ? undefined : m.provider === "gemini" ? "GEMINI_API_KEY" : keyFor(m.provider);
  if (key && !process.env[key]) throw new Error(`${key} is not set, and ${m.name} needs it`);
}
const adapter: Adapter = (await import(`./bench-${opt.bench}.mts`)).default;
// The generator under test, recorded in every record: the commit of the flong source it was built
// from (the binary must be newer than that commit's last change to the generator) and its hash.
const buildOf = (binary: string) => {
  const root = path.resolve(path.dirname(binary), "../../..");
  const commit = execFileSync("git", ["-C", root, "log", "-1", "--format=%H", "--", "src", "cli"]).toString().trim();
  const changed = Number(execFileSync("git", ["-C", root, "log", "-1", "--format=%ct", "--", "src", "cli"]).toString().trim()) * 1000;
  const dirty = execFileSync("git", ["-C", root, "status", "--porcelain", "--", "src", "cli"]).toString().trim();
  if (fs.statSync(binary).mtimeMs < changed || dirty) throw new Error(`${binary} is older than flong's source at ${commit.slice(0, 7)} or the source has uncommitted changes: rebuild it`);
  return { commit, sha256: createHash("sha256").update(fs.readFileSync(binary)).digest("hex") };
};
const out = path.resolve(opt.out!, adapter.name);
fs.mkdirSync(path.join(out, "transcripts"), { recursive: true });
const runsFile = path.join(out, "runs.jsonl");
// An episode that ended in a harness error is not done: a resume runs it again (the failed record
// stays in the file, and the summary leaves it out).
// A claim the judge could not grade (an API error after its retries, such as an empty credit balance) is
// a failure of this harness, not of the answer: the record is a harness error and a resume runs it again.
const judgeFailure = (grade: Grade | undefined) => {
  const failed = ((grade?.details as any)?.perClaim ?? []).find((c: any) => String(c.reason ?? "").startsWith("Evaluation failed"));
  return failed ? `judge: ${failed.reason}` : undefined;
};
const records: Rec[] = fs.existsSync(runsFile) ? fs.readFileSync(runsFile, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l)) : [];
const started = records.length;  // records from here on are this run's (src/tripwires.mts)
const done = new Set(records.filter((r) => !r.harnessError).map((r) => `${r.model}|${r.task}|${r.rep}|${r.arm}`));
const tasks = await adapter.tasks(opt.tasks ? opt.tasks.split(",") : []);
const arms = opt.arms!.split(",") as Arm[];
// The harness commit (bench/arms), and whether its source differs from that commit, in every record.
const harnessCommit = (() => {
  try {
    const head = execFileSync("git", ["rev-parse", "--short=7", "HEAD"], { cwd: import.meta.dirname }).toString().trim();
    const dirty = execFileSync("git", ["status", "--porcelain", "--", "."], { cwd: import.meta.dirname }).toString().trim() !== "";
    return dirty ? `${head}+changes` : head;
  } catch { return "unknown"; }
})();
const builds = Object.fromEntries(arms.map((a) => [a, buildOf(flongBinary(a))]));
for (const a of arms.filter((a) => a.startsWith("flong"))) console.log(`${a}: flong ${builds[a].commit.slice(0, 7)} (binary sha256 ${builds[a].sha256.slice(0, 12)})`);
if (arms.some((a) => language(a) === "Python")) await pythonRuntime();  // before any episode, so a failure costs nothing
// Every model runs behind the Anthropic SDK's one call (src/gemini-agent.mts, src/openai-agent.mts).
const clients = new Map<string, Anthropic>();
const clientFor = (model: string) => {
  const provider = modelOf(model).provider;
  if (!clients.has(provider)) clients.set(provider, provider === "anthropic" ? new Anthropic({ maxRetries: 8, timeout: 600_000 }) : (provider === "gemini" ? geminiClient() : openaiClient()) as unknown as Anthropic);
  return clients.get(provider)!;
};
// The reasoning setting each record keeps: --effort for Claude and Gemini, the model's fixed `request` for the rest.
const settingOf = (model: string) => modelOf(model).request ?? { effort: opt.effort };

const jobs: { model: string; task: BenchTask; rep: number; taskIndex: number }[] = [];
for (let rep = 0; rep < Number(opt.reps); rep++) for (const { name: model } of models) for (const [taskIndex, task] of tasks.entries()) jobs.push({ model, task, rep, taskIndex });
console.log(`${adapter.name}: ${jobs.length} (model, task, run) jobs × ${arms.length} arms; ${done.size} episodes already done`);

// Arm order rotates across tasks and runs together, so each arm holds each position about equally often over the
// tasks of one run, whatever the number of runs (pilot 10; earlier pilots rotated by run and reversed odd tasks).
const armOrder = (taskIndex: number, rep: number): Arm[] => {
  const k = (taskIndex + rep) % arms.length;
  return [...arms.slice(k), ...arms.slice(0, k)];
};

// What stops new episodes: a tripwire, or the spend guard. Episodes already running finish and are recorded; a
// (model, task, run) left with some arms undone is finished by the next run.
let halted: { code: number; why: string } | undefined;
const acked = new Set(opt.ack!.split(",").filter(Boolean));
const pausesFile = path.join(out, "pauses.jsonl");
for (const rule of acked) fs.appendFileSync(pausesFile, JSON.stringify({ at: new Date().toISOString(), ack: rule }) + "\n");
// A spend guard shared by every runner writing under the same results folder: with BUDGET_USD set, no new episode
// starts once the agent cost of records written since BUDGET_SINCE (an ISO time), plus what the episodes now
// running are expected to cost (the model's mean so far in this benchmark), reaches it.
const budget = Number(process.env.BUDGET_USD ?? Infinity), since = process.env.BUDGET_SINCE ?? "";
const billed = (r: Rec) => r.costUsdTiered ?? r.costUsd ?? 0;
const spentSince = () => fs.readdirSync(path.dirname(out)).map((d) => path.join(path.dirname(out), d, "runs.jsonl")).filter((f) => fs.existsSync(f))
  .flatMap((f) => fs.readFileSync(f, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l)))
  .filter((r) => (r.at ?? "") >= since).reduce((n, r) => n + billed(r), 0);
const running = new Map<string, number>();  // slot -> the expected cost of the episode it is running
const expected = (model: string) => {
  const costs = records.filter((r) => r.model === model && !r.harnessError).map(billed);
  return costs.length ? costs.reduce((a, b) => a + b, 0) / costs.length : 0;
};
const overBudget = () => {
  if (!Number.isFinite(budget)) return false;
  const spent = spentSince(), flying = [...running.values()].reduce((a, b) => a + b, 0);
  if (spent + flying < budget) return false;
  halted ??= { code: 3, why: `budget: $${spent.toFixed(2)} spent since ${since || "the start"} and about $${flying.toFixed(2)} running, at the $${budget} limit` };
  return true;
};

let finished = 0;
async function job({ model, task, rep, taskIndex }: (typeof jobs)[number], slot: string) {
  const order = armOrder(taskIndex, rep);
  for (const [position, arm] of order.entries()) {
    const key = `${model}|${task.id}|${rep}|${arm}`;
    if (done.has(key)) continue;
    if (halted || overBudget()) return;
    running.set(slot, expected(model));
    let prepared: Prepared | undefined;
    const servers: Connected[] = [];
    let ep: Episode | undefined, grade: Grade | undefined, error: string | undefined;
    try {
      // A setup failure is a harness error like any other: recorded, and run again on resume.
      prepared = await adapter.prepare(task, slot);
      for (const spec of prepared.servers) servers.push(await connect(spec));
      const workspace = path.join(out, "workspaces", slot);
      writeWorkspace(workspace, arm, servers);
      ep = await runEpisode({ client: clientFor(model), model, arm, system: adapter.system, prompt: task.prompt, servers, workspace, maxTurns: adapter.maxTurns, maxToolCalls: adapter.maxToolCalls, maxTokens: adapter.maxTokens, toolTimeoutMs: adapter.toolTimeoutMs, effort: opt.effort, thinkingDisplay: (opt["thinking-display"] || undefined) as any });
      grade = await adapter.grade(task, ep, prepared!);
    } catch (e) {
      error = (e as Error).stack?.slice(0, 1500) ?? String(e);
    } finally {
      for (const s of servers) await s.close().catch(() => {});
      await prepared?.cleanup().catch(() => {});
    }
    running.delete(slot);
    const { messages, rawUsage, ...rest } = ep ?? ({} as Partial<Episode>);
    const record = { bench: adapter.name, task: task.id, rep, ...rest, model, arm, position, flong: builds[arm].commit, harness: harnessCommit, priced: pricedAsOf, request: settingOf(model), pass: grade?.pass ?? false, score: grade?.score, grade: grade?.details, harnessError: error ?? (rest.stop === "harness_error" ? rest.error : undefined) ?? judgeFailure(grade), at: new Date().toISOString() };
    fs.appendFileSync(runsFile, JSON.stringify(record) + "\n");
    records.push(record as Rec);
    for (const trip of check(records, started)) {
      if (acked.has(trip.rule)) continue;
      fs.appendFileSync(pausesFile, JSON.stringify({ at: record.at, ...trip, model, task: task.id, rep, arm }) + "\n");
      console.log(`TRIPWIRE ${trip.rule}: ${trip.detail}`);
      halted ??= { code: 2, why: `${trip.rule}: ${trip.detail}` };
    }
    fs.writeFileSync(path.join(out, "transcripts", `${model.replace(/[^\w.-]/g, "_")}__${task.id.replace(/[^\w.-]/g, "_")}__${rep}__${arm}.json`), JSON.stringify({ system: adapter.system, prompt: task.prompt, messages, finalText: ep?.finalText, usage: rawUsage }));
    console.log(`[${++finished}] ${model} ${task.id} #${rep} ${arm}: ${(record.grade as any)?.pending ? "GRADE PENDING" : record.pass ? "PASS" : "FAIL"} turns=${rest.turns ?? "-"} calls=${rest.toolCalls ?? "-"} $${(rest.costUsd ?? 0).toFixed(4)}${record.harnessError ? " HARNESS: " + record.harnessError.split("\n")[0] : ""}`);
  }
}

// While this runner writes, a lock beside the records keeps src/judge-batch.mts from rewriting them.
const lock = runsFile + ".lock";
fs.writeFileSync(lock, String(process.pid));
const queue = [...jobs];
await Promise.all(Array.from({ length: Number(opt.concurrency) }, async (_, i) => {
  for (let j = queue.shift(); j; j = queue.shift()) {
    if (halted || overBudget()) break;
    await job(j, `slot${i}`);
  }
}));
fs.rmSync(lock, { force: true });
const spent = (fs.existsSync(runsFile) ? fs.readFileSync(runsFile, "utf8") : "").split("\n").filter(Boolean).reduce((n, l) => n + (JSON.parse(l).costUsd ?? 0), 0);
console.log(`${halted ? "stopped" : "done"}; spend recorded in ${runsFile}: $${spent.toFixed(2)}`);
if (halted) {
  console.log(`STOPPED: ${halted.why}`);
  if (halted.code === 2) console.log(`No episode started after it. Look into it, then run the same command again; add --ack <rule> to run on past a rule that is understood (${pausesFile}).`);
  process.exitCode = halted.code;
}
