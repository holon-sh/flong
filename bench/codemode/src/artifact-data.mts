// Builds the data files behind the report's Claude artifact from results/ and census/.
// Each file is {rows, meta}; meta carries this script, so a reader can see how a number was made.
//
//   node src/artifact-data.mts      # writes report/artifact/<name>.json

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const read = (file: string) => JSON.parse(fs.readFileSync(path.join(root, file), "utf8"));
const code = fs.readFileSync(fileURLToPath(import.meta.url), "utf8");
const out = path.join(root, "report/artifact");
fs.mkdirSync(out, { recursive: true });
const round = (x: number, digits: number) => Math.round(x * 10 ** digits) / 10 ** digits;
const write = (name: string, inputs: string, rows: object[]) =>
  fs.writeFileSync(path.join(out, `${name}.json`), JSON.stringify({
    rows,
    meta: [{ label: "artifact-data.mts", value: code, type: "code", lang: "typescript" }, { label: "Input", value: inputs }],
  }, null, 1) + "\n");

const summary = read("results/summary.json");
const API: Record<string, string> = { standard: "Conventional", hard: "Unfamiliar" };
const LABEL: Record<string, string> = {
  A: "Tool calls, no code", B: "TypeScript, JSON Schemas", C: "TypeScript, flong before", D: "C + tsc check",
  E: "D + JSON Schemas", F: "D, no escape hatches", H: "TypeScript, flong documented", I: "H + tsc, no escapes",
  PB: "Python, JSON Schemas", PC: "Python, flong before", PH: "Python, flong documented", PI: "PH + mypy --strict",
};

// One row per (API, setup): what each setup achieved, pooled over the three models.
write("setups", "results/summary.json", Object.entries(summary.runs).flatMap(([suite, run]: [string, any]) =>
  run.pooled.map((p: any) => ({
    api: API[suite], setup: p.setup, label: LABEL[p.setup], passed: p.passed, runs: p.n,
    invalidPerRun: round(p.badCalls, 2), turns: round(p.turns, 2), costPerRun: round(p.cost, 4),
  }))));

// The documentation change: each pair of setups that differ only in it.
const PAIRS = [["C", "H", "TypeScript"], ["F", "I", "TypeScript, checked"], ["PC", "PH", "Python"]];
write("documentation", "results/summary.json (paired comparisons; ranges resample whole tasks)", Object.entries(summary.runs).flatMap(([suite, run]: [string, any]) =>
  PAIRS.map(([a, b, change]) => {
    const d = run.diffs.find((x: any) => x.a === a && x.b === b);
    const pct = (x: number) => round(100 * x / d.cost.meanA, 0);
    return {
      key: `${change}, ${API[suite]}`, change, api: API[suite], from: a, to: b,
      invalidBefore: round(d.badCalls.meanA, 2), invalidAfter: round(d.badCalls.meanB, 2),
      turnsBefore: round(d.turns.meanA, 2), turnsAfter: round(d.turns.meanB, 2),
      costChangePct: pct(d.cost.mean), costLowPct: pct(d.cost.clusterLo), costHighPct: pct(d.cost.clusterHi),
    };
  })));

// Where each run's cost goes, from src/turns.mts.
const turns = read("results/turns.json");
write("cost_parts", "results/turns.json (from src/turns.mts)", turns.rows
  .filter((r: any) => ["B", "C", "H", "PC", "PH"].includes(r.setup))
  .map((r: any) => ({
    key: `${r.setup}, ${API[r.suite]}`, api: API[r.suite], setup: r.setup, label: LABEL[r.setup], costPerRun: round(r.cost, 4),
    necessary: round(r.cost * (1 - r.share.recovery - r.share.exploration), 5),
    recovery: round(r.cost * r.share.recovery, 5), exploration: round(r.cost * r.share.exploration, 5),
    recoveryPct: round(100 * r.share.recovery, 0), explorationPct: round(100 * r.share.exploration, 0),
  })));

// What one more turn costs, against a typical run of the documented TypeScript client.
const h = turns.rows.find((r: any) => r.suite === "standard" && r.setup === "H");
write("turn_cost", "results/turns.json (within-task regression of cost on turns)", Object.entries(turns.slope).map(([model, slope]: [string, any]) => ({
  model: model.replace("claude-", "").replace(/-5-5$/, " 5.5").replace(/^./, c => c.toUpperCase()),
  costPerTurn: round(slope, 5), typicalRun: round(h.meanCostByModel[model], 5), sharePct: round(100 * slope / h.meanCostByModel[model], 0),
})));

