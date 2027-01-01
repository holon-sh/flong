// What makes the runner stop starting episodes (src/run.mts checks after every record). Each rule looks at the
// pipeline or at cost, never at which arm is ahead: pilot 11's gates (analysis/gates.py) and the faults earlier
// pilots found after the fact, checked while the run can still be stopped. A rule that fires writes a line to
// <out>/pauses.jsonl; `--ack <rule>` runs on past a rule that has been looked into.
//
import { modelOf } from "./models.mts";
import { signed } from "./servers.mts";

// `records` is every record of this benchmark's runs.jsonl, in the order written; records from `started` on were
// written by this run. A streak of errors or cold caches counts only this run's records, so a run resumed after a
// fix starts clean; a baseline (an arm's share of failures) counts all of them. The rules on passes count every
// graded record, whichever run wrote it: a run started again with the fault still there stops again.

export const LIMITS = {
  errorWindow: 50, errorJobs: 2,  // harness errors in this many (model, task, run) jobs among the last `errorWindow` records
  cacheTurns: 3, cacheShare: 0.5, cacheStreak: 3,  // episodes in a row, of a model or of one of its arms, whose requests from turn 3 on read under half of what the request before had sent from the cache
  firstRequestRatio: 1.05, firstRequestTokens: 200,  // the arms' first prompts for one task differ by more than both
  sharedPrefixEpisodes: 20, sharedPrefixShare: 0.05,  // an arm's last first requests read this share of their prompts from the cache
  noPassAfter: 10,           // a model's graded episodes on a service, this many or more, have all failed
  noPassUsual: 0.25, noPassP: 1e-4,  // (task, run) jobs in a row with no pass, too many for the service's record before them (seven at least)
  noPassAgain: 2,            // of a streak that began in an earlier run, this many jobs of this run before it stops the run again
  ungraded: 80,              // a model's episodes on a service with grades pending, and none of its episodes there graded
  ungradedUsd: 20,           // or: what its episodes with grades pending there have cost
  imbalanceEvents: 10, imbalanceP: 0.001,  // harness errors or refusals fall unevenly on the arms
};

export interface Rec {
  model: string; task: string; rep: number; arm: string; turns?: number; stop?: string; pass?: boolean; grade?: any;
  harnessError?: string; perTurn?: number[][]; costUsd?: number; costUsdTiered?: number; outputTokens?: number;
}
export interface Trip { rule: string; detail: string }

