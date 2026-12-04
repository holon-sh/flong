// Summarises the error study (results/mutants*.json) and the model runs
// (results/runs*.jsonl) for both suites into results/summary.json, and prints
// markdown tables.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import type { MutantResult } from "./mutate.mts";
import type { RunRecord } from "./run.mts";
import { escapes, pythonEscapes, isPython, type SetupId } from "./setups.mts";

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const res = (f: string) => path.join(root, "results", f);
const FAMILY_LABEL: Record<string, string> = {
  tool_name: "Hallucinated tool name", arg_name: "Argument key in the wrong case", arg_type: "Number sent as a string",
  enum_value: "Enum value in the wrong case", result_field: "Misread result field", money_as_number: "Money object used as a number",
  control_date: "Control: wrong date", control_sign: "Control: wrong amount or sign",
};
const PAGINATION = /nextCursor|next_page_token|page_token|pageToken|next_cursor/;

// ---- error study -------------------------------------------------------------------
type Cls = "caught_by_checker" | "rejected_by_server" | "crashed" | "silent_wrong" | "latent" | "benign";
interface Pair { u: MutantResult; c: MutantResult }
// A mutant whose run came out right only because every result fit on one page
// is a latent bug, with or without the checker.
const classify = (m: MutantResult): Cls => m.outcome === "benign" && PAGINATION.test(m.site) ? "latent" : m.outcome;

function mutationSummary(file: string) {
  if (!fs.existsSync(res(file))) return null;
  const rows: MutantResult[] = JSON.parse(fs.readFileSync(res(file), "utf8"));
  const pairs = new Map<string, Pair>();
  for (const m of rows) { const k = `${m.task}|${m.site}`; const p = pairs.get(k) ?? ({} as Pair); if (m.checked) p.c = m; else p.u = m; pairs.set(k, p); }
  const all = [...pairs.values()];
  const typeLevel = all.filter(p => !p.u.family.startsWith("control"));
  const real = typeLevel.filter(p => classify(p.u) !== "benign");
  const classes: Cls[] = ["caught_by_checker", "rejected_by_server", "crashed", "silent_wrong", "latent", "benign"];
  const families = [...new Set(all.map(p => p.u.family))];
  const byFamily = families.map(f => {
    const ps = all.filter(p => p.u.family === f);
    const count = (side: "u" | "c") => Object.fromEntries(classes.map(c => [c, ps.filter(p => classify(p[side]) === c).length]));
    return { family: f, label: FAMILY_LABEL[f] ?? f, control: f.startsWith("control"), n: ps.length, realBugs: ps.filter(p => classify(p.u) !== "benign").length, unchecked: count("u"), checked: count("c") };
  });
  return {
    mutants: all.length, typeMutants: typeLevel.length, controlMutants: all.length - typeLevel.length,
    realBugs: real.length,
    caughtBeforeRun: real.filter(p => p.c.outcome === "caught_by_checker").length,
    unchecked: Object.fromEntries(classes.map(c => [c, real.filter(p => classify(p.u) === c).length])),
    checked: Object.fromEntries(classes.map(c => [c, real.filter(p => classify(p.c) === c).length])),
    partialWrites: { unchecked: typeLevel.filter(p => p.u.writesBeforeFailure > 0).length, checked: typeLevel.filter(p => p.c.writesBeforeFailure > 0).length },
    falsePositives: typeLevel.filter(p => classify(p.u) === "benign" && p.c.outcome === "caught_by_checker").map(p => ({ task: p.u.task, site: p.u.site })),
    missed: real.filter(p => p.c.outcome !== "caught_by_checker").map(p => ({ task: p.u.task, family: p.u.family, site: p.u.site, unchecked: classify(p.u), checked: classify(p.c) })),
    controlsCaught: all.filter(p => p.u.family.startsWith("control") && p.c.outcome === "caught_by_checker").length,
    byFamily,
    rows: all.map((p, i) => ({ id: `m${String(i + 1).padStart(3, "0")}`, task: p.u.task, category: p.u.category, family: p.u.family, family_label: FAMILY_LABEL[p.u.family] ?? p.u.family,
      control: p.u.family.startsWith("control") ? "yes" : "no", mistake: p.u.site, unchecked: classify(p.u), checked: classify(p.c),
      unchecked_writes_before_failure: p.u.writesBeforeFailure, checked_writes_before_failure: p.c.writesBeforeFailure })),
  };
}

