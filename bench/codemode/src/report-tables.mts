// Writes the report's appendix tables from results/, below the marker line in
// REPORT.md, so every number in the appendix comes from the data.
//
//   node src/analyze.mts && node src/report-tables.mts

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const S = JSON.parse(fs.readFileSync(path.join(root, "results/summary.json"), "utf8"));
const load = (f: string) => fs.readFileSync(path.join(root, "results", f), "utf8").split("\n").filter(Boolean).map(l => JSON.parse(l));
const RUNS: Record<string, any[]> = { standard: load("runs.jsonl"), hard: load("runs-hard.jsonl") };
const API: Record<string, string> = { standard: "Conventional", hard: "Unfamiliar" };
const MODEL: Record<string, string> = { "claude-haiku-5-5": "Haiku 5.5", "claude-sonnet-5-5": "Sonnet 5.5", "claude-opus-5-5": "Opus 5.5", all: "All" };
const SETUPS = ["A", "B", "C", "D", "E", "F", "H", "I", "PB", "PC", "PH", "PI"];

const f2 = (x: number) => x.toFixed(2), f3 = (x: number) => x.toFixed(3), pct = (x: number) => `${(x * 100).toFixed(1)}%`;
const k = (x: number) => `${(x / 1000).toFixed(1)}k`, usd = (x: number) => `$${x.toFixed(4)}`;
const table = (head: string[], rows: (string | number)[][], right = new Set<number>()) =>
  [`| ${head.join(" | ")} |`, `|${head.map((_, i) => right.has(i) ? "---:" : "---").join("|")}|`, ...rows.map(r => `| ${r.join(" | ")} |`)].join("\n");
const range = (n: number, from = 1) => new Set(Array.from({ length: n }, (_, i) => i + from));
const out: string[] = [];

// A. Main results per setup and API.
out.push("### A. Results per setup (all three models pooled)\n");
out.push("Invalid calls carry a 95% interval from resampling tasks. pass^3 is the share of (model, task) pairs whose three runs all passed. Tokens are means per episode: uncached input, cache reads, cache writes, output.\n");
for (const suite of ["standard", "hard"]) {
  out.push(`**${API[suite]} API** (198 episodes per setup)\n`);
  const rows = SETUPS.map(s => {
    const c = S.runs[suite].pooled.find((x: any) => x.setup === s);
    const xs = RUNS[suite].filter(r => r.setup === s);
    const inv = (r: any) => r.invalidArgs + r.unknownTool + (r.clientRefusals ?? 0);
    const byTask = new Map<string, number[]>(); for (const r of xs) byTask.set(r.task, [...(byTask.get(r.task) ?? []), inv(r)]);
    const groups = [...byTask.values()], m = groups.flat().reduce((a, b) => a + b, 0) / xs.length;
    let seed = 99; const rand = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648;
    const boots: number[] = []; for (let i = 0; i < 2000; i++) { let t = 0, n = 0; for (const _ of groups) { const g = groups[Math.floor(rand() * groups.length)]; t += g.reduce((a, b) => a + b, 0); n += g.length; } boots.push(t / n); }
    boots.sort((a, b) => a - b);
    return [s, `${c.passed}/${c.n}`, pct(c.passAll), `${f2(m)} [${f2(boots[50])}, ${f2(boots[1949])}]`, f3(c.serverRejections), f3(c.clientRefusals), f2(c.typeRejections),
      f2(c.turns), Math.round(c.inputTokens), k(c.cacheReadTokens), k(c.cacheWriteTokens), k(c.outputTokens), usd(c.cost), c.seconds.toFixed(1)];
  });
  out.push(table(["Setup", "Passed", "pass^3", "Invalid calls / ep [95%]", "Server rejections / ep", "Client refusals / ep", "Programs sent back / ep", "Turns", "Input", "Cache read", "Cache write", "Output", "Cost / ep", "Seconds / ep"], rows, range(13, 1)) + "\n");
}

// B. Per model.
out.push("### B. Results per model, setup and API\n");
const modelRows: (string | number)[][] = [];
for (const suite of ["standard", "hard"]) for (const c of S.runs[suite].cells)
  modelRows.push([API[suite], MODEL[c.model], c.setup, `${c.passed}/${c.n}`, f2(c.badCalls), f2(c.typeRejections), pct(c.episodesWithEscape), f2(c.turns), k(c.tokens), usd(c.cost), c.seconds.toFixed(1)]);