const good = (r: Rec) => !r.harnessError;
const sharedCache = (model: string) => { try { return !!modelOf(model).sharedCache; } catch { return false; } };
const prompt = (t: number[]) => t[0] + t[1] + t[2];
// A task's service: MCPMark's ids start with it (postgres/chinook/...); MCP-Atlas's ids name none.
export const service = (r: Rec) => (r.task.includes("/") ? r.task.split("/")[0] : "all");
// How much of what each request had sent the next one read back from the cache, over an episode's requests from
// turn `from` on: 1 where the cache works, 0 where it does not. Measured against the request before, not against
// the request's own prompt: a large tool result is new text no cache could hold, and as a share of the whole prompt
// it made a working cache look cold (pilot 11's Sonnet episodes on MCP-Atlas, down to 21%).
const cachedShare = (r: Rec, from: number) => {
  const turns = r.perTurn ?? [];
  let read = 0, sent = 0;
  for (let t = Math.max(1, from - 1); t < turns.length; t++) { read += turns[t][1]; sent += prompt(turns[t - 1]); }
  return read / Math.max(1, sent);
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

  // The prompt cache stopped working: the cost of every later turn is several times what it should be. Looked for
  // in the model's last episodes, and in the last episodes of the newest record's arm: a cache dead in one arm
  // only never gave three cold episodes in a row while the other arms' warm ones came between.
  if (good(r) && (r.perTurn?.length ?? 0) >= L.cacheTurns) {
    const long = mine.filter((x) => sameModel(x) && good(x) && (x.perTurn?.length ?? 0) >= L.cacheTurns);
    for (const [who, last] of [[r.model, long.slice(-L.cacheStreak)], [`${r.model} ${r.arm}`, long.filter((x) => x.arm === r.arm).slice(-L.cacheStreak)]] as const) {
      if (last.length < L.cacheStreak || !last.every((x) => cachedShare(x, L.cacheTurns) < L.cacheShare)) continue;
      trips.push({ rule: "cache", detail: `${who}: from turn ${L.cacheTurns} on, the last ${L.cacheStreak} episodes read ${last.map((x) => Math.round(100 * cachedShare(x, L.cacheTurns)) + "%").join(", ")} of what the request before had sent from the cache` });
      break;
    }
  }

  // The arms' first requests for one task are the same task text and nearly the same instructions. An arm whose
  // prompt lists every tool's signature is held to the arms with the same list.
  if (good(r) && r.arm !== "tools" && r.perTurn?.[0]) {
    const group = records.filter((x) => sameModel(x) && x.task === r.task && x.rep === r.rep && x.arm !== "tools" && signed(x.arm) === signed(r.arm) && good(x) && x.perTurn?.[0]);
    const sizes = group.map((x) => prompt(x.perTurn![0])), lo = Math.min(...sizes), hi = Math.max(...sizes);
    if (hi > lo * L.firstRequestRatio && hi - lo > L.firstRequestTokens)
      trips.push({ rule: "first-request", detail: `${r.model} ${r.task} #${r.rep}: first prompts of ${group.map((x, i) => `${x.arm} ${sizes[i]}`).join(", ")} tokens` });
  }

  // Pilot 11's cache gate: an episode's first request should read almost nothing another episode wrote. Over the
  // arm's last first requests, not all of them: a fault that starts late in a long run is not diluted by what came
  // before. Not applied to a model whose vendor takes no cache key (models.json sharedCache).
  if (good(r) && r.perTurn?.[0] && !sharedCache(r.model)) {
    const firsts = mine.filter((x) => sameModel(x) && x.arm === r.arm && good(x) && x.perTurn?.[0]).map((x) => x.perTurn![0]).slice(-L.sharedPrefixEpisodes);
    const share = firsts.reduce((n, t) => n + t[1], 0) / Math.max(1, firsts.reduce((n, t) => n + prompt(t), 0));
    if (firsts.length >= L.sharedPrefixEpisodes && share >= L.sharedPrefixShare)
      trips.push({ rule: "shared-prefix", detail: `${r.model} ${r.arm}: first requests read ${(100 * share).toFixed(1)}% of their prompts from the cache over the last ${firsts.length} episodes` });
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
  // Looked for when the newest record is a graded failure, or an answer whose grade is still to come: with grades
  // deferred (ATLAS_DEFER_JUDGE=1), what src/judge-batch.mts has graded since the last run is seen when this run
  // writes its first record. The rules count every graded record, of this run or an earlier one. Counted from this
  // run's records alone, the failures that had stopped a run became the service's usual record for the next one,
  // and a run started again without --ack went on to its end with nothing passing.
  const graded = (x: Rec) => good(x) && !x.grade?.pending, waiting = (x: Rec) => good(x) && !!x.grade?.pending;
  const here = records.map((x, i) => [x, i] as const).filter(([x]) => sameModel(x) && service(x) === service(r));
  if ((graded(r) && !r.pass) || waiting(r)) {
    const all = here.filter(([x]) => graded(x)).map(([x]) => x);
    if (all.length >= L.noPassAfter && all.every((x) => !x.pass))
      trips.push({ rule: "no-passes", detail: `${r.model}: none of its ${all.length} graded episodes on ${service(r)} passed` });
    // A service that worked and then stopped (a token that expired, an account that filled up, a rate limit):
    // its last (task, run) jobs, in a row, without one pass in any arm. How many in a row it takes depends on how
    // often a job had no pass before the streak began, taken as one in four at the least: seven in a row where
    // such jobs were rare, fourteen where they were half of all jobs. A job of this run some of whose arms have
    // not been graded yet is not counted: its pass may still come. A streak that began in an earlier run stops
    // this one once `noPassAgain` of its own jobs have joined it, so a run started after a fix is not stopped by
    // one job that fails for its own reasons; with grades deferred, where this run's jobs have no grades yet, at once.
    else {
      const jobs = new Map<string, { pass: boolean; first: number; n: number }>();
      for (const [x, i] of here) if (graded(x)) {
        const k = `${x.task}|${x.rep}`, j = jobs.get(k) ?? { pass: false, first: i, n: 0 };
        jobs.set(k, { pass: j.pass || !!x.pass, first: j.first, n: j.n + 1 });
      }
      const arms = Math.max(0, ...[...jobs.values()].filter((j) => j.first >= started).map((j) => j.n));
      const order = [...jobs.values()].filter((j) => j.pass || j.first < started || j.n === arms);
      let streak = 0, fresh = 0;
      while (streak < order.length && !order[order.length - 1 - streak].pass) { if (order[order.length - 1 - streak].first >= started) fresh++; streak++; }
      const before = order.slice(0, order.length - streak), usual = Math.max(L.noPassUsual, (before.filter((j) => !j.pass).length + 1) / (before.length + 2));
      if (streak && usual ** streak < L.noPassP && (waiting(r) || fresh >= Math.min(streak, L.noPassAgain)))
        trips.push({ rule: "no-passes", detail: `${r.model}: no pass in its last ${streak} jobs on ${service(r)}, where ${before.filter((j) => !j.pass).length} of the ${before.length} jobs before them had none` });
    }
  }
  // With grades deferred, a model that answers nothing right is seen only when its answers are graded. A model's
  // first episodes on a service are to be graded (src/judge-batch.mts) before the rest are run, and after that
  // whatever has been run since, each time it has cost `ungradedUsd`. Looked for once only, a run whose answers
  // had all begun to fail after the first grading went on to its end.
  if (waiting(r)) {
    const open = here.filter(([x]) => waiting(x)).map(([x]) => x), cost = open.reduce((n, x) => n + (x.costUsdTiered ?? x.costUsd ?? 0), 0);
    if (cost >= L.ungradedUsd)
      trips.push({ rule: "ungraded", detail: `${r.model}: ${open.length} episodes on ${service(r)}, which cost $${cost.toFixed(2)}, have no grade yet; grade them (src/judge-batch.mts) before running more` });
    else if (open.length >= L.ungraded && !here.some(([x]) => graded(x)))
      trips.push({ rule: "ungraded", detail: `${r.model}: ${open.length} episodes on ${service(r)} and none graded yet; grade them (src/judge-batch.mts) before running more` });
  }
  return trips;
}