// The planted-mistake study, both APIs together.
const m = ["standard", "hard"].map(s => summary.mutation[s]);
const sum = (f: (x: any) => number) => m.reduce((n, x) => n + f(x), 0);
write("planted", "results/summary.json (mutation study, from results/mutants*.json)", [
  { outcome: "Caught before anything ran", without: sum(x => x.unchecked.caught_by_checker), with: sum(x => x.checked.caught_by_checker) },
  { outcome: "Rejected by the server", without: sum(x => x.unchecked.rejected_by_server), with: sum(x => x.checked.rejected_by_server) },
  { outcome: "Program crashed", without: sum(x => x.unchecked.crashed), with: sum(x => x.checked.crashed) },
  { outcome: "Wrong answer, no error", without: sum(x => x.unchecked.silent_wrong), with: sum(x => x.checked.silent_wrong) },
  { outcome: "Wrong once results pass one page", without: sum(x => x.unchecked.latent), with: sum(x => x.checked.latent) },
].map(r => ({ ...r, mistakes: sum(x => x.realBugs) })));

// Hill-climb round 1, with the gates fixed in hillclimb/r1/change.md before the run.
const r1 = read("results/hillclimb/r1/compare.json");
const res = (name: string) => r1.results.find((r: any) => r.name === name);
const pct = (r: any) => ({ estimate: round(100 * r.estimate, 1), low: round(100 * r.lo, 1), high: round(100 * r.hi, 1) });
const cache = res("Cache-read tokens / turn"), perTurn = res("Cost / turn"), turnsR = res("Turns / ep"), invalid = res("Invalid calls / ep");
write("round1", "results/hillclimb/r1/compare.json; gates from hillclimb/r1/change.md", [
  { key: "cache", check: "The description read each turn shrinks", predicted: "−20% to −32%", unit: "%", ...pct(cache), passed: 100 * cache.hi < -10 },
  { key: "cost_turn", check: "Cost per turn falls", predicted: "−6% to −10%", unit: "%", ...pct(perTurn), passed: perTurn.hi < 0 },
  { key: "turns", check: "Turns per run don't go up", predicted: "no change", unit: "turns", estimate: round(turnsR.estimate, 2), low: round(turnsR.lo, 2), high: round(turnsR.hi, 2), passed: turnsR.hi <= 0.15 },
  { key: "quality", check: "Success and invalid calls hold", predicted: "no change", unit: "passed", estimate: r1.mcnemar.passedB, low: r1.mcnemar.passedA, high: r1.pairs,
    passed: r1.mcnemar.passedB >= r1.mcnemar.passedA - 2 && r1.mcnemar.p >= 0.05 && invalid.lo <= 0 },
  { key: "cost_run", check: "Cost per run (reported, not a gate)", predicted: "", unit: "%", ...pct(res("Cost / ep")), passed: null },
  { key: "seconds", check: "Wall time per run (reported, not a gate)", predicted: "", unit: "%", ...pct(res("Seconds / ep")), passed: null },
]);

// What 52 public MCP servers' tool lists carry (census/).
const census = read("census/summary.json"), t = census.totals;
let all = 0, described = 0;
for (const f of fs.readdirSync(path.join(root, "census/raw"))) {
  const j = JSON.parse(fs.readFileSync(path.join(root, "census/raw", f), "utf8"));
  const tools = j.tools ?? j;
  all += JSON.stringify(tools).length;
  const walk = (v: any, k?: string): void => {
    if (typeof v === "string") { if (k === "description") described += JSON.stringify(v).length; return; }
    if (Array.isArray(v)) return v.forEach(x => walk(x));
    if (v && typeof v === "object") for (const [kk, vv] of Object.entries(v)) walk(vv, kk);
  };
  walk(tools);
}
const median = (xs: number[]) => [...xs].sort((a, b) => a - b)[Math.floor(xs.length / 2)];
write("servers", "census/summary.json and census/raw/", [
  { key: "servers", finding: "Servers surveyed", value: t.servers },
  { key: "tools", finding: "Tools in all", value: t.tools },
  { key: "structured", finding: "Servers that declare structured results", value: t.serversWithStructuredOutput },
  { key: "constrained", finding: "Tools with a limit in the schema (%)", value: round(t.toolsConstrainedNoDefaultShare, 0) },
  { key: "paged", finding: "Paged tools", value: census.pagination.pagedTools },
  { key: "pagedNext", finding: "Paged tools whose result schema says where the next page is", value: census.pagination.pagedWithOutputNextField },
  { key: "conventions", finding: "Paging conventions that can reach a next page (distinct property sets)", value: census.pagination.conventions.filter((c: any) => c.kind !== "limit only").length },
  { key: "medianTools", finding: "Tools on the median server", value: median(census.servers.map((s: any) => s.tools)) },
  { key: "over10k", finding: "Servers over 10k tokens", value: census.servers.filter((s: any) => s.tokens > 10000).length },
  { key: "descriptions", finding: "Share of a tool list that is descriptions (%)", value: round(100 * described / all, 1) },
  { key: "flongOk", finding: "Servers flong generates and type-checks", value: census.flong.typescriptOk },
]);
console.log("wrote", fs.readdirSync(out).join(", "));
