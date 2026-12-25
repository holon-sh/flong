// Runs a benchmark's tasks in every arm. Each (model, task, run) is done in all arms back to back,
// so the arms see the same servers, data and API conditions. The order of the arms within a job is
// balanced: a task's runs take the cyclic rotations of the arm list (reversed for every other task),
// so over three runs each arm holds each position once in every task, and position effects cancel
// out of arm contrasts within the task. Each record keeps its position. Records append to <out>/runs.jsonl
// (finished episodes are skipped, so an interrupted run resumes); transcripts go to <out>/transcripts/.
// Every model must be listed in models.json. After each record the rules of src/tripwires.mts are checked; one that
// fires stops new episodes, is written to <out>/pauses.jsonl, and ends the run with exit code 2 (--ack <rule,...>
// runs on past rules that have been looked into; --ack <rule>:<model> for one model only). BUDGET_USD, a cap on
// what the results folder has cost, agent and judges together (src/spend.mts), ends it with exit code 3.
//
// --effort is one reasoning-effort level, or a list: each (model, task, run) takes its level from the list by a rule
// on the three names alone (effortOf in src/models.mts), so every arm of a job runs at the same level and a resume
// gives each job the level it had. With as many runs as levels every task runs at every level; with one run the
// tasks are split among them.
//
//   node src/run.mts --bench mcpmark --tasks <id,id,...> --models claude-haiku-5-5 --reps 1 --out results/pilot
//   node src/run.mts --bench mcpmark --models glm-5.4 --effort low,high --reps 1 --out results/tier1
//   node src/run.mts --bench mcpmark --models claude-haiku-5-5 --effort low,high,medium,low,high --reps 5 --out results/tier1

import fs from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";
import { geminiClient } from "./gemini-agent.mts";
import { keyFor, openaiClient } from "./openai-agent.mts";
import { effortOf, modelOf, pricedAsOf, reasoning, recordedEffort, turnCost } from "./models.mts";
import { lockFile } from "./lock.mts";
import { budget as budgetOf, describe, judgeUsd, since as sinceOf, spent, total } from "./spend.mts";
import { check, type Rec } from "./tripwires.mts";
import Anthropic from "@anthropic-ai/sdk";
import { ALL_ARMS, PROMPT_WORDING, runEpisode, type Arm, type Episode } from "./agent.mts";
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
  // Throws when the benchmark's own settings cannot work (a judge that grades in batches only, with no deferral),
  // before anything is run.
  ready?(): void;
  tasks(ids: string[]): Promise<BenchTask[]>;
  prepare(task: BenchTask, slot: string): Promise<Prepared>;
  grade(task: BenchTask, episode: Episode, prepared: Prepared): Promise<Grade>;
}

const { values: opt } = parseArgs({ options: {
  bench: { type: "string" }, tasks: { type: "string", default: "" }, models: { type: "string", default: "claude-haiku-5-5" },
  // The study's two clients: code mode on the raw tool list, and flong. Any other client is asked for by name.
  arms: { type: "string", default: "raw,flong-next" }, reps: { type: "string", default: "1" }, out: { type: "string", default: "results/pilot" },
  effort: { type: "string", default: "medium" }, concurrency: { type: "string", default: "1" },
  "thinking-display": { type: "string", default: "" }, ack: { type: "string", default: "" },
  // An episode that has ended in a harness error this many times is not run again (the run reports it).
  attempts: { type: "string", default: "3" },
  // Prints the episodes this command would run, in the order one slot runs them, and runs none.
  plan: { type: "boolean", default: false },
  // A file of records to run again, one a line: {"model", "task", "rep", "arm", "at"}. A record it names is kept
  // in the file and is not done; a later record of the same episode is. For a session run, whose episode is thrown
  // away when its session broke the run's rules (session-run/stage3_thrown.py).
  again: { type: "string", default: "" },
} });