// ---- model runs ---------------------------------------------------------------------
const wilson = (k: number, n: number) => { if (!n) return [0, 0]; const z = 1.96, p = k / n, d = 1 + z * z / n, c = p + z * z / (2 * n), w = z * Math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)); return [(c - w) / d, (c + w) / d]; };
const mean = (xs: number[]) => xs.reduce((a, b) => a + b, 0) / Math.max(1, xs.length);
const binomP = (a: number, b: number) => { const n = a + b, k = Math.min(a, b); let p = 0; for (let i = 0; i <= k; i++) { let c = 1; for (let j = 0; j < i; j++) c = c * (n - j) / (j + 1); p += c / 2 ** n; } return Math.min(1, 2 * p); };
const reason = (b: { outcome: string; message?: string }) => {
  if (b.outcome === "unknown_tool") return "unknown tool";
  if (b.outcome === "tool_error") return "refused by a business rule";
  const m = b.message ?? "";
  if (/must be <=|must be >=|must be < |must be > |greater than the maximum|less than the minimum/.test(m)) return "number out of range";
  if (/Additional properties are not allowed/.test(m)) return "unknown argument";
  if (/is a required property/.test(m)) return "missing required argument";
  if (/is not one of/.test(m)) return "enum value";
  if (/is not of type/.test(m)) return "wrong type";
  if (/is not valid under any of the given schemas|is valid under each of/.test(m)) return "union or not-zero rule";
  if (/must match format/.test(m)) return "string format";
  if (/must match pattern/.test(m)) return "string pattern";
  if (/must NOT have additional properties/.test(m)) return "unknown argument";
  if (/must have required property/.test(m)) return "missing required argument";
  if (/must be equal to one of the allowed values|must be equal to constant/.test(m)) return "enum value";
  if (/must be (integer|number|string|boolean|object|array)/.test(m)) return "wrong type";
  if (/must match exactly one schema|must NOT be valid/.test(m)) return "union or not-zero rule";
  if (/must NOT have more than|must NOT have fewer than/.test(m)) return "length limit";
  return "other";
};

// Programs, and programs that switch type checking off, per episode, from the transcripts.
function programStats(suite: string) {
  const dir = res("transcripts"), out = new Map<string, { programs: number; escaping: number }>();
  if (!fs.existsSync(dir)) return out;
  for (const f of fs.readdirSync(dir)) {
    if (!f.startsWith(`${suite}__`)) continue;
    const t = JSON.parse(fs.readFileSync(path.join(dir, f), "utf8"));
    let programs = 0, escaping = 0;
    const setup = f.split("__")[2] as SetupId, detect = isPython(setup) ? pythonEscapes : escapes;
    for (const m of t.messages) if (Array.isArray(m.content)) for (const b of m.content) if (b.type === "tool_use" && typeof b.input?.code === "string") { programs++; if (detect(b.input.code).length) escaping++; }
    out.set(f.replace(/\.json$/, "").split("__").slice(1).join("|"), { programs, escaping });
  }
  return out;
}

