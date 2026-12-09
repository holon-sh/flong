// What makes the runner stop starting episodes (src/run.mts checks after every record). Each rule looks at the
// pipeline or at cost, never at which arm is ahead: pilot 11's gates (analysis/gates.py) and the faults earlier
// pilots found after the fact, checked while the run can still be stopped. A rule that fires writes a line to
// <out>/pauses.jsonl; `--ack <rule>` runs on past a rule that has been looked into.
//
// `records` is every record of this benchmark's runs.jsonl, in the order written; records from `started` on were
// written by this run. A streak counts only this run's records, so a run resumed after a fix starts clean; a
// baseline (an arm's share of failures, a service's first graded episodes) counts all of them.

export const LIMITS = {
  errorWindow: 50, errorJobs: 2,  // harness errors in this many (model, task, run) jobs among the last `errorWindow` records
  cacheTurns: 3, cacheShare: 0.5, cacheStreak: 3,  // episodes in a row whose prompts from turn 3 on are under half cache reads
  firstRequestRatio: 1.05, firstRequestTokens: 200,  // the arms' first prompts for one task differ by more than both
  sharedPrefixEpisodes: 20, sharedPrefixShare: 0.05,  // first requests read this share of their prompts from the cache
  noPassAfter: 10,           // a model's first graded episodes on a service all fail
  imbalanceEvents: 10, imbalanceP: 0.001,  // harness errors or refusals fall unevenly on the arms
};

export interface Rec {
  model: string; task: string; rep: number; arm: string; turns?: number; stop?: string; pass?: boolean; grade?: any;
  harnessError?: string; perTurn?: number[][]; costUsd?: number; costUsdTiered?: number; outputTokens?: number;
}
export interface Trip { rule: string; detail: string }

const good = (r: Rec) => !r.harnessError;
const prompt = (t: number[]) => t[0] + t[1] + t[2];
// A task's service: MCPMark's ids start with it (postgres/chinook/...); MCP-Atlas's ids name none.
export const service = (r: Rec) => (r.task.includes("/") ? r.task.split("/")[0] : "all");
// The share of an episode's prompts, from turn `from` on, that was read from the cache.
const cachedShare = (r: Rec, from: number) => {
  const late = (r.perTurn ?? []).slice(from - 1);
  return late.reduce((n, t) => n + t[1], 0) / Math.max(1, late.reduce((n, t) => n + prompt(t), 0));
};

// The upper tail of a chi-square distribution: Q(df/2, x/2), by series or continued fraction (Numerical Recipes 6.2).
export function chiSquareTail(x: number, df: number): number {
  const a = df / 2, z = x / 2;
  if (z <= 0) return 1;
  const lnGamma = (v: number) => {
    const c = [76.18009172947146, -86.50532032941677, 24.01409824083091, -1.231739572450155, 0.1208650973866179e-2, -0.5395239384953e-5];
    let y = v, s = 1.000000000190015;
    for (const k of c) s += k / ++y;
    return -(v + 5.5) + (v + 0.5) * Math.log(v + 5.5) + Math.log((2.5066282746310005 * s) / v);
  };
  if (z < a + 1) {
    let term = 1 / a, sum = term;
    for (let n = 1; n < 500 && Math.abs(term) > Math.abs(sum) * 1e-14; n++) { term *= z / (a + n); sum += term; }
    return 1 - sum * Math.exp(-z + a * Math.log(z) - lnGamma(a));
  }
  let b = z + 1 - a, c = 1e300, d = 1 / b, h = d;
  for (let n = 1; n < 500; n++) {
    const an = -n * (n - a);
    b += 2; d = an * d + b; if (Math.abs(d) < 1e-300) d = 1e-300; c = b + an / c; if (Math.abs(c) < 1e-300) c = 1e-300;
    d = 1 / d; const delta = d * c; h *= delta;
    if (Math.abs(delta - 1) < 1e-14) break;
  }
  return Math.exp(-z + a * Math.log(z) - lnGamma(a)) * h;
}

// Whether `events` (per arm) fall on the arms in proportion to `totals`: the p-value of the 2 x arms table.
export function imbalance(events: number[], totals: number[]): number {
  const E = events.reduce((a, b) => a + b, 0), N = totals.reduce((a, b) => a + b, 0);
  if (!E || E === N || totals.length < 2) return 1;
  let x = 0;
  for (const [i, n] of totals.entries()) {
    const e = (E * n) / N, f = n - e;
    x += (events[i] - e) ** 2 / e + (n - events[i] - f) ** 2 / f;
  }
  return chiSquareTail(x, totals.length - 1);
}