// Before anything else, so a mistake in the command costs nothing: every model is priced (models.json) and its
// vendor's key is set; every arm is one the harness has; no model, task or arm is listed twice (each would be run
// and billed twice); the counts and the cap are numbers; and every model accepts every effort level asked for.
const twice = (name: string, xs: string[]) => {
  const again = xs.find((x, i) => xs.indexOf(x) !== i);
  if (again !== undefined) throw new Error(`--${name} lists ${JSON.stringify(again)} twice: it would be run and billed twice`);
};
twice("models", opt.models!.split(","));
twice("tasks", opt.tasks ? opt.tasks.split(",") : []);
const models = opt.models!.split(",").map(modelOf);
const dryRun = process.env.ANTHROPIC_API_KEY === "dry-run" && Boolean(process.env.ANTHROPIC_BASE_URL);
for (const m of models) {
  const key = opt.plan || dryRun || m.provider === "anthropic" ? undefined : m.provider === "gemini" ? "GEMINI_API_KEY" : keyFor(m.provider);
  if (key && !process.env[key]) throw new Error(`${key} is not set, and ${m.name} needs it`);
}
const arms = opt.arms!.split(",") as Arm[];
for (const a of arms) if (!ALL_ARMS.includes(a)) throw new Error(`--arms: ${JSON.stringify(a)} is not an arm (the arms are ${ALL_ARMS.join(", ")})`);
twice("arms", arms);
const whole = (name: "reps" | "concurrency" | "attempts") => {
  const n = Number(opt[name]);
  if (!Number.isInteger(n) || n < 1) throw new Error(`--${name} is ${JSON.stringify(opt[name])}, not a whole number of 1 or more`);
  return n;
};
const reps = whole("reps"), concurrency = whole("concurrency"), maxAttempts = whole("attempts");
const efforts = opt.effort!.split(",");
for (const m of models) for (const e of efforts) reasoning(m, e);
if (efforts.length > 1 && reps !== 1 && reps % efforts.length) throw new Error(`--effort lists ${efforts.length} levels and --reps is ${reps}: a task's runs would not cover the levels equally (use 1 run, or a multiple of ${efforts.length})`);
const budget = budgetOf(), since = sinceOf();
if (since) console.log(`BUDGET_SINCE: spend counts from ${since}`);
const adapter: Adapter = (await import(`./bench-${opt.bench}.mts`)).default;
adapter.ready?.();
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
// One writer per records file (src/lock.mts). The lock is taken before the records are read: a second runner
// started while the first was still finishing its episodes took them for undone, and ran and billed them again.
const unlock = lockFile(runsFile, "run.mts");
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
const again = new Set(opt.again ? fs.readFileSync(opt.again, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l)).map((a) => `${a.model}|${a.task}|${a.rep}|${a.arm}|${a.at}`) : []);
const done = new Set(records.filter((r) => !r.harnessError && !again.has(`${r.model}|${r.task}|${r.rep}|${r.arm}|${r.at}`)).map((r) => `${r.model}|${r.task}|${r.rep}|${r.arm}`));
// How often each episode has ended in a harness error. One that fails every time (a request the vendor always
// refuses, a set-up that cannot work) was run and billed again on every resume, and the run could not end.
const attempts = new Map<string, number>();
for (const r of records) if (r.harnessError) attempts.set(`${r.model}|${r.task}|${r.rep}|${r.arm}`, (attempts.get(`${r.model}|${r.task}|${r.rep}|${r.arm}`) ?? 0) + 1);
const tasks = await adapter.tasks(opt.tasks ? opt.tasks.split(",") : []);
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
// One flong build per client in a results folder. Episodes made with another build of the generator are another
// treatment; a resume after a rebuild pooled the two without a word.
for (const a of arms.filter((a) => a.startsWith("flong") || a === "raw-names" || a === "raw-sigs")) {
  const other = records.find((r: any) => r.arm === a && !r.harnessError && r.flong && r.flong !== builds[a].commit) as any;
  if (other) throw new Error(`${runsFile} has ${a} episodes made with flong ${String(other.flong).slice(0, 7)}, and this build is ${builds[a].commit.slice(0, 7)}: run with that build, or give another --out`);
}
// One wording of the agent prompt in a results folder, for the same reason. Records from before the wording was
// recorded ran pilot 11's.
{
  const other = records.find((r: any) => r.arm !== "tools" && !r.harnessError && (r.prompt ?? "pilot11") !== PROMPT_WORDING) as any;
  if (other) throw new Error(`${runsFile} has episodes run with the ${other.prompt ?? "pilot11"} prompt, and this run's is ${PROMPT_WORDING}: ${PROMPT_WORDING === "pilot11" ? "unset ARMS_PROMPT" : "set ARMS_PROMPT=pilot11"}, or give another --out`);
}
console.log(`agent prompt: ${PROMPT_WORDING}`);
if (arms.some((a) => language(a) === "Python")) await pythonRuntime();  // before any episode, so a failure costs nothing
// Every model runs behind the Anthropic SDK's one call (src/gemini-agent.mts, src/openai-agent.mts).
const clients = new Map<string, Anthropic>();
const clientFor = (model: string) => {
  const provider = dryRun ? "anthropic" : modelOf(model).provider;
  if (!clients.has(provider)) clients.set(provider, provider === "anthropic" ? new Anthropic({ maxRetries: 8, timeout: 600_000 }) : (provider === "gemini" ? geminiClient() : openaiClient()) as unknown as Anthropic);
  return clients.get(provider)!;
};

