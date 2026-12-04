// Summarises results/mutants.json (and results/runs.jsonl, once model runs
// exist) into results/summary.json and prints markdown tables.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import type { MutantResult, Family } from "./mutate.mts";
import type { RunRecord } from "./run.mts";

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const res = (f: string) => path.join(root, "results", f);
const FAMILY_LABEL: Record<Family, string> = {
  tool_name: "Hallucinated tool name", arg_name: "Argument key in wrong case", arg_type: "Number sent as string",
  enum_value: "Enum value in wrong case", result_field: "Misread result field", control_date: "Control: wrong date", control_sign: "Control: wrong amount or sign",
};

// ---- mutation study ---------------------------------------------------------------
type Cls = "caught_by_checker" | "rejected_by_server" | "crashed" | "silent_wrong" | "latent" | "benign";
const mutants: MutantResult[] = JSON.parse(fs.readFileSync(res("mutants.json"), "utf8"));
const pairs = new Map<string, { u: MutantResult; c: MutantResult }>();
for (const m of mutants) { const k = `${m.task}|${m.site}`; const p = pairs.get(k) ?? ({} as { u: MutantResult; c: MutantResult }); if (m.checked) p.c = m; else p.u = m; pairs.set(k, p); }
// An unchecked mutant whose run happened to come out right, but which the checker
// rejects, is a latent bug unless it only touched a type annotation.
const classify = (p: { u: MutantResult; c: MutantResult }, checked: boolean): Cls => {
  const m = checked ? p.c : p.u;
  if (!checked && m.outcome === "benign" && p.c.outcome === "caught_by_checker" && m.site.includes("nextCursor")) return "latent";
  return m.outcome;
};
const families = Object.keys(FAMILY_LABEL) as Family[];
const classes: Cls[] = ["caught_by_checker", "rejected_by_server", "crashed", "silent_wrong", "latent", "benign"];
const byFamily = families.map(f => {
  const ps = [...pairs.values()].filter(p => p.u.family === f);
  const count = (checked: boolean) => Object.fromEntries(classes.map(c => [c, ps.filter(p => classify(p, checked) === c).length]));
  return { family: f, label: FAMILY_LABEL[f], n: ps.length, unchecked: count(false), checked: count(true) };
});
const typeFamilies = byFamily.filter(f => !f.family.startsWith("control"));
const sum = (k: "unchecked" | "checked", c: Cls) => typeFamilies.reduce((s, f) => s + (f[k] as Record<string, number>)[c], 0);
const nType = typeFamilies.reduce((s, f) => s + f.n, 0);
const typePairs = [...pairs.values()].filter(p => !p.u.family.startsWith("control"));
const realBugs = typePairs.filter(p => classify(p, false) !== "benign");
const falsePositives = typePairs.filter(p => p.u.outcome === "benign" && p.c.outcome === "caught_by_checker" && classify(p, false) === "benign");
const mutation = {
  mutants: pairs.size, typeMutants: nType, controlMutants: pairs.size - nType,
  realBugs: realBugs.length,
  caughtBeforeRun: realBugs.filter(p => p.c.outcome === "caught_by_checker").length,
  uncheckedSilentWrong: sum("unchecked", "silent_wrong"), uncheckedLatent: sum("unchecked", "latent"),
  uncheckedRejectedByServer: sum("unchecked", "rejected_by_server"), uncheckedCrashed: sum("unchecked", "crashed"),
  uncheckedBadServerCalls: typePairs.reduce((s, p) => s + (["rejected_by_server"].includes(p.u.outcome) ? 1 : 0), 0),
  uncheckedPartialWrites: typePairs.filter(p => p.u.writesBeforeFailure > 0).length,
  checkedPartialWrites: typePairs.filter(p => p.c.writesBeforeFailure > 0).length,
  falsePositives: falsePositives.map(p => ({ task: p.u.task, site: p.u.site })),
  checkerMissed: typePairs.filter(p => p.c.outcome !== "caught_by_checker" && classify(p, false) !== "benign").map(p => ({ task: p.u.task, site: p.u.site, outcome: p.c.outcome })),
  controlsCaught: [...pairs.values()].filter(p => p.u.family.startsWith("control") && p.c.outcome === "caught_by_checker").length,
  byFamily,
  examples: {
    silent: typePairs.filter(p => classify(p, false) === "silent_wrong").slice(0, 6).map(p => ({ task: p.u.task, site: p.u.site })),
    latent: typePairs.filter(p => classify(p, false) === "latent").slice(0, 3).map(p => ({ task: p.u.task, site: p.u.site })),
  },
};