out.push(table(["API", "Model", "Setup", "Passed", "Invalid calls / ep", "Programs sent back / ep", "Episodes with a type escape", "Turns", "Tokens", "Cost / ep", "Seconds / ep"], modelRows, range(8, 3)) + "\n");

// C. Paired comparisons.
out.push("### C. Paired comparisons\n");
out.push("Each comparison pairs the same model, task and run (198 pairs per API). Changes are b − a. \"Episode\" intervals resample pairs; \"task\" intervals resample whole tasks, which is the honest interval when episodes of a task are correlated. Clustered SE follows Miller (2024), eq. 8. MDE is the minimum detectable effect at α = 0.05 and 80% power (2.80 × clustered SE). McNemar counts the pairs where only one setup passed.\n");
const diffRows: (string | number)[][] = [];
for (const suite of ["standard", "hard"]) for (const d of S.runs[suite].diffs) {
  const mc = S.runs[suite].comparisons.find((x: any) => x.model === "all").list.find((x: any) => x.a === d.a && x.b === d.b);
  for (const [metric, label, fmt] of [["badCalls", "Invalid calls / ep", f3], ["turns", "Turns", f2], ["tokens", "Tokens", (x: number) => k(x)], ["cost", "Cost / ep", (x: number) => `$${x.toFixed(5)}`]] as const) {
    const x = d[metric];
    diffRows.push([API[suite], `${d.b} − ${d.a}`, label, fmt(x.meanA), fmt(x.meanB), fmt(x.mean), `[${fmt(x.lo)}, ${fmt(x.hi)}]`, `[${fmt(x.clusterLo)}, ${fmt(x.clusterHi)}]`, fmt(x.naiveSe), fmt(x.clusterSe), fmt(2.8 * x.clusterSe), `${x.tasksWithChange}/22`,
      metric === "badCalls" && mc ? `${mc.onlyA}/${mc.onlyB}, p = ${mc.p.toFixed(3)}` : ""]);
  }
}
out.push(table(["API", "Comparison", "Measure", "Mean a", "Mean b", "Change", "95% episode", "95% task", "SE naive", "SE clustered", "MDE", "Tasks changed", "Pass/fail (McNemar)"], diffRows, range(10, 3)) + "\n");

// D. Tasks, and invalid calls per task.
const { TASKS } = await import("./tasks.mts");
out.push("### D. Tasks, and invalid calls per episode by task\n");
out.push(table(["Task", "Category", "Graded on", "Prompt"], TASKS.map((t: any) => [t.id, t.category, t.kind === "answer" ? "final answer" : "final state", t.prompt.replaceAll("|", "\\|")])) + "\n");
for (const suite of ["standard", "hard"]) {
  out.push(`**${API[suite]} API** (9 episodes per cell)\n`);
  const rows = S.runs[suite].invalidByTask.map((t: any) => [t.task, ...SETUPS.map(s => t[s] ? f2(t[s]) : "0")]);
  out.push(table(["Task", ...SETUPS], rows, range(12, 1)) + "\n");
}

// E. Causes of invalid calls.
out.push("### E. Invalid calls by cause (counts over 198 episodes)\n");
const causes = [...new Set(["standard", "hard"].flatMap(s => S.runs[s].badCallReasons.flatMap((b: any) => Object.keys(b.counts))))].sort();
const causeRows: (string | number)[][] = [];
for (const suite of ["standard", "hard"]) for (const b of S.runs[suite].badCallReasons) causeRows.push([API[suite], b.setup, ...causes.map(c => b.counts[c] ?? 0)]);
out.push(table(["API", "Setup", ...causes], causeRows, range(causes.length, 2)) + "\n");

// F. Failures.
out.push("### F. Every failed episode\n");
const failRows: (string | number)[][] = [];
for (const suite of ["standard", "hard"]) for (const r of RUNS[suite].filter(r => !r.pass))
  failRows.push([API[suite], MODEL[r.model], r.setup, r.task, r.rep + 1, r.stop, r.answer ? `answered ${r.answer}, expected ${r.expected}` : `final state differs in: ${r.wrongState.join(", ")}`]);
