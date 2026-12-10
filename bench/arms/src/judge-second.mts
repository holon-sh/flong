// The main run's second judge (pilots/pilot9-plan.md): a random share of MCP-Atlas answers, the same
// number from each arm, graded again by a second model with the same prompt and schema. Reports
// pass/fail agreement, Cohen's kappa, and whether flong against raw JSON keeps its direction.
//
//   node src/judge-second.mts --runs results/pilot-v9/atlas-all/runs.jsonl,results/pilot-v9/atlas/runs.jsonl \
//     [--share 0.2] [--seed 9] [--judge claude-opus-5-5] [--out results/pilot-v9/judge-second.jsonl]
//     [--then-all] [--cap 22] [--resume-batch <id>[,<id>...]]
//
// Rows already in --out are kept, so a stopped run resumes. A row is written only when the judge
// graded every claim. Requests go through the batch APIs, at half the price. A judge named gemini-* goes to
// the Gemini API (src/judge-gemini.mts, key in GEMINI_API_KEY). --cap is this run's spend limit, by estimate, for
// either kind of judge. With --then-all, every other answer is graded after the sample, so a spend limit cuts the
// extra answers, never the sample.
// --resume-batch collects batches an interrupted run already sent, with the same runs, seed and options, instead of
// sending them again: one Anthropic batch id, or the Gemini batch names in the order the earlier run logged them.
// --out is a file in the results folder of --runs (judge-second.jsonl there by default), where src/spend.mts counts
// its rows. With BUDGET_USD set, nothing is sent when that folder's cost plus this grading would pass the cap, at
// what pilot 11 paid the judge for an answer (judgeUsd in src/spend.mts: an Opus judge costs twice a Sonnet one).

import fs from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";
import { guard, judgeUsd } from "./spend.mts";
import adapter, { batchJudge, judgeCost } from "./bench-atlas.mts";
import { batchGeminiJudge, geminiCost } from "./judge-gemini.mts";

const { values: opt } = parseArgs({ options: {
  runs: { type: "string" }, share: { type: "string", default: "0.2" }, seed: { type: "string", default: "9" },
  judge: { type: "string", default: "claude-opus-5-5" }, out: { type: "string" },
  "then-all": { type: "boolean", default: false }, cap: { type: "string", default: "Infinity" }, "resume-batch": { type: "string", default: "" },
  // --allow-pending grades records the first judge has not graded yet, so both judges can run at once; agreement is
  // then left to analysis/judge_sensitivity.py, after the first judge's grades are in.
  "allow-pending": { type: "boolean", default: false },
} });
// The results folder the runs are in is the one whose cap this grading counts against, and --out must be in it:
// checked against the folder of an --out somewhere else, a grading passed a cap its own study had already reached.
const roots = [...new Set(opt.runs!.split(",").map((f) => path.resolve(path.dirname(f), "..")))];
if (process.env.BUDGET_USD !== undefined && roots.length > 1) throw new Error(`--runs names records in ${roots.length} results folders (${roots.join(", ")}): with BUDGET_USD set, grade one folder at a time`);
opt.out ??= path.join(roots[0], "judge-second.jsonl");
if (!roots.includes(path.dirname(path.resolve(opt.out)))) throw new Error(`--out ${opt.out} is not a file in ${roots.join(" or ")}, the results folder of --runs: what a second judge costs is counted only there`);
const cap = Number(opt.cap);
if (!(cap > 0)) throw new Error(`--cap is ${JSON.stringify(opt.cap)}, not a number of dollars above 0`);