// The rules the newest record trips.
export function check(records: Rec[], started: number): Trip[] {
  const r = records.at(-1);
  if (!r) return [];
  const trips: Trip[] = [], mine = records.slice(started), L = LIMITS;
  const sameModel = (x: Rec) => x.model === r.model;

  // An episode that ran but has no cost or no tokens: the price or the usage mapping is wrong.
  if (good(r) && (r.turns ?? 0) > 0) {
    const first = r.perTurn?.[0];
    if (!((r.costUsdTiered ?? r.costUsd ?? 0) > 0) || !((r.outputTokens ?? 0) > 0) || !first || prompt(first) <= 0)
      trips.push({ rule: "usage", detail: `${r.model} ${r.task} ${r.arm} ran ${r.turns} turns and records cost $${r.costUsdTiered ?? r.costUsd} with ${r.outputTokens} output tokens` });
  }

  if (r.stop === "max_cost") trips.push({ rule: "cost-ceiling", detail: `${r.model} ${r.task} ${r.arm} reached the model's episode ceiling at $${(r.costUsdTiered ?? 0).toFixed(2)} after ${r.turns} turns` });

  // The prompt cache stopped working: the cost of every later turn is several times what it should be.
  const long = mine.filter((x) => sameModel(x) && good(x) && (x.perTurn?.length ?? 0) >= L.cacheTurns).slice(-L.cacheStreak);
  if (good(r) && (r.perTurn?.length ?? 0) >= L.cacheTurns && long.length === L.cacheStreak && long.every((x) => cachedShare(x, L.cacheTurns) < L.cacheShare))
    trips.push({ rule: "cache", detail: `${r.model}: the last ${L.cacheStreak} episodes read ${long.map((x) => Math.round(100 * cachedShare(x, L.cacheTurns)) + "%").join(", ")} of their prompts from the cache from turn ${L.cacheTurns} on` });

  // The arms' first requests for one task are the same task text and nearly the same instructions.
  if (good(r) && r.arm !== "tools" && r.perTurn?.[0]) {
    const group = records.filter((x) => sameModel(x) && x.task === r.task && x.rep === r.rep && x.arm !== "tools" && good(x) && x.perTurn?.[0]);
    const sizes = group.map((x) => prompt(x.perTurn![0])), lo = Math.min(...sizes), hi = Math.max(...sizes);
    if (hi > lo * L.firstRequestRatio && hi - lo > L.firstRequestTokens)
      trips.push({ rule: "first-request", detail: `${r.model} ${r.task} #${r.rep}: first prompts of ${group.map((x, i) => `${x.arm} ${sizes[i]}`).join(", ")} tokens` });
  }

  // Pilot 11's cache gate: an episode's first request should read almost nothing another episode wrote.
  if (good(r) && r.perTurn?.[0]) {
    const firsts = mine.filter((x) => sameModel(x) && x.arm === r.arm && good(x) && x.perTurn?.[0]).map((x) => x.perTurn![0]);
    const share = firsts.reduce((n, t) => n + t[1], 0) / Math.max(1, firsts.reduce((n, t) => n + prompt(t), 0));
    if (firsts.length >= L.sharedPrefixEpisodes && share >= L.sharedPrefixShare)
      trips.push({ rule: "shared-prefix", detail: `${r.model} ${r.arm}: first requests read ${(100 * share).toFixed(1)}% of their prompts from the cache over ${firsts.length} episodes` });
  }

  // One job's set-up failing fails each of its arms, and is run again on resume; failures in two jobs close
  // together are a server, a token, a rate limit or a balance, and every later episode would fail the same way.
  if (!good(r)) {
    const tail = mine.slice(-L.errorWindow).filter((x) => !good(x)), jobs = new Set(tail.map((x) => `${x.model}|${x.task}|${x.rep}`));
    if (jobs.size >= L.errorJobs)
      trips.push({ rule: "harness-errors", detail: `${tail.length} harness errors in ${jobs.size} jobs among the last ${Math.min(mine.length, L.errorWindow)} episodes; the last: ${r.harnessError!.split("\n")[0].slice(0, 200)}` });
  }

  // The harness must fail every arm alike. Stops at the turn or tool-call limit are outcomes, and are not looked at.
  for (const [what, is] of [["harness errors", (x: Rec) => !good(x)], ["refusals", (x: Rec) => good(x) && x.stop === "refusal"]] as const) {
    if (!is(r)) continue;
    const all = records.filter(sameModel), arms = [...new Set(all.map((x) => x.arm))].sort();
    const events = arms.map((a) => all.filter((x) => x.arm === a && is(x)).length), totals = arms.map((a) => all.filter((x) => x.arm === a).length);
    const p = imbalance(events, totals);
    if (events.reduce((a, b) => a + b, 0) >= L.imbalanceEvents && p < L.imbalanceP)
      trips.push({ rule: "arm-imbalance", detail: `${r.model}: ${what} by arm ${arms.map((a, i) => `${a} ${events[i]}/${totals[i]}`).join(", ")} (p = ${p.toExponential(1)})` });
  }

  // A verifier, an account reset or a model's tool calling that never works shows as a service nothing passes on.
  const graded = (x: Rec) => good(x) && !x.grade?.pending;
  if (graded(r)) {
    const firstOnes = records.filter((x) => sameModel(x) && service(x) === service(r) && graded(x));
    if (firstOnes.length === L.noPassAfter && firstOnes.every((x) => !x.pass))
      trips.push({ rule: "no-passes", detail: `${r.model}: none of its first ${L.noPassAfter} graded episodes on ${service(r)} passed` });
  }
  return trips;
}