console.log(`## Error interception (${mutation.mutants} mutants, ${mutation.typeMutants} type-level, ${mutation.controlMutants} controls)\n`);
console.log("| Mistake | n | Unchecked: rejected by server | crashed | silent wrong | latent | Checked: caught before run |");
console.log("|---|---|---|---|---|---|---|");
for (const f of byFamily) console.log(`| ${f.label} | ${f.n} | ${f.unchecked.rejected_by_server} | ${f.unchecked.crashed} | ${f.unchecked.silent_wrong} | ${f.unchecked.latent} | ${f.checked.caught_by_checker} |`);
console.log(`\nReal bugs among type-level mutants: ${mutation.realBugs}; caught before running: ${mutation.caughtBeforeRun}. False positives: ${mutation.falsePositives.length}. Missed: ${mutation.checkerMissed.length}.`);

// ---- model runs (if any) ------------------------------------------------------------
let runs: unknown = null;
if (fs.existsSync(res("runs.jsonl"))) {
  const rs: RunRecord[] = fs.readFileSync(res("runs.jsonl"), "utf8").split("\n").filter(Boolean).map(l => JSON.parse(l)).filter((r: RunRecord) => r.stop !== "harness_error");
  const wilson = (k: number, n: number) => { if (!n) return [0, 0]; const z = 1.96, p = k / n, d = 1 + z * z / n, c = p + z * z / (2 * n), w = z * Math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)); return [(c - w) / d, (c + w) / d]; };
  const mean = (xs: number[]) => xs.reduce((a, b) => a + b, 0) / Math.max(1, xs.length);
  const models = [...new Set(rs.map(r => r.model))], setups = ["A", "B", "C", "D"].filter(s => rs.some(r => r.setup === s));
  const cells = models.flatMap(m => setups.map(s => {
    const xs = rs.filter(r => r.model === m && r.setup === s); const k = xs.filter(r => r.pass).length;
    return { model: m, setup: s, n: xs.length, pass: k / Math.max(1, xs.length), ci: wilson(k, xs.length),
      byCategory: Object.fromEntries(["lookup", "aggregate", "mutate", "workflow"].map(c => { const ys = xs.filter(r => r.category === c); return [c, ys.filter(r => r.pass).length / Math.max(1, ys.length)]; })),
      invalidArgs: mean(xs.map(r => r.invalidArgs + r.unknownTool)), badMutating: mean(xs.map(r => r.badMutatingCalls)), typeErrorRuns: mean(xs.map(r => r.typeErrorRuns)),
      runtimeErrors: mean(xs.map(r => r.runtimeErrors)), turns: mean(xs.map(r => r.turns)), cost: mean(xs.map(r => r.costUsd)), seconds: mean(xs.map(r => r.seconds)),
      tokens: mean(xs.map(r => r.inputTokens + r.cacheReadTokens + r.cacheWriteTokens + r.outputTokens)) };
  }));
  // Paired comparison on (task, rep): McNemar's exact test.
  const mcnemar = (m: string, a: string, b: string) => {
    const key = (r: RunRecord) => `${r.task}|${r.rep}`;
    const A = new Map(rs.filter(r => r.model === m && r.setup === a).map(r => [key(r), r.pass]));
    let onlyA = 0, onlyB = 0;
    for (const r of rs.filter(r => r.model === m && r.setup === b)) { const x = A.get(key(r)); if (x === undefined) continue; if (x && !r.pass) onlyA++; if (!x && r.pass) onlyB++; }
    const n = onlyA + onlyB, k = Math.min(onlyA, onlyB);
    let p = 0; for (let i = 0; i <= k; i++) { let c = 1; for (let j = 0; j < i; j++) c = c * (n - j) / (j + 1); p += c / 2 ** n; }
    return { model: m, a, b, onlyA, onlyB, p: Math.min(1, 2 * p) };
  };
  const comparisons = models.flatMap(m => [["A", "B"], ["B", "C"], ["C", "D"], ["A", "D"]].filter(([a, b]) => setups.includes(a) && setups.includes(b)).map(([a, b]) => mcnemar(m, a, b)));
  runs = { episodes: rs.length, cells, comparisons };
  console.log(`\n## Model runs (${rs.length} episodes)\n\n| Model | Setup | Pass | 95% CI | Bad calls | Type-rejected runs | Turns | $/task |\n|---|---|---|---|---|---|---|---|`);
  for (const c of cells) console.log(`| ${c.model} | ${c.setup} | ${(c.pass * 100).toFixed(0)}% | ${(c.ci[0] * 100).toFixed(0)}–${(c.ci[1] * 100).toFixed(0)}% | ${c.invalidArgs.toFixed(2)} | ${c.typeErrorRuns.toFixed(2)} | ${c.turns.toFixed(1)} | ${c.cost.toFixed(4)} |`);
  for (const c of comparisons) console.log(`${c.model} ${c.a} vs ${c.b}: only ${c.a} passed ${c.onlyA}, only ${c.b} passed ${c.onlyB}, McNemar p=${c.p.toFixed(3)}`);
}

fs.writeFileSync(res("summary.json"), JSON.stringify({ generatedAt: new Date().toISOString(), mutation, runs }, null, 1));
