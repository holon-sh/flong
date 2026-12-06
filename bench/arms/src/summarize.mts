// Summarizes runs.jsonl files: per benchmark, model and arm, then paired arm comparisons with
// intervals that resample whole tasks, then the number of tasks needed to detect a given change
// in cost per run at 80% power (two-sided, alpha 0.05), from the paired between-task variance.
//
//   node src/summarize.mts results/pilot/mcpmark/runs.jsonl [more.jsonl ...] [--json out.json]

import fs from "node:fs";
import { parseArgs } from "node:util";

const { values: opt, positionals: files } = parseArgs({ allowPositionals: true, options: { json: { type: "string", default: "" }, mde: { type: "string", default: "0.10" } } });
const runs: any[] = files.flatMap((f) => fs.readFileSync(f, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l)));
const usable = runs.filter((r) => !r.harnessError);
const mean = (xs: number[]) => xs.reduce((a, b) => a + b, 0) / Math.max(1, xs.length);
const tokens = (r: any) => r.inputTokens + r.cacheReadTokens + r.cacheWriteTokens + r.outputTokens;
const groups = (rs: any[], key: (r: any) => string) => rs.reduce((m, r) => m.set(key(r), [...(m.get(key(r)) ?? []), r]), new Map<string, any[]>());

const cells = [...groups(usable, (r) => `${r.bench}|${r.model}|${r.arm}`)].map(([k, rs]) => {
  const [bench, model, arm] = k.split("|");
  const cost = rs.reduce((n: number, r: any) => n + r.costUsd, 0), passed = rs.filter((r: any) => r.pass).length;
  return {
    bench, model, arm, runs: rs.length, passed, costPerRun: cost / rs.length, costPerSuccess: passed ? cost / passed : null,
    tokensPerRun: mean(rs.map(tokens)), outputPerRun: mean(rs.map((r: any) => r.outputTokens)), turns: mean(rs.map((r: any) => r.turns)),
    toolCalls: mean(rs.map((r: any) => r.toolCalls)), toolErrors: mean(rs.map((r: any) => r.toolErrors)),
    programs: mean(rs.map((r: any) => r.programs)), reads: mean(rs.map((r: any) => r.reads)), seconds: mean(rs.map((r: any) => r.seconds)),
    maxTurnsHit: rs.filter((r: any) => r.stop === "max_turns" || r.stop === "max_tool_calls").length,
    score: rs.some((r: any) => r.score != null) ? mean(rs.map((r: any) => r.score ?? 0)) : null,
  };
});
console.log("bench     model             arm        runs pass  $/run    $/success  tokens/run  out/run  turns calls errs progs reads  s/run  hit-limit  score");
for (const c of cells.sort((a, b) => (a.bench + a.model + a.arm).localeCompare(b.bench + b.model + b.arm)))
  console.log([c.bench.padEnd(9), c.model.padEnd(17), c.arm.padEnd(10), String(c.runs).padStart(4), String(c.passed).padStart(4), ("$" + c.costPerRun.toFixed(4)).padStart(8), (c.costPerSuccess == null ? "-" : "$" + c.costPerSuccess.toFixed(4)).padStart(10), Math.round(c.tokensPerRun).toString().padStart(11), Math.round(c.outputPerRun).toString().padStart(8), c.turns.toFixed(1).padStart(6), c.toolCalls.toFixed(1).padStart(5), c.toolErrors.toFixed(1).padStart(4), c.programs.toFixed(1).padStart(5), c.reads.toFixed(1).padStart(5), c.seconds.toFixed(0).padStart(6), String(c.maxTurnsHit).padStart(9), c.score == null ? "" : c.score.toFixed(3).padStart(6)].join(" "));
const harness = runs.filter((r) => r.harnessError);
if (harness.length) console.log(`\n${harness.length} runs ended in a harness error (excluded):`, harness.map((r) => `${r.task}/${r.arm}: ${String(r.harnessError).split("\n")[0]}`).join("; "));

