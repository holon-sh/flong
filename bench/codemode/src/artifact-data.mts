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
// The shop's two API versions (typical and deliberately unusual names) gave the same results, so
// every number here pools both. Only flong as it ships now (documented clients) is shown.
const SHOWN = ["A", "B", "H", "I", "PB", "PH", "PI"];
const LABEL: Record<string, string> = {
  A: "Tool calling, no code", B: "TypeScript + JSON Schemas", H: "TypeScript + flong", I: "TypeScript + flong + type check",
  PB: "Python + JSON Schemas", PH: "Python + flong", PI: "Python + flong + type check",
};
const records: any[] = ["results/runs.jsonl", "results/runs-hard.jsonl"].flatMap(f =>
  fs.readFileSync(path.join(root, f), "utf8").split("\n").filter(Boolean)
    .map(l => ({ ...JSON.parse(l), suite: f.includes("hard") ? "hard" : "standard" })));  // older records lack suite
const invalid = (r: any) => r.invalidArgs + r.unknownTool + (r.clientRefusals ?? 0);
const tokens = (r: any) => r.inputTokens + r.cacheReadTokens + r.cacheWriteTokens + r.outputTokens;
const mean = (xs: number[]) => xs.reduce((a, b) => a + b, 0) / xs.length;

// One row per setup, pooled over both API versions and the three models.
write("setups", "results/runs.jsonl and results/runs-hard.jsonl", SHOWN.map(s => {
  const rs = records.filter(r => r.setup === s);
  return {
    setup: s, label: LABEL[s], passed: rs.filter(r => r.pass).length, runs: rs.length,
    invalidPerRun: round(mean(rs.map(invalid)), 2), turns: round(mean(rs.map(r => r.turns)), 2),
    tokensPerRun: Math.round(mean(rs.map(tokens))), costPerRun: round(mean(rs.map(r => r.costUsd)), 4),
  };
}));