out.push(table(["API", "Model", "Setup", "Task", "Run", "Stop", "What was wrong"], failRows) + "\n");

// G. Type-checker feedback.
out.push("### G. What the gates sent back\n");
const codes: Record<string, Record<string, number>> = {};
for (const suite of ["standard", "hard"]) for (const r of RUNS[suite]) for (const e of r.typeErrors ?? []) {
  const code = /error TS(\d+)/.exec(e)?.[0].replace("error ", "") ?? /\[([a-z-]+)\]\s*$/.exec(e)?.[1] ?? (/escape: (.*?) is not allowed/.exec(e)?.[1] ? `escape: ${/escape: (.*?) is not allowed/.exec(e)![1]}` : "other");
  (codes[r.setup] ??= {})[code] = (codes[r.setup][code] ?? 0) + 1;
}
const codeRows = Object.entries(codes).flatMap(([setup, cs]) => Object.entries(cs).sort((a, b) => b[1] - a[1]).map(([c, n]) => [setup, c, n]));
out.push("Errors returned by the gate, by setup and error code, both APIs together. Setups D, E, F and I use tsc; PI uses mypy; F, I and PI also reject escape hatches.\n");
out.push(table(["Setup", "Error", "Count"], codeRows, new Set([2])) + "\n");

// H. Error-injection study.
out.push("### H. Error-injection study, by mistake family\n");
for (const suite of ["standard", "hard"]) {
  const m = S.mutation[suite];
  out.push(`**${API[suite]} API**: ${m.mutants} mutants (${m.typeMutants} type-level, ${m.controlMutants} controls); ${m.realBugs} type-level mutants changed the outcome; ${m.caughtBeforeRun} caught before running; partial writes ${m.partialWrites.unchecked} unchecked, ${m.partialWrites.checked} checked; false alarms ${m.falsePositives.length}.\n`);
  const cls = ["rejected_by_server", "crashed", "silent_wrong", "latent", "benign"];
  out.push(table(["Mistake", "Mutants", "Changed the outcome", "Unchecked: rejected", "crashed", "silent", "latent", "no effect", "Checked: caught", "rejected", "crashed", "silent", "latent", "no effect"],
    m.byFamily.map((f: any) => [f.label, f.n, f.realBugs, ...cls.map(c => f.unchecked[c]), f.checked.caught_by_checker, ...cls.map(c => f.checked[c])]), range(13, 1)) + "\n");
  if (m.missed.length) out.push("Missed by the checker: " + m.missed.map((x: any) => `${x.task} (${x.site}; ${x.unchecked})`).join("; ") + ".\n");
  if (m.falsePositives.length) out.push("False alarms: " + m.falsePositives.map((x: any) => `${x.task} (${x.site})`).join("; ") + ".\n");
}

// I. Withdrawn runs.
out.push("### I. Withdrawn runs\n");
const bug = load("runs-prompt-bug.jsonl");
const bugRows: (string | number)[][] = [];
for (const suite of ["standard", "hard"]) for (const s of ["C", "D", "E", "F", "G"]) {
  const xs = bug.filter(r => (r.suite ?? "standard") === suite && r.setup === s); if (!xs.length) continue;
  const inv = xs.reduce((t, r) => t + r.invalidArgs + r.unknownTool, 0) / xs.length;
  bugRows.push([API[suite], s, xs.length, `${xs.filter(r => r.pass).length}/${xs.length}`, f2(inv), usd(xs.reduce((t, r) => t + r.costUsd, 0) / xs.length)]);
}
out.push("Records in results/runs-prompt-bug.jsonl, kept for transparency. In all but the first conventional-API run of C and D, the prompt showed `[object Object]` in place of the declarations. None of these numbers are used in the report's findings.\n");
out.push(table(["API", "Setup", "Episodes", "Passed", "Invalid calls / ep", "Cost / ep"], bugRows, range(4, 2)) + "\n");

const reportPath = path.join(root, "REPORT.md"), marker = "<!-- Appendix tables: generated by src/report-tables.mts; do not edit below. -->";
const report = fs.readFileSync(reportPath, "utf8");
const head = report.includes(marker) ? report.slice(0, report.indexOf(marker)) : report + "\n";
fs.writeFileSync(reportPath, `${head}${marker}\n\n${out.join("\n")}`);
console.log(`wrote ${out.length} appendix blocks`);