// Paired comparisons and sample size.
let seed = 7;
const random = () => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed / 0x7fffffff; };
const comparisons: any[] = [];
for (const [k, rs] of groups(usable, (r) => `${r.bench}|${r.model}`)) {
  const byKey = groups(rs, (r) => `${r.task}|${r.rep}`);
  const order = ["tools", "raw", "flong", "flong-next", "raw-py", "flong-py"].filter((a) => rs.some((r: any) => r.arm === a));
  for (const [a, b] of order.flatMap((a, i) => order.slice(i + 1).map((b) => [a, b]))) {
    const pairs = [...byKey.values()].map((g) => [g.find((r: any) => r.arm === a), g.find((r: any) => r.arm === b)]).filter(([x, y]) => x && y);
    if (pairs.length < 2) continue;
    const tasks = [...new Set(pairs.map(([x]) => x.task))];
    const byTask = new Map(tasks.map((t) => [t, pairs.filter(([x]) => x.task === t)]));
    const stat = (ps: any[][]) => ps.reduce((n, [, y]) => n + y.costUsd, 0) / ps.reduce((n, [x]) => n + x.costUsd, 0) - 1;
    // Cost per successful task: an arm's total cost over its successes, as a ratio between arms.
    const perSuccess = (ps: any[][]) => {
      const sa = ps.filter(([x]) => x.pass).length, sb = ps.filter(([, y]) => y.pass).length;
      return sa && sb ? (ps.reduce((n, [, y]) => n + y.costUsd, 0) / sb) / (ps.reduce((n, [x]) => n + x.costUsd, 0) / sa) - 1 : NaN;
    };
    const draws = Array.from({ length: 10000 }, () => tasks.flatMap(() => byTask.get(tasks[Math.floor(random() * tasks.length)])!));
    const boots = draws.map(stat).sort((x, y) => x - y);
    const bootsS = draws.map(perSuccess).filter((x) => !Number.isNaN(x)).sort((x, y) => x - y);
    const q = (xs: number[], p: number) => xs[Math.min(xs.length - 1, Math.floor(p * xs.length))];
    // Per-task log ratio of cost: its spread sets the tasks needed for a given relative change.
    const logs = tasks.map((t) => Math.log(byTask.get(t)!.reduce((n, [, y]) => n + y.costUsd, 0) / byTask.get(t)!.reduce((n, [x]) => n + x.costUsd, 0)));
    const sd = Math.sqrt(logs.reduce((n, l) => n + (l - mean(logs)) ** 2, 0) / Math.max(1, logs.length - 1));
    const mde = Number(opt.mde), need = Math.ceil(((1.96 + 0.8416) * sd / Math.log(1 + mde)) ** 2);
    const onlyA = pairs.filter(([x, y]) => x.pass && !y.pass).length, onlyB = pairs.filter(([x, y]) => !x.pass && y.pass).length;
    // Variance of the per-run log cost ratio within a task (across its runs) and between tasks,
    // for planning: the smallest detectable change with T tasks and R runs each is
    // exp(2.80 * sqrt((between + within / R) / T)) - 1 (two-sided 5%, 80% power, normal approximation).
    const perRun = tasks.map((t) => byTask.get(t)!.map(([x, y]) => Math.log(y.costUsd / x.costUsd)));
    const multi = perRun.filter((xs) => xs.length >= 2);
    const within = multi.length ? multi.reduce((n, xs) => n + xs.reduce((m, v) => m + (v - mean(xs)) ** 2, 0), 0) / multi.reduce((n, xs) => n + xs.length - 1, 0) : null;
    const taskMeans = perRun.map(mean), rBar = mean(perRun.map((xs) => xs.length));
    const totalVar = taskMeans.reduce((n, v) => n + (v - mean(taskMeans)) ** 2, 0) / Math.max(1, taskMeans.length - 1);
    const between = within == null ? null : Math.max(0, totalVar - within / rBar);
    comparisons.push({ key: k, a, b, pairs: pairs.length, tasks: tasks.length, costChange: stat(pairs), low: boots[250], high: boots[9749], within, between,
      perSuccessChange: perSuccess(pairs), perSuccessLow: q(bootsS, 0.025), perSuccessHigh: q(bootsS, 0.975), logRatioSd: sd, tasksFor10pct: need, onlyA, onlyB });
  }
}
console.log("\npaired cost change (b vs a), 95% interval resampling tasks; tasks needed to detect a " + (Number(opt.mde) * 100) + "% change at 80% power");
const pct = (x: number) => `${(100 * x).toFixed(1)}%`;
for (const c of comparisons) console.log(`${c.key.padEnd(28)} ${c.b} vs ${c.a}`.padEnd(48) + ` per run ${pct(c.costChange)} [${pct(c.low)}, ${pct(c.high)}]  per success ${pct(c.perSuccessChange)} [${pct(c.perSuccessLow)}, ${pct(c.perSuccessHigh)}]  pairs ${c.pairs}  sd(log) ${c.logRatioSd.toFixed(2)}  tasks needed ${c.tasksFor10pct}  pass only ${c.a}: ${c.onlyA}, only ${c.b}: ${c.onlyB}`);

// Order: an episode's log cost against the mean of the same task and arm over its runs, by its
// position within the job. Runs rotate each arm through every position within a task, so this
// isolates position from task and arm; it needs at least two runs of a task in an arm.
const cellsTA = groups(usable.filter((r) => r.position != null), (r) => `${r.bench}|${r.model}|${r.task}|${r.arm}`);
const dev = new Map<number, number[]>();
for (const rs of cellsTA.values()) {
  if (rs.length < 2) continue;
  const m = mean(rs.map((r: any) => Math.log(r.costUsd)));
  for (const r of rs) dev.set(r.position, [...(dev.get(r.position) ?? []), Math.log(r.costUsd) - m]);
}
if (dev.size) console.log("\nposition in job, log cost against the same task and arm: " + [...dev].sort(([a], [b]) => a - b).map(([p, xs]) => `#${p} ${mean(xs).toFixed(3)} (n ${xs.length})`).join(", "));
const spend = runs.reduce((n, r) => n + (r.costUsd ?? 0) + (r.grade?.judgeUsd ?? 0), 0);  // agent plus judge
const planned = comparisons.filter((c) => c.within != null);
if (planned.length) {
  console.log("\nvariance of the per-run log cost ratio, and the smallest change detectable (80% power) with T tasks x R runs");
  for (const c of planned) {
    const mde = (T: number, R: number) => `${(100 * (Math.exp(2.8 * Math.sqrt((c.between + c.within / R) / T)) - 1)).toFixed(0)}%`;
    console.log(`${c.key.padEnd(28)} ${c.b} vs ${c.a}`.padEnd(48) + ` within ${c.within.toFixed(3)} between ${c.between.toFixed(3)}  ` + [35, 51, 86, 113].map((T) => `T=${T}: R1 ${mde(T, 1)} R3 ${mde(T, 3)} R5 ${mde(T, 5)}`).join(" | "));
  }
}
console.log(`\nspend in these files: $${spend.toFixed(2)}`);
if (opt.json) fs.writeFileSync(opt.json, JSON.stringify({ cells, comparisons, spend }, null, 1) + "\n");
