// Labels every turn of every recorded episode, and splits each setup's cost into
// the parts flong could change. Reads results/runs*.jsonl and results/transcripts/;
// writes results/turns.json.
//
//   node src/turns.mts
//
// A code-mode episode needs at least two turns: one program and one answer. Every
// other turn is either
//   recovery     the previous program failed (server rejection, type check, crash), or
//   exploration  the previous program succeeded, wrote nothing, and the model still
//                wrote another program before answering.
// An exploration turn is a "probe" when the program before it only looked at data
// (printed or returned raw records, keys or a truncated dump) instead of computing
// the answer.
//
// The marginal cost of a turn comes from a fixed-effects regression of episode cost
// on turns within (API, model, setup, task), so it includes the extra program, the
// re-read context and the extra thinking.

import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { TOOLS } from "./shop.mts";

const WRITES = new RegExp(`\\b(${TOOLS.filter(t => !t.annotations?.readOnlyHint).map(t => t.name).join("|")})\\s*\\(`);
const PROBE = /JSON\.stringify\([^;]*\)\s*\.slice\(|json\.dumps\([^\n]*\)\[:|Object\.keys\(|\.keys\(\)|\blimit\s*[:=]\s*[1-3]\b|return\s+(\w+|\w+\.\w+|\w+\[0\])\s*;?\s*$|print\(\s*(\w+|\w+\[0\])\s*\)\s*$/m;

const PRICE: Record<string, { in: number; out: number; read: number }> = {
  "claude-haiku-5-5": { in: 0.1, out: 0.5, read: 0.01 },
  "claude-sonnet-5-5": { in: 2, out: 10, read: 0.1 },
  "claude-opus-5-5": { in: 4, out: 20, read: 0.2 },
};

type Label = "program" | "recovery" | "exploration" | "answer";
interface Episode {
  suite: string; model: string; setup: string; task: string; cost: number; turns: number;
  labels: Label[]; probes: number; exploreThenWrite: number; resultChars: number; programChars: number; visibleChars: number; outputTokens: number;
  costByKind: { input: number; cacheRead: number; cacheWrite: number; output: number };
}

const text = (c: any): string => typeof c === "string" ? c : JSON.stringify(c);

function label(messages: any[]): Pick<Episode, "labels" | "probes" | "exploreThenWrite" | "resultChars" | "programChars" | "visibleChars"> {
  const labels: Label[] = [];
  let probes = 0, exploreThenWrite = 0, resultChars = 0, programChars = 0, visibleChars = 0;
  let previous: { error: boolean; writes: boolean; probe: boolean } | undefined;
  for (let i = 0; i < messages.length; i++) {
    const m = messages[i];
    if (m.role !== "assistant") continue;
    const blocks = Array.isArray(m.content) ? m.content : [{ type: "text", text: m.content }];
    for (const b of blocks) visibleChars += b.type === "text" ? b.text.length : b.type === "tool_use" ? JSON.stringify(b.input).length : 0;
    const uses = blocks.filter((b: any) => b.type === "tool_use");
    if (uses.length === 0) { labels.push("answer"); continue; }
    const code = uses.map((u: any) => u.input?.code ?? JSON.stringify(u.input)).join("\n");
    const writes = WRITES.test(code) || uses.some((u: any) => WRITES.test(u.name + "("));
    const l: Label = !previous ? "program" : previous.error ? "recovery" : previous.writes ? "program" : "exploration";
    labels.push(l);
    if (l === "exploration" && previous!.probe) probes++;
    if (l === "exploration" && writes) exploreThenWrite++;
    programChars += code.length;
    const results = (messages[i + 1]?.content ?? []).filter((b: any) => b.type === "tool_result");
    resultChars += results.reduce((n: number, r: any) => n + text(r.content).length, 0);
    previous = {
      error: results.some((r: any) => r.is_error),
      writes,
      probe: PROBE.test(code),
    };
  }
  return { labels, probes, exploreThenWrite, resultChars, programChars, visibleChars };
}

const episodes: Episode[] = [];
for (const [file, suite] of [["results/runs.jsonl", "standard"], ["results/runs-hard.jsonl", "hard"]] as const) {
  for (const line of readFileSync(file, "utf8").split("\n").filter(Boolean)) {
    const r = JSON.parse(line);
    const t = JSON.parse(readFileSync(`results/transcripts/${suite}__${r.model}__${r.setup}__${r.task}__${r.rep}.json`, "utf8"));
    const p = PRICE[r.model];
    episodes.push({
      suite, model: r.model, setup: r.setup, task: r.task, cost: r.costUsd, turns: r.turns, outputTokens: r.outputTokens, ...label(t.messages),
      costByKind: {
        input: r.inputTokens * p.in / 1e6, cacheRead: r.cacheReadTokens * p.read / 1e6,
        cacheWrite: r.cacheWriteTokens * p.in * 1.25 / 1e6, output: r.outputTokens * p.out / 1e6,
      },
    });
  }
}
if (readdirSync("results/transcripts").length < episodes.length) throw new Error("missing transcripts");

// Marginal cost of one more turn, per model: cost and turns demeaned within (suite, model, setup, task).
const groups = new Map<string, Episode[]>();
for (const e of episodes) groups.set(`${e.suite}|${e.model}|${e.setup}|${e.task}`, [...(groups.get(`${e.suite}|${e.model}|${e.setup}|${e.task}`) ?? []), e]);
const slope: Record<string, number> = {};
for (const model of Object.keys(PRICE)) {
  let sxy = 0, sxx = 0;
  for (const g of groups.values()) {
    if (g[0].model !== model || g[0].setup === "A") continue;
    const mt = g.reduce((s, e) => s + e.labels.length, 0) / g.length, mc = g.reduce((s, e) => s + e.cost, 0) / g.length;
    for (const e of g) { sxy += (e.labels.length - mt) * (e.cost - mc); sxx += (e.labels.length - mt) ** 2; }
  }
  slope[model] = sxy / sxx;
}

const count = (es: Episode[], l: Label) => es.reduce((n, e) => n + e.labels.filter(x => x === l).length, 0) / es.length;
const mean = (es: Episode[], f: (e: Episode) => number) => es.reduce((n, e) => n + f(e), 0) / es.length;
const setups = [...new Set(episodes.map(e => e.setup))];
const rows = [];
for (const suite of ["standard", "hard"]) for (const setup of setups) {
  const es = episodes.filter(e => e.suite === suite && e.setup === setup);
  const cost = mean(es, e => e.cost);
  const turnCost = (l: Label) => mean(es, e => e.labels.filter(x => x === l).length * slope[e.model]);
  rows.push({
    suite, setup, episodes: es.length, cost,
    turns: { program: count(es, "program"), recovery: count(es, "recovery"), exploration: count(es, "exploration"), answer: count(es, "answer") },
    probes: mean(es, e => e.probes),
    // Share of exploration turns whose own program writes: the model read, then wrote in a second program.
    exploreThenWrite: es.reduce((n, e) => n + e.exploreThenWrite, 0) / Math.max(1, es.reduce((n, e) => n + e.labels.filter(x => x === "exploration").length, 0)),
    exploreInWriteTasks: es.reduce((n, e) => n + (/^(mut|wf)-/.test(e.task) ? e.labels.filter(x => x === "exploration").length : 0), 0) / Math.max(1, es.reduce((n, e) => n + e.labels.filter(x => x === "exploration").length, 0)),
    meanCostByModel: Object.fromEntries(Object.keys(PRICE).map(m => [m, mean(es.filter(e => e.model === m), e => e.cost)])),
    share: setup === "A" ? null : { recovery: turnCost("recovery") / cost, exploration: turnCost("exploration") / cost },
    costByKind: Object.fromEntries((["input", "cacheRead", "cacheWrite", "output"] as const).map(k => [k, mean(es, e => e.costByKind[k]) / cost])),
    chars: { result: mean(es, e => e.resultChars), program: mean(es, e => e.programChars) },
    // Thinking is not returned (display omitted), so estimate it as output tokens not accounted for by visible text at ~3.5 chars a token.
    thinkingShareOfOutput: 1 - mean(es, e => e.visibleChars / 3.5) / mean(es, e => e.outputTokens),
  });
}
writeFileSync("results/turns.json", JSON.stringify({ slope, rows }, null, 1) + "\n");

const pct = (x: number) => `${(100 * x).toFixed(0)}%`;
console.log("marginal cost of a turn:", Object.entries(slope).map(([m, s]) => `${m.replace("claude-", "")} $${s.toFixed(5)}`).join(", "));
console.log("suite    setup  cost    | turns: prog recov explor answer probe then-write in-write-tasks | cost: recov explor | cost by kind: in read write out | chars: result program | thinking share of output");
for (const r of rows) console.log([
  r.suite.padEnd(8), r.setup.padEnd(5), `$${r.cost.toFixed(4)}`, "|", ...Object.values(r.turns).map(x => x.toFixed(2).padStart(5)), r.probes.toFixed(2).padStart(5), pct(r.exploreThenWrite).padStart(4), pct(r.exploreInWriteTasks).padStart(4),
  "|", r.share ? `${pct(r.share.recovery).padStart(5)} ${pct(r.share.exploration).padStart(6)}` : "    -      -",
  "|", ...Object.values(r.costByKind).map(x => pct(x).padStart(4)),
  "|", Math.round(r.chars.result), Math.round(r.chars.program), "|", pct(r.thinkingShareOfOutput),
].join(" "));
