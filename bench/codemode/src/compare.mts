// Compares two setups episode by episode, for one hill-climb round. Episodes pair on
// (suite, model, task, run); intervals come from resampling whole (suite, task) clusters.
//
//   node src/compare.mts --a PH --b PS --json results/hillclimb/r1/compare.json \
//     results/hillclimb/r1/runs.jsonl results/hillclimb/r1/runs-hard.jsonl

import fs from "node:fs";
import { parseArgs } from "node:util";
import type { RunRecord } from "./run.mts";

const { values: opt, positionals: files } = parseArgs({ allowPositionals: true, options: {
  a: { type: "string" }, b: { type: "string" }, json: { type: "string", default: "" }, draws: { type: "string", default: "2000" },
} });

const records: RunRecord[] = files.flatMap(f => fs.readFileSync(f, "utf8").split("\n").filter(Boolean).map(l => JSON.parse(l)));
const key = (r: RunRecord) => `${r.suite}|${r.model}|${r.task}|${r.rep}`;
const bySetup = (s: string) => new Map(records.filter(r => r.setup === s).map(r => [key(r), r]));
const [A, B] = [bySetup(opt.a!), bySetup(opt.b!)];
const pairs = [...A.keys()].filter(k => B.has(k)).map(k => ({ cluster: k.split("|").filter((_, i) => i !== 1 && i !== 3).join("|"), a: A.get(k)!, b: B.get(k)! }));
const clusters = [...new Set(pairs.map(p => p.cluster))];
console.log(`${opt.a} → ${opt.b}: ${pairs.length} pairs in ${clusters.length} (suite, task) clusters; unpaired ${A.size - pairs.length} and ${B.size - pairs.length}`);

const invalid = (r: RunRecord) => r.invalidArgs + r.unknownTool + (r.clientRefusals ?? 0);
type Pair = (typeof pairs)[number];
const sum = (ps: Pair[], f: (r: RunRecord) => number, side: "a" | "b") => ps.reduce((n, p) => n + f(p[side]), 0);
// Each measure is a statistic of a set of pairs: a difference of means, or a ratio of totals minus one.
const difference = (f: (r: RunRecord) => number) => (ps: Pair[]) => (sum(ps, f, "b") - sum(ps, f, "a")) / ps.length;
const ratio = (num: (r: RunRecord) => number, den: (r: RunRecord) => number = () => 1) => (ps: Pair[]) =>
  (sum(ps, num, "b") / sum(ps, den, "b")) / (sum(ps, num, "a") / sum(ps, den, "a")) - 1;
const MEASURES: [string, (ps: Pair[]) => number, "difference" | "ratio"][] = [
  ["Turns / ep", difference(r => r.turns), "difference"],
  ["Invalid calls / ep", difference(invalid), "difference"],
  ["Cache-read tokens / turn", ratio(r => r.cacheReadTokens, r => r.turns), "ratio"],
  ["Cost / turn", ratio(r => r.costUsd, r => r.turns), "ratio"],
  ["Cost / ep", ratio(r => r.costUsd), "ratio"],
  ["Output tokens / ep", ratio(r => r.outputTokens), "ratio"],
  ["Seconds / ep", ratio(r => r.seconds), "ratio"],
];

let seed = 1;
const random = () => { seed = (seed + 0x6d2b79f5) | 0; let t = Math.imul(seed ^ (seed >>> 15), 1 | seed); t ^= t + Math.imul(t ^ (t >>> 7), 61 | t); return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
const byCluster = new Map(clusters.map(c => [c, pairs.filter(p => p.cluster === c)]));
const draws = Array.from({ length: Number(opt.draws) }, () => clusters.flatMap(() => byCluster.get(clusters[Math.floor(random() * clusters.length)])!));
const quantile = (xs: number[], q: number) => { const s = [...xs].sort((x, y) => x - y); return s[Math.min(s.length - 1, Math.floor(q * s.length))]; };

const results = MEASURES.map(([name, stat, kind]) => {
  const boot = draws.map(stat);
  return { name, kind, estimate: stat(pairs), lo: quantile(boot, 0.025), hi: quantile(boot, 0.975) };
});
const show = (x: number, kind: string) => kind === "ratio" ? `${x >= 0 ? "+" : ""}${(100 * x).toFixed(1)}%` : `${x >= 0 ? "+" : ""}${x.toFixed(3)}`;
for (const r of results) console.log(`${r.name.padEnd(26)} ${show(r.estimate, r.kind).padStart(8)}  [${show(r.lo, r.kind)}, ${show(r.hi, r.kind)}]`);

// Pass/fail: an exact two-sided McNemar test on the discordant pairs.
const onlyA = pairs.filter(p => p.a.pass && !p.b.pass).length, onlyB = pairs.filter(p => !p.a.pass && p.b.pass).length;
const n = onlyA + onlyB, k = Math.min(onlyA, onlyB);
let tail = 0; for (let i = 0; i <= k; i++) { let c = 1; for (let j = 0; j < i; j++) c = c * (n - j) / (j + 1); tail += c / 2 ** n; }
const mcnemar = { passedA: pairs.filter(p => p.a.pass).length, passedB: pairs.filter(p => p.b.pass).length, onlyA, onlyB, p: Math.min(1, 2 * tail) };
console.log(`Passed: ${opt.a} ${mcnemar.passedA}, ${opt.b} ${mcnemar.passedB} of ${pairs.length}; only ${opt.a} ${onlyA}, only ${opt.b} ${onlyB}, McNemar p = ${mcnemar.p.toFixed(3)}`);

// Cost per turn by model, as point estimates.
const models = [...new Set(pairs.map(p => p.a.model))];
const perModel = Object.fromEntries(models.map(m => [m, ratio(r => r.costUsd, r => r.turns)(pairs.filter(p => p.a.model === m))]));
console.log("Cost / turn by model:", Object.entries(perModel).map(([m, x]) => `${m.replace("claude-", "")} ${show(x, "ratio")}`).join(", "));
const spend = records.reduce((n, r) => n + r.costUsd, 0);
console.log(`Spend in these files: $${spend.toFixed(2)}`);

if (opt.json) fs.writeFileSync(opt.json, JSON.stringify({ a: opt.a, b: opt.b, pairs: pairs.length, clusters: clusters.length, results, mcnemar, perModel, spend }, null, 1) + "\n");