const jobs: { model: string; task: BenchTask; rep: number; taskIndex: number; effort: string }[] = [];
for (let rep = 0; rep < reps; rep++) for (const { name: model } of models) for (const [taskIndex, task] of tasks.entries()) jobs.push({ model, task, rep, taskIndex, effort: effortOf(efforts, model, task.id, rep) });
console.log(`${adapter.name}: ${jobs.length} (model, task, run) jobs × ${arms.length} arms; ${done.size} episodes already done`);
if (efforts.length > 1) for (const { name } of models) console.log(`${name}: reasoning effort ${efforts.filter((e, i) => efforts.indexOf(e) === i).map((e) => `${e} in ${jobs.filter((j) => j.model === name && j.effort === e).length} jobs`).join(", ")}`);
// A job's arms are compared with each other, so they share one level. A finished episode of a job that ran at
// another level than this command gives it (a resume with a different --effort) would mix levels within the job.
const planned = new Map(jobs.map((j) => [`${j.model}|${j.task.id}|${j.rep}`, j.effort]));
const mixed = records.filter((r) => !r.harnessError && planned.has(`${r.model}|${r.task}|${r.rep}`) && recordedEffort(r) !== undefined && recordedEffort(r) !== planned.get(`${r.model}|${r.task}|${r.rep}`));
if (mixed.length) throw new Error(`${mixed.length} finished episodes in ${runsFile} ran at another reasoning effort than --effort ${opt.effort} gives their jobs (the first: ${mixed[0].model} ${mixed[0].task} #${mixed[0].rep} ${mixed[0].arm} at ${recordedEffort(mixed[0])}, now ${planned.get(`${mixed[0].model}|${mixed[0].task}|${mixed[0].rep}`)}): run with the --effort the folder was started with, or use another --out`);

// Arm order rotates across tasks and runs together, so each arm holds each position about equally often over the
// tasks of one run, whatever the number of runs (pilot 10; earlier pilots rotated by run and reversed odd tasks).
const armOrder = (taskIndex: number, rep: number): Arm[] => {
  const k = (taskIndex + rep) % arms.length;
  return [...arms.slice(k), ...arms.slice(0, k)];
};

// --plan: one line per episode still to run, in order. A session-run launcher reads it to start each episode's
// session at its job's reasoning effort (session-run/stage3_args.py); the runner sets the level on a request, and
// a session's level is set where the session starts.
if (opt.plan) {
  for (const j of jobs) for (const arm of armOrder(j.taskIndex, j.rep)) {
    const key = `${j.model}|${j.task.id}|${j.rep}|${arm}`;
    if (!done.has(key) && (attempts.get(key) ?? 0) < maxAttempts) console.log(JSON.stringify({ plan: { model: j.model, task: j.task.id, rep: j.rep, arm, effort: j.effort } }));
  }
  unlock();
  process.exit(0);
}

// What stops new episodes: a tripwire, or the spend guard. Episodes already running finish and are recorded; a
// (model, task, run) left with some arms undone is finished by the next run.
let halted: { code: number; why: string } | undefined;
const acked = new Set(opt.ack!.split(",").filter(Boolean));  // "<rule>", or "<rule>:<model>" for one model only
const pausesFile = path.join(out, "pauses.jsonl");
for (const rule of acked) fs.appendFileSync(pausesFile, JSON.stringify({ at: new Date().toISOString(), ack: rule }) + "\n");
// A spend guard shared by every runner and judge script writing under the same results folder: with BUDGET_USD
// set, no episode starts unless the folder is expected to stay within it with that episode: what the folder has
// cost since BUDGET_SINCE, agent and judges together, plus what is held for answers not yet graded (src/spend.mts),
// what the episodes now running are expected to cost, and what this one is. So a run stops short of the limit, and
// the answers it leaves can be graded under the same limit unless its last episodes cost more than usual. An episode is expected to cost the model's mean so far in this benchmark; for a model with no
// finished episode here, what pilot 11's mean episode would cost at its prices ([uncached, read, written, output]
// tokens over its eight requests). Counted at nothing, every slot started one under a cap that covered none.
const TYPICAL = [18, 56_371, 15_205, 4_286];
const billed = (r: Rec) => (r.costUsdTiered ?? r.costUsd ?? 0) + (r.grade?.judgeUsd ?? (r.grade?.pending ? judgeUsd(r.grade.judge) : 0));
const running = new Map<string, number>();  // slot -> the expected cost of the episode it is running
const expected = (model: string) => {
  const costs = records.filter((r) => r.model === model && !r.harnessError).map(billed);
  return costs.length ? costs.reduce((a, b) => a + b, 0) / costs.length : turnCost(modelOf(model), TYPICAL, false);
};
const overBudget = (model: string) => {
  if (!Number.isFinite(budget)) return false;
  const s = spent(path.dirname(out), since), flying = [...running.values()].reduce((a, b) => a + b, 0), next = expected(model);
  if (total(s) + flying + next <= budget) return false;
  halted ??= { code: 3, why: `budget: ${describe(s)} spent since ${since || "the start"}, about $${flying.toFixed(2)} running, and the next episode would add about $${next.toFixed(next < 0.1 ? 4 : 2)}: past the $${budget} limit` };
  return true;
};