function runSummary(file: string, suite: string) {
  const progs = programStats(suite);
  const ps = (r: RunRecord) => progs.get(`${r.model}|${r.setup}|${r.task}|${r.rep}`) ?? { programs: 0, escaping: 0 };
  if (!fs.existsSync(res(file))) return null;
  const rs: RunRecord[] = fs.readFileSync(res(file), "utf8").split("\n").filter(Boolean).map(l => JSON.parse(l)).filter((r: RunRecord) => r.stop !== "harness_error");
  const models = ["claude-haiku-5-5", "claude-sonnet-5-5", "claude-opus-5-5"].filter(m => rs.some(r => r.model === m));
  const setups = ["A", "B", "C", "D", "E", "F", "H", "I", "PB", "PC", "PH", "PI"].filter(s => rs.some(r => r.setup === s));
  // Calls with arguments the schema rules out, whether the client or the server stopped them.
  const invalid = (r: RunRecord) => r.invalidArgs + r.unknownTool + (r.clientRefusals ?? 0);
  const errorsOf = (r: RunRecord) => invalid(r) + r.toolErrors + r.runtimeErrors + r.typeErrorRuns + r.syntaxErrors + r.timeouts;
  const cell = (xs: RunRecord[]) => {
    const k = xs.filter(r => r.pass).length;
    return { n: xs.length, passed: k, pass: k / Math.max(1, xs.length), ci: wilson(k, xs.length),
      byCategory: Object.fromEntries(["lookup", "aggregate", "mutate", "workflow"].map(c => { const ys = xs.filter(r => r.category === c); return [c, ys.filter(r => r.pass).length / Math.max(1, ys.length)]; })),
      badCalls: mean(xs.map(invalid)), episodesWithBadCalls: xs.filter(r => invalid(r) > 0).length / Math.max(1, xs.length),
      serverRejections: mean(xs.map(r => r.invalidArgs + r.unknownTool)), clientRefusals: mean(xs.map(r => r.clientRefusals ?? 0)),
      badWrites: mean(xs.map(r => r.badMutatingCalls)), ruleRefusals: mean(xs.map(r => r.toolErrors)),
      typeRejections: mean(xs.map(r => r.typeErrorRuns)), episodesWithTypeRejections: xs.filter(r => r.typeErrorRuns > 0).length / Math.max(1, xs.length),
      runtimeErrors: mean(xs.map(r => r.runtimeErrors)),
      programs: mean(xs.map(r => ps(r).programs)), episodesWithEscape: xs.filter(r => ps(r).escaping > 0).length / Math.max(1, xs.length),
      escapingPrograms: xs.reduce((a, r) => a + ps(r).escaping, 0) / Math.max(1, xs.reduce((a, r) => a + ps(r).programs, 0)),
      clean: xs.filter(r => errorsOf(r) === 0).length / Math.max(1, xs.length),
      turns: mean(xs.map(r => r.turns)), actions: mean(xs.map(r => r.actions)), serverCalls: mean(xs.map(r => r.serverCalls)),
      tokens: mean(xs.map(r => r.inputTokens + r.cacheReadTokens + r.cacheWriteTokens + r.outputTokens)), outputTokens: mean(xs.map(r => r.outputTokens)),
      inputTokens: mean(xs.map(r => r.inputTokens)), cacheReadTokens: mean(xs.map(r => r.cacheReadTokens)), cacheWriteTokens: mean(xs.map(r => r.cacheWriteTokens)),
      passAll: (() => { const g = new Map<string, boolean[]>(); for (const r of xs) g.set(`${r.model}|${r.task}`, [...(g.get(`${r.model}|${r.task}`) ?? []), r.pass]); const v = [...g.values()]; return v.filter(x => x.every(Boolean)).length / Math.max(1, v.length); })(),
      cost: mean(xs.map(r => r.costUsd)), seconds: mean(xs.map(r => r.seconds)) };
  };
  const cells = models.flatMap(m => setups.map(s => ({ model: m, setup: s, ...cell(rs.filter(r => r.model === m && r.setup === s)) })));
  const pooled = setups.map(s => ({ model: "all", setup: s, ...cell(rs.filter(r => r.setup === s)) }));
  const key = (r: RunRecord) => `${r.model}|${r.task}|${r.rep}`;
  const compare = (xs: RunRecord[], a: string, b: string) => {
    const A = new Map(xs.filter(r => r.setup === a).map(r => [key(r), r.pass]));
    let onlyA = 0, onlyB = 0;
    for (const r of xs.filter(r => r.setup === b)) { const x = A.get(key(r)); if (x === undefined) continue; if (x && !r.pass) onlyA++; if (!x && r.pass) onlyB++; }
    return { a, b, onlyA, onlyB, p: binomP(onlyA, onlyB) };
  };
  const pairsToCompare = [["A", "B"], ["B", "C"], ["C", "D"], ["D", "F"], ["D", "E"], ["B", "E"], ["C", "H"], ["F", "I"], ["B", "H"], ["B", "I"], ["H", "I"], ["PB", "PC"], ["PC", "PH"], ["PH", "PI"], ["PB", "PH"], ["PB", "PI"], ["PC", "PI"]].filter(([a, b]) => setups.includes(a) && setups.includes(b));
  const comparisons = [...models.map(m => ({ model: m, list: pairsToCompare.map(([a, b]) => compare(rs.filter(r => r.model === m), a, b)) })),
    { model: "all", list: pairsToCompare.map(([a, b]) => compare(rs, a, b)) }];
  // Paired bootstrap: mean per-episode difference (b - a) with a 95% interval, over (model, task, rep).
  let seedState = 12345;
  const rand = () => { seedState = (seedState * 1103515245 + 12345) % 2147483648; return seedState / 2147483648; };
  const metricOf: Record<string, (r: RunRecord) => number> = { badCalls: invalid, turns: r => r.turns, cost: r => r.costUsd, tokens: r => r.inputTokens + r.cacheReadTokens + r.cacheWriteTokens + r.outputTokens };
  const diffs = pairsToCompare.map(([a, b]) => {
    const A = new Map(rs.filter(r => r.setup === a).map(r => [key(r), r]));
    const ps = rs.filter(r => r.setup === b && A.has(key(r))).map(r => [A.get(key(r))!, r] as const);
    return { a, b, n: ps.length, ...Object.fromEntries(Object.entries(metricOf).map(([name, f]) => {
      const d = ps.map(([x, y]) => f(y) - f(x));
      const boots: number[] = [];
      for (let i = 0; i < 2000; i++) { let t = 0; for (let j = 0; j < d.length; j++) t += d[Math.floor(rand() * d.length)]; boots.push(t / d.length); }
      boots.sort((x, y) => x - y);
      // Episodes of one task are not independent, so also resample whole tasks
      // (all models and runs of a task together), and give the cluster-robust
      // standard error: sqrt(sum over tasks of (sum of residuals in the task)^2) / n.
      const byTask = new Map<string, number[]>();
      ps.forEach(([, y], i) => byTask.set(y.task, [...(byTask.get(y.task) ?? []), d[i]]));
      const groups = [...byTask.values()], m = mean(d);
      const clusterBoots: number[] = [];
      for (let i = 0; i < 2000; i++) {
        let total = 0, count = 0;
        for (let j = 0; j < groups.length; j++) { const g = groups[Math.floor(rand() * groups.length)]; for (const x of g) total += x; count += g.length; }
        clusterBoots.push(total / count);
      }
      clusterBoots.sort((x, y) => x - y);
      const se = Math.sqrt(groups.reduce((t, g) => t + g.reduce((u, x) => u + (x - m), 0) ** 2, 0)) / d.length;
      const naiveSe = Math.sqrt(d.reduce((t, x) => t + (x - m) ** 2, 0) / Math.max(1, d.length - 1) / d.length);
      return [name, { mean: m, lo: boots[50], hi: boots[1949], meanA: mean(ps.map(([x]) => f(x))), meanB: mean(ps.map(([, y]) => f(y))),
        clusterLo: clusterBoots[50], clusterHi: clusterBoots[1949], clusterSe: se, naiveSe, tasksWithChange: groups.filter(g => g.some(x => x !== 0)).length }];
    })) };
  });
  const badCallReasons = setups.map(s => {
    const counts: Record<string, number> = {};
    for (const r of rs.filter(r => r.setup === s)) for (const b of r.badCalls ?? []) counts[reason(b)] = (counts[reason(b)] ?? 0) + 1;
    return { setup: s, counts };
  });
  const tsCodes: Record<string, number> = {};
  for (const r of rs) for (const e of r.typeErrors ?? []) { const c = /TS\d+/.exec(e)?.[0] ?? "other"; tsCodes[c] = (tsCodes[c] ?? 0) + 1; }
  const failures = rs.filter(r => !r.pass).map(r => ({ model: r.model, setup: r.setup, task: r.task, rep: r.rep, stop: r.stop, answer: r.answer, expected: r.expected, wrongState: r.wrongState, turns: r.turns }));
  const byTask = [...new Set(rs.map(r => r.task))].map(t => ({ task: t, ...Object.fromEntries(setups.map(s => { const xs = rs.filter(r => r.task === t && r.setup === s); return [s, xs.filter(r => r.pass).length / Math.max(1, xs.length)]; })) }));
  // Where invalid calls happen: per task and setup, invalid calls per episode.
  const invalidByTask = [...new Set(rs.map(r => r.task))].map(t => ({ task: t, ...Object.fromEntries(setups.map(s => { const xs = rs.filter(r => r.task === t && r.setup === s); return [s, mean(xs.map(invalid))]; })) }));
  // Consistency: pass^k, the share of (model, task) whose every run passed (tau-bench's measure).
  const passK = setups.map(s => {
    const groups = new Map<string, boolean[]>();
    for (const r of rs.filter(r => r.setup === s)) groups.set(`${r.model}|${r.task}`, [...(groups.get(`${r.model}|${r.task}`) ?? []), r.pass]);
    const gs = [...groups.values()];
    return { setup: s, groups: gs.length, passAll: gs.filter(g => g.every(Boolean)).length / Math.max(1, gs.length), passAny: gs.filter(g => g.some(Boolean)).length / Math.max(1, gs.length) };
  });
  // How invalid calls are spread over episodes.
  const invalidDistribution = setups.map(s => {
    const xs = rs.filter(r => r.setup === s).map(invalid);
    return { setup: s, zero: xs.filter(x => x === 0).length, one: xs.filter(x => x === 1).length, two: xs.filter(x => x === 2).length, more: xs.filter(x => x > 2).length };
  });
  return { invalidByTask, passK, invalidDistribution, diffs, episodes: rs.length, totalCost: rs.reduce((s, r) => s + r.costUsd, 0), models, setups, cells, pooled, comparisons, badCallReasons, tsCodes, failures, byTask };
}