// Paired comparisons: the same (API, model, task, run) in both setups. Ranges resample whole
// (API, task) clusters, 2,000 draws, because runs of one task tend to go the same way.
let seed = 1;
const random = () => { seed = (seed + 0x6d2b79f5) | 0; let t = Math.imul(seed ^ (seed >>> 15), 1 | seed); t ^= t + Math.imul(t ^ (t >>> 7), 61 | t); return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
const compare = (a: string, b: string) => {
  const key = (r: any) => `${r.suite}|${r.model}|${r.task}|${r.rep}`;
  const B = new Map(records.filter(r => r.setup === b).map(r => [key(r), r]));
  const pairs = records.filter(r => r.setup === a && B.has(key(r))).map(r => ({ cluster: `${r.suite}|${r.task}`, a: r, b: B.get(key(r)) }));
  const clusters = [...new Set(pairs.map(p => p.cluster))];
  const by = new Map(clusters.map(c => [c, pairs.filter(p => p.cluster === c)]));
  const ratio = (ps: typeof pairs, f: (r: any) => number) => ps.reduce((n, p) => n + f(p.b), 0) / ps.reduce((n, p) => n + f(p.a), 0) - 1;
  const diff = (ps: typeof pairs, f: (r: any) => number) => ps.reduce((n, p) => n + f(p.b) - f(p.a), 0) / ps.length;
  const draws = Array.from({ length: 2000 }, () => clusters.flatMap(() => by.get(clusters[Math.floor(random() * clusters.length)])!));
  const interval = (stat: (ps: typeof pairs) => number) => { const xs = draws.map(stat).sort((x, y) => x - y); return [xs[50], xs[1949]]; };
  const cost = (ps: typeof pairs) => ratio(ps, r => r.costUsd), turn = (ps: typeof pairs) => diff(ps, r => r.turns);
  const [costLow, costHigh] = interval(cost), [turnsLow, turnsHigh] = interval(turn);
  return {
    pairs: pairs.length, costChangePct: round(100 * cost(pairs), 0), costLowPct: round(100 * costLow, 0), costHighPct: round(100 * costHigh, 0),
    tokensChangePct: round(100 * ratio(pairs, tokens), 0),
    turnsChange: round(turn(pairs), 2), turnsLow: round(turnsLow, 2), turnsHigh: round(turnsHigh, 2),
  };
};
write("comparisons", "results/runs.jsonl and results/runs-hard.jsonl (paired runs; ranges resample whole tasks)", [
  { key: "ts_schemas", change: "flong instead of JSON Schemas", language: "TypeScript", from: "B", to: "H", ...compare("B", "H") },
  { key: "py_schemas", change: "flong instead of JSON Schemas", language: "Python", from: "PB", to: "PH", ...compare("PB", "PH") },
  { key: "ts_tools", change: "Code with flong instead of tool calling", language: "TypeScript", from: "A", to: "H", ...compare("A", "H") },
  { key: "ts_check", change: "Adding a type check before running", language: "TypeScript", from: "H", to: "I", ...compare("H", "I") },
  { key: "py_check", change: "Adding a type check before running", language: "Python", from: "PH", to: "PI", ...compare("PH", "PI") },
]);

// Where each run's cost goes, from src/turns.mts, pooled over both API versions.
const turns = read("results/turns.json");
write("cost_parts", "results/turns.json (from src/turns.mts)", ["B", "H", "PH"].map(s => {
  const rs = turns.rows.filter((r: any) => r.setup === s);
  const part = (f: (r: any) => number) => round(mean(rs.map(f)), 5);
  const cost = mean(rs.map((r: any) => r.cost));
  const recovery = mean(rs.map((r: any) => r.cost * r.share.recovery)), exploration = mean(rs.map((r: any) => r.cost * r.share.exploration));
  return {
    setup: s, label: LABEL[s], costPerRun: round(cost, 4),
    necessary: part((r: any) => r.cost * (1 - r.share.recovery - r.share.exploration)), recovery: round(recovery, 5), exploration: round(exploration, 5),
    recoveryPct: round(100 * recovery / cost, 0), explorationPct: round(100 * exploration / cost, 0),
  };
}));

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
const cache = res("Cache-read tokens / turn"), perTurn = res("Cost / turn"), turnsR = res("Turns / ep"), invalidR = res("Invalid calls / ep");
write("round1", "results/hillclimb/r1/compare.json; gates from hillclimb/r1/change.md", [
  { key: "cache", check: "The description read each turn shrinks", predicted: "−20% to −32%", unit: "%", ...pct(cache), passed: 100 * cache.hi < -10 },
  { key: "cost_turn", check: "Cost per turn falls", predicted: "−6% to −10%", unit: "%", ...pct(perTurn), passed: perTurn.hi < 0 },
  { key: "turns", check: "Turns per run don't go up", predicted: "no change", unit: "turns", estimate: round(turnsR.estimate, 2), low: round(turnsR.lo, 2), high: round(turnsR.hi, 2), passed: turnsR.hi <= 0.15 },
  { key: "quality", check: "Success and invalid calls hold", predicted: "no change", unit: "passed", estimate: r1.mcnemar.passedB, low: r1.mcnemar.passedA, high: r1.pairs,
    passed: r1.mcnemar.passedB >= r1.mcnemar.passedA - 2 && r1.mcnemar.p >= 0.05 && invalidR.lo <= 0 },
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
// Public MCP benchmarks, copied by hand from the linked pages on 2026-12-04 (not computed here).
write("public_benchmarks", "Copied by hand on 2026-12-04 from each row's source page", [
  { key: "mcpmark", benchmark: "MCPMark (verified)", tests: "127 tasks on 5 real MCP servers: Filesystem, GitHub, Notion, Playwright, PostgreSQL. Graded by scripts.",
    bestScore: 96.06, bestModel: "Kimi K3", bestClaude: 86.61, bestClaudeModel: "Claude Fable 5", asOf: "July 2026",
    notes: "Records tokens per task (about 700k for Claude Fable 5). Sonnet and Haiku aren't listed. GitHub and Notion tasks need accounts.",
    source: "https://mcpmark.ai/leaderboard/verified", sourceKind: "official leaderboard" },
  { key: "mcp_atlas", benchmark: "MCP-Atlas (Scale)", tests: "Large-scale tool use across real MCP servers",
    bestScore: 82.2, bestModel: "Muse Spark", bestClaude: 79.1, bestClaudeModel: "Claude Opus 4.7", asOf: "v3, 2026",
    notes: "A September 2026 blog cites Claude Opus 5 at 85.8% after a rescoring, which we haven't confirmed.",
    source: "https://arxiv.org/html/2602.00933v3", sourceKind: "paper" },
  { key: "mcp_universe", benchmark: "MCP-Universe (Salesforce)", tests: "Real MCP servers across domains such as maps, finance, GitHub and browsing",
    bestScore: 44.59, bestModel: "Gemini 3 Pro", bestClaude: 35.06, bestClaudeModel: "Claude Sonnet 4.5", asOf: "November 2026",
    notes: "No results yet for current Claude models. Figures come via a blog citing the leaderboard.",
    source: "https://www.digitalapplied.com/blog/tool-calling-benchmarks-explained-bfcl-tau-mcp", sourceKind: "blog citing the leaderboard" },
  { key: "toolathlon", benchmark: "Toolathlon", tests: "Long tasks across 32 apps and 604 tools, about 20 tool-call turns each",
    bestScore: 38.6, bestModel: "Claude Sonnet 4.5", bestClaude: 38.6, bestClaudeModel: "Claude Sonnet 4.5", asOf: "2025",
    notes: "No published results for current models. An unconfirmed blog reports 78.4% on a newer verified version.",
    source: "https://arxiv.org/abs/2510.25726", sourceKind: "paper" },
]);
console.log("wrote", fs.readdirSync(out).join(", "));