// mulberry32: a small seeded generator, so the sample is the same on every run.
let s = Number(opt.seed) >>> 0;
const rand = () => { s = (s + 0x6d2b79f5) >>> 0; let t = s; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
const shuffle = <T,>(xs: T[]) => { for (let i = xs.length - 1; i > 0; i--) { const j = Math.floor(rand() * (i + 1)); [xs[i], xs[j]] = [xs[j], xs[i]]; } return xs; };

const key = (r: any) => `${r.bench}|${r.model}|${r.task}|${r.rep}|${r.arm}`;
const sample: any[] = [], everyone: any[] = [];
for (const file of opt.runs!.split(",")) {
  const latest = new Map<string, any>();
  for (const line of fs.readFileSync(file, "utf8").split("\n").filter(Boolean)) {
    const r = JSON.parse(line);
    if (!r.harnessError) latest.set(key(r), r);
  }
  if (!opt["allow-pending"] && [...latest.values()].some((r) => r.grade?.pending)) throw new Error(`${file}: some records are still ungraded; run src/judge-batch.mts first`);
  everyone.push(...[...latest.values()].sort((a, b) => key(a).localeCompare(key(b))));
  // Per set and model: the same number from each arm, the share of the smallest arm's answers.
  const groups = new Map<string, any[]>();
  for (const r of [...latest.values()].sort((a, b) => key(a).localeCompare(key(b)))) {
    const g = `${r.model}|${r.arm}`;
    groups.set(g, [...(groups.get(g) ?? []), r]);
  }
  for (const model of new Set([...latest.values()].map((r) => r.model))) {
    const arms = [...groups.keys()].filter((g) => g.startsWith(model + "|")).sort();
    const n = Math.round(Number(opt.share) * Math.min(...arms.map((g) => groups.get(g)!.length)));
    for (const g of arms) sample.push(...shuffle([...groups.get(g)!]).slice(0, n));
  }
}

const inSample = new Set(sample.map(key));
const queue = opt["then-all"] ? [...sample, ...everyone.filter((r) => !inSample.has(key(r)))] : sample;
const done = new Map<string, any>(fs.existsSync(opt.out!) ? fs.readFileSync(opt.out!, "utf8").split("\n").filter(Boolean).map((l) => { const r = JSON.parse(l); return [r.key, r]; }) : []);
const tasks = new Map((await adapter.tasks([...new Set(queue.map((r) => r.task))])).map((t: any) => [t.id, t]));
// Graded in batches (half price); an answer whose claims could not all be graded is left for a resume.
const same = queue.find((r) => r.grade?.judge === opt.judge);
if (same) throw new Error(`--judge ${opt.judge} is the judge that graded ${key(same)} in the first place: name another model as the second judge`);
const gemini = opt.judge!.startsWith("gemini"), each = judgeUsd(opt.judge);
// A Claude judge's batch is sent whole, so --cap cuts the queue before it is sent (the sample comes first in it);
// the Gemini judge checks --cap itself, batch by batch.
let todo = queue.filter((r) => !done.has(key(r)));
if (!gemini && todo.length * each > cap) {
  console.log(`spend cap $${cap}: ${todo.length - Math.floor(cap / each)} of ${todo.length} answers left ungraded, at about $${each} an answer`);
  todo = todo.slice(0, Math.floor(cap / each));
}
const items = todo.map((r) => ({ claims: (tasks.get(r.task) as any).claims, response: r.lastText ?? r.finalText ?? "" }));
if (todo.length && !opt["resume-batch"]) guard(path.dirname(path.resolve(opt.out!)), Math.min(todo.length * each, cap), `a second grade for ${todo.length} answers by ${opt.judge}`);
const graded = !todo.length ? [] : gemini ? await batchGeminiJudge(items, { model: opt.judge, capUsd: cap, resume: opt["resume-batch"] ? opt["resume-batch"].split(",") : [] }) : await batchJudge(items, opt.judge, console.log, opt["resume-batch"] || undefined);
let failed = 0;
for (const [i, r] of todo.entries()) {
  const g = graded[i];
  if (!g) { failed++; continue; }
  const row = { key: key(r), bench: r.bench, model: r.model, task: r.task, rep: r.rep, arm: r.arm, first: r.score, firstPass: r.pass, second: g.coverage, secondPass: g.coverage >= 0.75, judge: opt.judge, usd: g.usd, at: new Date().toISOString(), batch: true, inSample: inSample.has(key(r)), perClaim: g.perClaim };
  fs.appendFileSync(opt.out!, JSON.stringify(row) + "\n");
  done.set(row.key, row);
}

const rows = sample.map((r) => done.get(key(r))).filter(Boolean);
const agree = rows.filter((r) => r.firstPass === r.secondPass).length;
const p1 = rows.filter((r) => r.firstPass).length / rows.length, p2 = rows.filter((r) => r.secondPass).length / rows.length;
const pe = p1 * p2 + (1 - p1) * (1 - p2), po = agree / rows.length;
console.log(`graded ${rows.length} of ${sample.length} sampled answers${failed ? `; ${failed} left for a resume after judge errors` : ""}`);
console.log(`pass/fail agreement ${agree}/${rows.length} (${(100 * po).toFixed(1)}%), Cohen's kappa ${((po - pe) / (1 - pe)).toFixed(3)}`);
for (const g of new Set(rows.map((r) => `${r.bench}|${r.model}`))) {
  const rate = (arm: string, f: string) => { const xs = rows.filter((r) => `${r.bench}|${r.model}` === g && r.arm === arm); return xs.filter((r) => r[f]).length / xs.length; };
  const arms = [...new Set(rows.filter((r) => `${r.bench}|${r.model}` === g).map((r) => r.arm as string))].sort();
  const line = arms.map((a) => `${a} ${rate(a, "firstPass").toFixed(2)}/${rate(a, "secondPass").toFixed(2)}`).join(", ");
  // flong's client against raw JSON, for each flong build in the run (flong-full is the 2x2's full-docs arm, not a build).
  const typed = arms.filter((a) => a.startsWith("flong") && a !== "flong-full" && arms.includes("raw"));
  const same = typed.map((a) => {
    const d1 = Math.sign(rate(a, "firstPass") - rate("raw", "firstPass")), d2 = Math.sign(rate(a, "secondPass") - rate("raw", "secondPass"));
    return `${a} vs raw ${d1 === d2 ? "same direction" : "changes direction"}`;
  });
  console.log(`${g}: pass rate, first/second judge: ${line}${same.length ? `; ${same.join(", ")}` : ""}`);
}
const extra = everyone.filter((r) => !inSample.has(key(r)) && done.has(key(r))).length;
if (opt["then-all"]) console.log(`also graded ${extra} of ${everyone.length - sample.length} answers outside the sample`);
console.log(`second-judge spend this run: $${(judgeCost.usd + geminiCost.usd).toFixed(2)}`);
