// What a results folder has cost, agent and judges together, and the BUDGET_USD cap on it. The runner checks the cap
// before every episode (src/run.mts); the judge scripts check it before they send a batch (src/judge-batch.mts,
// src/judge-second.mts). A cap that counted agent cost alone let judging, which on MCP-Atlas costs more than a cheap
// model's episodes do, run past it.
//
//   <root>/<bench>/runs.jsonl   each record's billed agent cost, and its judge's cost (grade.judgeUsd)
//   <root>/*.jsonl              a second judge's rows (src/judge-second.mts), each with its `usd`
//
// An answer whose grade is still pending (ATLAS_DEFER_JUDGE=1) has no judge cost yet: what its judge is expected to
// charge is held back for it, whichever benchmark's runner or judge script is asking, so the cap covers the judging
// the folder has already made necessary. (Held only by an MCP-Atlas runner, the money went to another benchmark's
// episodes in the same folder, and the grading was then refused.)

import fs from "node:fs";
import path from "node:path";

// BUDGET_USD as a number of dollars; Infinity when it is not set. Anything but plain digits is an error: `$25` and
// `25 USD` once read as no cap at all, and `Infinity` is no cap by another name.
export function budget(text = process.env.BUDGET_USD): number {
  if (text === undefined) return Infinity;
  const n = Number(text);
  if (!/^\d+(\.\d+)?$/.test(text.trim()) || !(n > 0)) throw new Error(`BUDGET_USD is ${JSON.stringify(text)}: write a number of dollars above 0 in plain digits, such as 25 or 0.5 (no $ sign, no unit, no exponent; leave it unset for no cap)`);
  return n;
}
// BUDGET_SINCE, the time from which records count, as an ISO time in UTC; "" for all of them. Records are compared
// with it as instants: compared as text, any form but an ISO time in UTC counted nothing, and the cap was off.
export function since(text = process.env.BUDGET_SINCE ?? ""): string {
  if (!text) return "";
  const t = Date.parse(text);
  if (Number.isNaN(t)) throw new Error(`BUDGET_SINCE is ${JSON.stringify(text)}, not a time such as 2026-12-09T00:00:00Z`);
  return new Date(t).toISOString();
}
// What grading one MCP-Atlas answer costs in a batch, by judge: what pilot 11 paid ($0.0079 Gemini 3.1 Pro, $0.0071
// Claude Sonnet 5.5), and the other Claude models by their price against Sonnet's. JUDGE_USD_PER_ANSWER overrides it.
export function judgeUsd(judge = ""): number {
  const set = process.env.JUDGE_USD_PER_ANSWER;
  if (set !== undefined) {
    if (set.trim() === "" || !(Number(set) >= 0)) throw new Error(`JUDGE_USD_PER_ANSWER is ${JSON.stringify(set)}, not a number of dollars`);
    return Number(set);
  }
  return judge.startsWith("gemini") ? 0.0079 : judge.includes("opus") ? 0.0142 : judge.includes("haiku") ? 0.0004 : 0.0071;
}

// agent and judge: dollars billed. pending: answers not yet graded; held: what grading them is expected to cost.
export interface Spend { agent: number; judge: number; pending: number; held: number }
const none = (): Spend => ({ agent: 0, judge: 0, pending: 0, held: 0 });
const add = (a: Spend, b: Spend): Spend => ({ agent: a.agent + b.agent, judge: a.judge + b.judge, pending: a.pending + b.pending, held: a.held + b.held });
// Each file's sum is kept until the file changes, so a check before every episode does not read the whole folder again.
const seen = new Map<string, { stamp: string; sum: Spend }>();
function fileSpend(file: string, from: string): Spend {
  const st = fs.statSync(file), stamp = `${st.mtimeMs}|${st.size}|${from}`, had = seen.get(file);
  if (had?.stamp === stamp) return had.sum;
  const sum = none(), start = from ? Date.parse(from) : -Infinity;
  for (const line of fs.readFileSync(file, "utf8").split("\n")) {
    if (!line) continue;
    const r = JSON.parse(line);
    // A row with no time (a second judge's rows before this version), or one that cannot be read, counts.
    if (r.at !== undefined && Date.parse(r.at) < start) continue;
    if (path.basename(file) === "runs.jsonl") {
      sum.agent += r.costUsdTiered ?? r.costUsd ?? 0;
      sum.judge += r.grade?.judgeUsd ?? 0;
      if (r.grade?.pending && !r.harnessError) { sum.pending++; sum.held += judgeUsd(r.grade.judge); }
    } else if (typeof r.usd === "number" && r.judge) sum.judge += r.usd;
  }
  seen.set(file, { stamp, sum });
  return sum;
}

// Everything recorded under `root` (results/<run>) from `from` on.
export function spent(root: string, from = ""): Spend {
  if (!fs.existsSync(root)) return none();
  const files = fs.readdirSync(root, { withFileTypes: true }).flatMap((d) =>
    d.isDirectory() ? [path.join(root, d.name, "runs.jsonl")] : d.name.endsWith(".jsonl") ? [path.join(root, d.name)] : []).filter((f) => fs.existsSync(f));
  return files.map((f) => fileSpend(f, from)).reduce(add, none());
}
export const total = (s: Spend) => s.agent + s.judge + s.held;
export const describe = (s: Spend) =>
  `$${total(s).toFixed(2)} (agent $${s.agent.toFixed(2)}, judges $${s.judge.toFixed(2)}${s.held > 0 ? `, and $${s.held.toFixed(2)} held for ${s.pending} answers not yet graded` : ""})`;

// For a judge script: stops it (exit code 3) when what the folder has cost plus `next` dollars would pass the cap.
// `release` is what the folder already holds for the answers this grading covers, so they are not counted twice.
export function guard(root: string, next: number, what: string, release = 0) {
  const cap = budget(), s = spent(root, since());
  if (total(s) - release + next <= cap) return;
  const needs = Math.ceil((total(s) - release + next) * 100 - 1e-6) / 100;
  console.log(`STOPPED: budget: ${root} has cost ${describe(s)}, and ${what} would add about $${next.toFixed(2)}${release > 0 ? ` ($${release.toFixed(2)} of it already held)` : ""}, past the $${cap} limit (BUDGET_USD=${needs.toFixed(2)} would cover it)`);
  process.exit(3);
}