let finished = 0;
const givenUp: string[] = [];
async function job({ model, task, rep, taskIndex, effort }: (typeof jobs)[number], slot: string) {
  const order = armOrder(taskIndex, rep);
  for (const [position, arm] of order.entries()) {
    const key = `${model}|${task.id}|${rep}|${arm}`;
    if (done.has(key)) continue;
    if ((attempts.get(key) ?? 0) >= maxAttempts) { givenUp.push(`${model} ${task.id} #${rep} ${arm}`); continue; }
    if (halted || overBudget(model)) return;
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
      ep = await runEpisode({ client: clientFor(model), model, arm, system: adapter.system, prompt: task.prompt, servers, workspace, maxTurns: adapter.maxTurns, maxToolCalls: adapter.maxToolCalls, maxTokens: adapter.maxTokens, toolTimeoutMs: adapter.toolTimeoutMs, effort, thinkingDisplay: (opt["thinking-display"] || undefined) as any });
      grade = await adapter.grade(task, ep, prepared!);
    } catch (e) {
      error = (e as Error).stack?.slice(0, 1500) ?? String(e);
    } finally {
      for (const s of servers) await s.close().catch(() => {});
      await prepared?.cleanup().catch(() => {});
    }
    running.delete(slot);
    const { messages, rawUsage, ...rest } = ep ?? ({} as Partial<Episode>);
    const record = { bench: adapter.name, task: task.id, rep, ...rest, model, arm, position, flong: builds[arm].commit, prompt: PROMPT_WORDING, harness: harnessCommit, priced: pricedAsOf, effort, request: reasoning(modelOf(model), effort), pass: grade?.pass ?? false, score: grade?.score, grade: grade?.details, harnessError: error ?? (rest.stop === "harness_error" ? rest.error : undefined) ?? judgeFailure(grade), at: new Date().toISOString() };
    fs.appendFileSync(runsFile, JSON.stringify(record) + "\n");
    records.push(record as Rec);
    if (record.harnessError) attempts.set(key, (attempts.get(key) ?? 0) + 1);
    for (const trip of check(records, started)) {
      if (acked.has(trip.rule) || acked.has(`${trip.rule}:${model}`)) continue;
      fs.appendFileSync(pausesFile, JSON.stringify({ at: record.at, ...trip, model, task: task.id, rep, arm }) + "\n");
      console.log(`TRIPWIRE ${trip.rule}: ${trip.detail}`);
      halted ??= { code: 2, why: `${trip.rule}: ${trip.detail}` };
    }
    fs.writeFileSync(path.join(out, "transcripts", `${model.replace(/[^\w.-]/g, "_")}__${task.id.replace(/[^\w.-]/g, "_")}__${rep}__${arm}.json`), JSON.stringify({ system: adapter.system, prompt: task.prompt, messages, finalText: ep?.finalText, usage: rawUsage }));
    console.log(`[${++finished}] ${model} ${task.id} #${rep} ${arm}: ${(record.grade as any)?.pending ? "GRADE PENDING" : record.pass ? "PASS" : "FAIL"} turns=${rest.turns ?? "-"} calls=${rest.toolCalls ?? "-"} $${(rest.costUsdTiered ?? 0).toFixed(4)}${efforts.length > 1 ? ` effort=${effort}` : ""}${record.harnessError ? " HARNESS: " + record.harnessError.split("\n")[0] : ""}`);
  }
}

const queue = [...jobs];
await Promise.all(Array.from({ length: concurrency }, async (_, i) => {
  for (let j = queue.shift(); j; j = queue.shift()) {
    if (halted || overBudget(j.model)) break;
    await job(j, `slot${i}`);
  }
}));
unlock();
console.log(`${halted ? "stopped" : "done"}; ${path.dirname(out)} has cost ${describe(spent(path.dirname(out)))}`);
if (givenUp.length) console.log(`NOT RUN: ${givenUp.length} episodes have each ended in a harness error ${maxAttempts} times and were left out (the first: ${givenUp[0]}). Their tasks are incomplete until the cause is fixed; then run again with a higher --attempts.`);
if (halted) {
  console.log(`STOPPED: ${halted.why}`);
  if (halted.code === 2) console.log(`No episode started after it. Look into it, then run the same command again; add --ack <rule> to run on past a rule that is understood (${pausesFile}).`);
  process.exitCode = halted.code;
}