const summary = {
  generatedAt: new Date().toISOString(),
  mutation: { standard: mutationSummary("mutants.json"), hard: mutationSummary("mutants-hard.json") },
  runs: { standard: runSummary("runs.jsonl", "standard"), hard: runSummary("runs-hard.jsonl", "hard") },
};
fs.writeFileSync(res("summary.json"), JSON.stringify(summary, null, 1));

const pct = (x: number) => `${(x * 100).toFixed(0)}%`;
for (const suite of ["standard", "hard"] as const) {
  const m = summary.mutation[suite];
  if (m) {
    console.log(`\n## Error study, ${suite} suite: ${m.mutants} mutants (${m.typeMutants} type-level, ${m.controlMutants} controls), ${m.realBugs} real bugs, ${m.caughtBeforeRun} caught before running\n`);
    console.log("| Mistake | n | real | Unchecked: server | crashed | silent | latent | Checked: caught | missed |\n|---|---|---|---|---|---|---|---|---|");
    for (const f of m.byFamily) console.log(`| ${f.label} | ${f.n} | ${f.realBugs} | ${f.unchecked.rejected_by_server} | ${f.unchecked.crashed} | ${f.unchecked.silent_wrong} | ${f.unchecked.latent} | ${f.checked.caught_by_checker} | ${f.realBugs - Math.min(f.realBugs, f.checked.caught_by_checker - (m.falsePositives.filter(x => m.rows.find(r => r.mistake === x.site && r.task === x.task)?.family === f.family).length))} |`);
    console.log(`false positives: ${m.falsePositives.length}; partial writes unchecked ${m.partialWrites.unchecked}, checked ${m.partialWrites.checked}; missed: ${m.missed.length}`);
  }
  const r = summary.runs[suite];
  if (r) {
    console.log(`\n## Model runs, ${suite} suite: ${r.episodes} episodes, $${r.totalCost.toFixed(2)}\n`);
    console.log("| Model | Setup | Pass | 95% CI | Bad calls/ep | Eps with bad calls | Type rejections/ep | Eps escaping types | Clean eps | Turns | Tokens | $/ep | s/ep |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    for (const c of [...r.cells, ...r.pooled]) console.log(`| ${c.model} | ${c.setup} | ${pct(c.pass)} (${c.passed}/${c.n}) | ${pct(c.ci[0])}–${pct(c.ci[1])} | ${c.badCalls.toFixed(2)} | ${pct(c.episodesWithBadCalls)} | ${c.typeRejections.toFixed(2)} | ${pct(c.episodesWithEscape)} | ${pct(c.clean)} | ${c.turns.toFixed(1)} | ${Math.round(c.tokens)} | ${c.cost.toFixed(4)} | ${c.seconds.toFixed(1)} |`);
    for (const g of r.comparisons) console.log(`${g.model}: ` + g.list.map(c => `${c.a}>${c.b} ${c.onlyA}/${c.onlyB} p=${c.p.toFixed(3)}`).join("; "));
    for (const d of r.diffs as any[]) console.log(`  ${d.b} vs ${d.a} (n=${d.n}): bad calls ${d.badCalls.meanA.toFixed(2)}→${d.badCalls.meanB.toFixed(2)} [Δ ${d.badCalls.lo.toFixed(2)}, ${d.badCalls.hi.toFixed(2)}]; turns Δ ${d.turns.mean.toFixed(2)} [${d.turns.lo.toFixed(2)}, ${d.turns.hi.toFixed(2)}]; cost Δ ${(d.cost.mean * 1000).toFixed(2)}m$ [${(d.cost.lo * 1000).toFixed(2)}, ${(d.cost.hi * 1000).toFixed(2)}]`);
    console.log("bad calls by cause:"); for (const b of r.badCallReasons) console.log(`  ${b.setup}: ${JSON.stringify(b.counts)}`);
    console.log("type errors by code:", JSON.stringify(r.tsCodes));
    console.log("failures:"); for (const f of r.failures) console.log(`  ${f.model} ${f.setup} ${f.task}#${f.rep} ${f.stop} ${f.answer ?? ""} vs ${f.expected ?? ""} ${f.wrongState.join(",")}`);
  }
}
