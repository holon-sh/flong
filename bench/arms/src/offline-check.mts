// Checks of the harness's cost, guard and vendor code that call no model and cost nothing. Run it before any paid
// run, and after any change to models.json, src/agent.mts, src/openai-agent.mts or src/tripwires.mts:
//
//   node src/offline-check.mts
//
//   1. models.json reproduces the cost of every stored record that keeps its per-request usage.
//   2. A model that is not listed, or has no price, cannot run; reasoning effort: the levels each model takes, where
//      a level goes in its request, and which level each (model, task, run) gets; what a results folder has cost.
//   3. The tripwires stay quiet over the stored pilots replayed in order, and each fires on the fault it is for.
//   4. Each vendor's client, against a stand-in server on this machine: the requests it sends, the usage and cost it
//      records, what it does with unreadable arguments, a response without usage and a conversation too long for
//      the model, and the episode ceiling.
//   5. The runner itself (src/run.mts on src/bench-selfcheck.mts) against the same server: what a record keeps, a
//      tripwire stopping the run and --ack resuming it, the spend guard with judging counted, a command with a
//      mistake in it, a second runner on the same folder, and an episode that fails every time; the signature arms'
//      prompts and workspaces against flong-next's and raw's. Needs a built flong, as any run does.
//   6. The judge scripts (src/judge-batch.mts, src/judge-second.mts) against a stand-in for both batch APIs: each
//      answer graded once by the judge its record names, the records file's lock, and the cap.
//   7. MCP-Atlas's judge on sessions (src/session-relay.mts judge, src/judge-session.mts, session-run/judge_apply.py),
//      with this process answering in a session's place and writing the transcripts a session would leave: what a
//      session is shown, an answer that is not the JSON asked for, which grades are written and which answers stay
//      pending, and the episode brief. Needs python3, as the session runs do.

import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";

const here = import.meta.dirname;
let failed = 0;
const section = (name: string) => console.log(`\n${name}`);
const ok = (what: string, fn: () => void) => {
  try { fn(); console.log(`  ok    ${what}`); } catch (e) { failed++; console.log(`  FAIL  ${what}\n        ${String((e as Error).message).split("\n").slice(0, 6).join("\n        ")}`); }
};

// The stand-in vendor: answers each request with the next reply of the script for its path.
const seen: { path: string; body: any; auth?: string }[] = [];
let script: (n: number, body: any) => any = () => ({});
const server = http.createServer((req, res) => {
  let data = "";
  req.on("data", (c) => (data += c));
  req.on("end", () => {
    const body = JSON.parse(data);
    seen.push({ path: req.url!, body, auth: req.headers.authorization });
    res.setHeader("content-type", "application/json");
    const { __status, ...reply } = script(seen.length, body);  // __status: the HTTP status of a refused request
    res.statusCode = __status ?? 200;
    res.end(JSON.stringify(reply));
  });
});
await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${(server.address() as any).port}`;
Object.assign(process.env, { OPENAI_BASE_URL: base, ZAI_BASE_URL: base, TOGETHER_BASE_URL: base, OPENAI_API_KEY: "test-openai", ZAI_API_KEY: "test-zai", TOGETHER_API_KEY: "test-together", OPENAI_AGENT_RETRIES: "0" });

const { modelOf, turnCost, pricedAsOf, reasoning, effortOf, isolatedCost, recordedEffort } = await import("./models.mts");
const { budget, spent, total, since, judgeUsd } = await import("./spend.mts");
const { lockFile } = await import("./lock.mts");
const { check, imbalance, chiSquareTail, LIMITS } = await import("./tripwires.mts");
const { runEpisode, overflowed } = await import("./agent.mts");
const { openaiClient } = await import("./openai-agent.mts");

section(`1. models.json (${pricedAsOf}) against stored records`);
const results = path.resolve(here, "../results");
const runFiles = fs.readdirSync(results).flatMap((d) => (fs.statSync(path.join(results, d)).isDirectory() ? fs.readdirSync(path.join(results, d)).map((b) => path.join(results, d, b, "runs.jsonl")) : [])).filter((f) => fs.existsSync(f));
const load = (f: string) => fs.readFileSync(f, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
let checked = 0;
const off: string[] = [];
for (const f of runFiles) for (const r of load(f)) {
  if (!r.perTurn?.length || r.costUsdTiered === undefined) continue;
  const m = modelOf(r.model);
  const flat = r.perTurn.reduce((n: number, t: number[]) => n + turnCost(m, t, false), 0), billed = r.perTurn.reduce((n: number, t: number[]) => n + turnCost(m, t), 0);
  checked++;
  if (Math.abs(flat - r.costUsd) > 1e-9 * Math.max(1, r.costUsd) || Math.abs(billed - r.costUsdTiered) > 1e-9 * Math.max(1, r.costUsdTiered)) off.push(`${path.relative(results, f)} ${r.model} ${r.task} ${r.arm}: recorded ${r.costUsd}/${r.costUsdTiered}, now ${flat}/${billed}`);
}
ok(`${checked} records in ${runFiles.length} files re-price to the cost they recorded`, () => { assert.ok(checked > 1000); assert.deepEqual(off.slice(0, 5), []); });

section("2. models that cannot run");
ok("a model that is not listed is an error", () => assert.throws(() => modelOf("gpt-9"), /not in models\.json/));
ok("every listed model has four prices, a provider and an episode ceiling", () => {
  for (const name of Object.keys(JSON.parse(fs.readFileSync(path.resolve(here, "../models.json"), "utf8")).models)) assert.ok(turnCost(modelOf(name), [1e6, 1e6, 1e6, 1e6]) > 0, name);
});
ok("a long prompt takes the long-prompt price, whole request", () => {
  assert.equal(turnCost(modelOf("claude-haiku-5-5"), [0, 100_001, 0, 1000]), (100_001 * 0.05 + 1000 * 2.5) / 1e6);
  assert.equal(turnCost(modelOf("gpt-6.2-sol"), [272_001, 0, 0, 1000]), (272_001 * 4 + 1000 * 15) / 1e6);
  assert.equal(turnCost(modelOf("gpt-6.2-sol"), [272_000, 0, 0, 1000]), (272_000 * 2 + 1000 * 10) / 1e6);
});

section("2b. reasoning effort, and what a folder has cost");
ok("a model takes only the levels models.json lists for it", () => {
  assert.throws(() => reasoning(modelOf("glm-5.4"), "medium"), /glm-5\.4 takes reasoning effort low, high, max, not "medium"/);
  assert.throws(() => reasoning(modelOf("deepseek-v4.1-flash"), "medium"), /takes reasoning effort/);
  assert.throws(() => reasoning(modelOf("claude-opus-5-5"), "none"), /takes reasoning effort/);
  for (const name of ["claude-haiku-5-5", "claude-sonnet-5-5", "claude-opus-5-5", "gpt-6.2-sol", "glm-5.4", "deepseek-v4.1-flash"]) for (const e of ["low", "high"]) reasoning(modelOf(name), e);
});
ok("the level goes where each vendor takes it", () => {
  assert.deepEqual(reasoning(modelOf("claude-haiku-5-5"), "low"), { effort: "low" });
  assert.deepEqual(reasoning(modelOf("gpt-6.2-sol"), "high"), { reasoning: { effort: "high" } });
  assert.deepEqual(reasoning(modelOf("glm-5.4"), "low"), { reasoning_effort: "low" });
  assert.deepEqual(reasoning(modelOf("deepseek-v4.1-flash"), "high"), { reasoning_effort: "high" });
  assert.deepEqual(modelOf("gpt-6.2-sol").request, {});  // the model's entry is not written to
});
const taskIds = Array.from({ length: 337 }, (_, i) => `service${i % 7}/task-${i}`);
ok("one run and two levels: the tasks are split about evenly, the same way every time, differently for each model", () => {
  const split = (model: string) => taskIds.map((t) => effortOf(["low", "high"], model, t, 0));
  for (const model of ["glm-5.4", "claude-sonnet-5-5", "gpt-6.2-sol", "claude-opus-5-5"]) {
    const low = split(model).filter((e) => e === "low").length;
    assert.ok(low > 337 / 2 - 28 && low < 337 / 2 + 28, `${model}: ${low} of 337 at low`);  // three standard deviations
    assert.deepEqual(split(model), split(model));
  }
  const same = split("glm-5.4").filter((e, i) => e === split("claude-opus-5-5")[i]).length;
  assert.ok(same > 337 / 2 - 28 && same < 337 / 2 + 28, `${same} tasks at the same level for two models`);
});
ok("as many runs as levels: every task runs at every level, in an order its name fixes", () => {
  const haiku = ["low", "high", "medium", "low", "high"];
  const starts = new Set<number>();
  for (const t of taskIds) {
    const levels = [0, 1, 2, 3, 4].map((rep) => effortOf(haiku, "claude-haiku-5-5", t, rep));
    assert.deepEqual([...levels].sort(), ["high", "high", "low", "low", "medium"]);
    starts.add(levels.indexOf("medium"));
    const four = [0, 1, 2, 3].map((rep) => effortOf(["low", "high"], "deepseek-v4.1-flash", t, rep));
    assert.equal(four.filter((e) => e === "low").length, 2);
  }
  assert.equal(starts.size, 5);  // the medium run is not always the same run
  assert.equal(effortOf(["medium"], "claude-haiku-5-5", "any/task", 3), "medium");
});
ok("the study's one-run models: one level for every task, medium on Sonnet, GPT and Opus and high on GLM, which has no medium", () => {
  for (const m of ["claude-sonnet-5-5", "gpt-6.2-sol", "claude-opus-5-5"]) {
    reasoning(modelOf(m), "medium");
    for (const t of taskIds) assert.equal(effortOf(["medium"], m, t, 0), "medium");
  }
  reasoning(modelOf("glm-5.4"), "high");
  for (const t of taskIds) assert.equal(effortOf(["high"], "glm-5.4", t, 0), "high");
});
ok("a stored record's level is read from its effort, or from the reasoning setting older records kept", () => {
  assert.equal(recordedEffort({ effort: "low", request: { reasoning_effort: "low" } }), "low");
  assert.equal(recordedEffort({ request: { effort: "medium" } }), "medium");
  assert.equal(recordedEffort({ request: { reasoning: { effort: "high" } } }), "high");
  assert.equal(recordedEffort({ request: {} }), undefined);
});
ok("the isolated cost prices what a first request read from the cache as written by the episode itself", () => {
  const haiku = modelOf("claude-haiku-5-5"), glm = modelOf("glm-5.4");
  const own = [[4, 0, 1100, 60], [2, 1100, 200, 90]], shared = [[4, 900, 200, 60], [2, 1100, 200, 90]];
  assert.equal(isolatedCost(haiku, own), own.reduce((n, t) => n + turnCost(haiku, t), 0));
  assert.ok(Math.abs(isolatedCost(haiku, shared) - isolatedCost(haiku, own)) < 1e-12);
  assert.ok(Math.abs(isolatedCost(glm, [[100, 1100, 0, 60]]) - (1200 * 1.4 + 60 * 4.4) / 1e6) < 1e-12);
});
ok("BUDGET_USD is a number of dollars or an error", () => {
  assert.equal(budget(undefined), Infinity); assert.equal(budget("25"), 25); assert.equal(budget("0.002"), 0.002);
  for (const bad of ["$0.002", "0.002 USD", "0,002", "", "0", "-5", "ten"]) assert.throws(() => budget(bad), /BUDGET_USD is/, bad);
});
ok("BUDGET_USD in any form but plain digits is refused, Infinity included", () => {
  for (const bad of ["Infinity", "1e999", "0x19", "1e9", "25e0", "NaN"]) assert.throws(() => budget(bad), /BUDGET_USD is/, bad);
  assert.equal(budget(" 25"), 25); assert.equal(budget("25\n"), 25);
});
ok("BUDGET_SINCE is read as an instant, whatever form it is written in", () => {
  assert.equal(since(""), ""); assert.equal(since("2026-12-10T07:27:09+14:00"), "2026-12-09T17:27:09.000Z"); assert.equal(since("Wed, 09 Dec 2026 17:27:09 GMT"), "2026-12-09T17:27:09.000Z");
  assert.throws(() => since("soon"), /BUDGET_SINCE is/);
  const root = path.join(results, "pilot-v11"), all = spent(root).agent;
  for (const early of ["December 1, 2000", "2000-01-01T09:00:00+09:00", "Sat Jan 1 00:00:00 2000 +0000"]) assert.ok(Math.abs(spent(root, since(early)).agent - all) < 1e-9, early);
  for (const late of ["December 1, 2098", "2098-01-01T09:00:00+09:00"]) assert.equal(spent(root, since(late)).agent, 0, late);
});
ok("an answer not yet graded holds back what its judge will charge, whichever benchmark's records are beside it", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "offline-check-held-"));
  fs.mkdirSync(path.join(root, "atlas-all")); fs.mkdirSync(path.join(root, "mcpmark"));
  const wait = (judge?: string) => ({ costUsdTiered: 0.1, grade: { judge, pending: true } });
  fs.writeFileSync(path.join(root, "atlas-all", "runs.jsonl"), [wait("gemini-3.1-pro-preview"), wait("claude-sonnet-5-5"), wait("claude-opus-5-5"), { ...wait(), harnessError: "x" }].map((r) => JSON.stringify(r)).join("\n") + "\n");
  fs.writeFileSync(path.join(root, "mcpmark", "runs.jsonl"), JSON.stringify({ costUsdTiered: 0.3, pass: true }) + "\n");
  const s = spent(root);
  assert.equal(s.pending, 3); assert.ok(Math.abs(s.held - (0.0079 + 0.0071 + 0.0142)) < 1e-12); assert.ok(Math.abs(total(s) - 0.7 - s.held) < 1e-12);
  assert.equal(judgeUsd("gemini-3.1-pro-preview"), 0.0079); assert.equal(judgeUsd("claude-opus-5-5"), 2 * judgeUsd("claude-sonnet-5-5"));
  fs.rmSync(root, { recursive: true });
});
ok("a records file's lock goes to one holder and names it; a finished holder's lock is taken over by one process at a time", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "offline-check-lock-")), file = path.join(dir, "runs.jsonl"), lock = file + ".lock";
  const release = lockFile(file, "run.mts");
  assert.equal(fs.readFileSync(lock, "utf8"), `${process.pid} run.mts`);
  assert.throws(() => lockFile(file, "judge-batch.mts"), new RegExp(`run\\.mts \\(pid ${process.pid}\\) is working on`));
  release(); assert.ok(!fs.existsSync(lock));
  fs.writeFileSync(lock, "999999999 run.mts");       // a holder that is gone,
  fs.writeFileSync(lock + ".takeover", "1");         // and another starter in the middle of taking its lock over
  assert.throws(() => lockFile(file, "run.mts"), /taking over the lock/);
  assert.equal(fs.readFileSync(lock, "utf8"), "999999999 run.mts");
  fs.rmSync(lock + ".takeover");
  const again = lockFile(file, "run.mts");
  assert.equal(fs.readFileSync(lock, "utf8"), `${process.pid} run.mts`); assert.ok(!fs.existsSync(lock + ".takeover"));
  again(); fs.writeFileSync(lock, "");                // a lock being written this instant
  assert.throws(() => lockFile(file, "run.mts"), /is working on/);
  fs.rmSync(dir, { recursive: true });
});
ok("what pilot 11 cost counts both judges: each MCP-Atlas answer's first judge, and the second judge's file", () => {
  const root = path.join(results, "pilot-v11"), s = spent(root);
  const runs = fs.readdirSync(root).map((d) => path.join(root, d, "runs.jsonl")).filter((f) => fs.existsSync(f)).flatMap(load);
  const agent = runs.reduce((n, r) => n + (r.costUsdTiered ?? r.costUsd ?? 0), 0), first = runs.reduce((n, r) => n + (r.grade?.judgeUsd ?? 0), 0);
  const second = load(path.join(root, "judge-mcpatlas.jsonl")).reduce((n, r) => n + r.usd, 0);
  assert.ok(agent > 20 && first > 4.9 && second > 5.5, `agent ${agent}, first judge ${first}, second judge ${second}`);
  assert.ok(Math.abs(s.agent - agent) < 1e-9); assert.ok(Math.abs(s.judge - first - second) < 1e-9); assert.ok(Math.abs(total(s) - agent - first - second) < 1e-9);
  assert.equal(s.pending, 0); assert.equal(s.held, 0); assert.equal(spent(root, "2099-01-01").agent, 0);
});

section("3. tripwires");
ok("chi-square tail matches known values", () => {
  assert.ok(Math.abs(chiSquareTail(3.841, 1) - 0.05) < 1e-3); assert.ok(Math.abs(chiSquareTail(11.345, 3) - 0.01) < 1e-4); assert.ok(Math.abs(chiSquareTail(30, 3) - 1.38e-6) < 1e-7);
  assert.ok(imbalance([10, 0, 0, 0], [100, 100, 100, 100]) < 1e-5); assert.ok(imbalance([3, 2, 3, 2], [100, 100, 100, 100]) > 0.5);
});
// Pilot 11 was clean. Pilot 12 was not, and nothing stopped it: six second runs of a task started within the
// cache's lifetime of the first and read its prompt (up to 16,621 tokens) from the cache. (Its one failed set-up,
// which failed both arms of one job, is not enough to stop a run.)
const replay = (f: string) => {
  const rs = load(f), rules = new Set<string>();
  for (let n = 1; n <= rs.length; n++) for (const t of check(rs.slice(0, n), 0)) rules.add(t.rule);
  return { n: rs.length, rules: [...rules].sort() };
};
for (const f of runFiles.filter((f) => f.includes("pilot-v11/"))) ok(`quiet over ${path.relative(results, f)} replayed in order (${replay(f).n} records)`, () => assert.deepEqual(replay(f).rules, []));
for (const f of runFiles.filter((f) => f.includes("pilot-v12/"))) ok(`${path.relative(results, f)} replayed in order trips on its known fault`, () => assert.deepEqual(replay(f).rules, ["shared-prefix"]));
const rec = (over: object = {}) => ({ model: "claude-haiku-5-5", task: "postgres/a/b", rep: 0, arm: "raw", turns: 4, stop: "answered", pass: true, costUsd: 0.01, costUsdTiered: 0.01, outputTokens: 500, perTurn: [[4, 0, 1100, 60], [2, 1100, 200, 90], [2, 1300, 300, 150], [2, 1600, 100, 200]], ...over });
const fires = (rule: string, rs: any[], started = 0) => ok(`${rule} fires`, () => assert.deepEqual(check(rs, started).map((t) => t.rule), [rule]));
ok("a healthy record trips nothing", () => assert.deepEqual(check([rec()], 0), []));
fires("usage", [rec({ costUsd: 0, costUsdTiered: 0 })]);
fires("cost-ceiling", [rec({ stop: "max_cost", costUsdTiered: 1 })]);
const cold = [[1500, 0, 0, 60], [1700, 0, 0, 90], [2000, 0, 0, 150], [2300, 0, 0, 200]];
fires("cache", [rec({ perTurn: cold, task: "t/1" }), rec({ perTurn: cold, task: "t/2" }), rec({ perTurn: cold, task: "t/3" })]);
ok("cache stays quiet where each request reads back all the request before had sent and then adds a large tool result", () => {
  const big = [[4, 0, 1100, 60], [2, 1100, 3000, 90], [2, 4100, 40_000, 150], [2, 44_100, 60_000, 200]];  // 9% and 42% of the prompts of turns 3 and 4 are cache reads
  assert.deepEqual(check([1, 2, 3].map((i) => rec({ task: `t/${i}`, perTurn: big })), 0), []);
});
ok("cache stays quiet over pilot 11's episodes whose late prompts are under half cache reads, three in a row", () => {
  const share = (r: any) => { const late = r.perTurn.slice(2); return late.reduce((n: number, t: number[]) => n + t[1], 0) / Math.max(1, late.reduce((n: number, t: number[]) => n + t[0] + t[1] + t[2], 0)); };
  const low = runFiles.filter((f) => f.includes("pilot-v11/")).flatMap(load).filter((r) => !r.harnessError && (r.perTurn?.length ?? 0) >= 3 && share(r) < 0.5);
  assert.ok(low.length >= 3, `${low.length} such episodes`);
  for (let i = 0; i + 3 <= low.length; i += 3) assert.deepEqual(check(low.slice(i, i + 3).map((r) => ({ ...r, model: "claude-sonnet-5-5", arm: "raw" })), 0).filter((t) => t.rule === "cache"), []);
});
ok("cache does not fire on two cold episodes and a warm one", () => assert.deepEqual(check([rec({ perTurn: cold, task: "t/1" }), rec({ perTurn: cold, task: "t/2" }), rec({ task: "t/3" })], 0), []));
const four = ["raw", "raw-compact", "flong-next-full", "flong-next"];
const firstTrip = (rs: any[], started = 0) => { for (let n = started + 1; n <= rs.length; n++) { const t = check(rs.slice(0, n), started); if (t.length) return { at: n, rules: t.map((x) => x.rule), detail: t[0].detail }; } return undefined; };
ok("cache fires when it is dead in one arm only, at that arm's third episode", () => {
  const coldSameSize = [[1104, 0, 0, 60], [1302, 0, 0, 90], [1602, 0, 0, 150], [1702, 0, 0, 200]];  // the first prompt is as long as a warm one
  const rs = Array.from({ length: 40 }, (_, i) => rec({ task: `t/${i >> 2}`, arm: four[i % 4], ...(i % 4 === 0 ? { perTurn: coldSameSize } : {}) }));
  const trip = firstTrip(rs)!;
  assert.deepEqual(trip.rules, ["cache"]); assert.equal(trip.at, 9); assert.match(trip.detail, /claude-haiku-5-5 raw:/);
});
// The study runs two clients, raw and flong-next. The rules take whatever clients the records have; these hold them to that.
const pair = ["raw", "flong-next"];
ok("with the study's two clients, cache fires when it is dead in one only, at that client's third episode", () => {
  const coldSameSize = [[1104, 0, 0, 60], [1302, 0, 0, 90], [1602, 0, 0, 150], [1702, 0, 0, 200]];
  const trip = firstTrip(Array.from({ length: 40 }, (_, i) => rec({ task: `t/${i >> 1}`, arm: pair[i % 2], ...(i % 2 === 0 ? { perTurn: coldSameSize } : {}) })))!;
  assert.deepEqual(trip.rules, ["cache"]); assert.equal(trip.at, 5); assert.match(trip.detail, /claude-haiku-5-5 raw:/);
});
ok("with two clients, arm-imbalance fires on refusals that fall on one of them", () => {
  const rs = [...Array.from({ length: 160 }, (_, i) => rec({ task: `t/${i}`, arm: pair[i % 2] })), ...Array.from({ length: 12 }, (_, i) => rec({ task: `t/r${i}`, arm: "flong-next", stop: "refusal", pass: false }))];
  assert.deepEqual(check(rs, 172 - 1).map((t) => t.rule), ["arm-imbalance"]);
});
ok("with two clients, no-passes fires on a service that worked and then stopped: 3 jobs with passes, then none", () => {
  const trip = firstTrip(Array.from({ length: 200 }, (_, i) => rec({ task: `github/t/${i >> 1}`, arm: pair[i % 2], pass: i >> 1 < 3 && i % 2 === 0 })))!;
  assert.deepEqual(trip.rules, ["no-passes"]); assert.equal(trip.at, 2 * (3 + 7));
});
ok("with two clients, no-passes stays quiet on a hard service: half the jobs with no pass, six in a row at a time", () =>
  assert.equal(firstTrip(Array.from({ length: 240 }, (_, i) => rec({ task: `github/t/${i >> 1}`, arm: pair[i % 2], pass: (i >> 1) % 12 < 6 && i % 2 === 1 }))), undefined));
for (const f of runFiles.filter((f) => f.includes("pilot-v11/"))) ok(`quiet over the two clients' episodes of ${path.relative(results, f)}, replayed in order`, () => {
  const rs = load(f).filter((r) => pair.includes(r.arm));
  assert.ok(rs.length >= 300, `${rs.length} records`); assert.equal(firstTrip(rs), undefined);
});
fires("first-request", [rec(), rec({ arm: "flong-next", perTurn: [[4, 0, 2400, 60], [2, 2400, 200, 90]] })]);
// An arm whose prompt lists every tool's signature has a longer first prompt by design: it is held to the arms with the same list.
const listedTurns = [[4, 0, 1900, 60], [2, 1900, 200, 90]];
ok("first-request stays quiet when flong-next-sigs's first prompt is longer than flong-next's by its list", () => assert.deepEqual(check([rec({ arm: "flong-next" }), rec({ arm: "flong-next-sigs", perTurn: listedTurns })], 0), []));
ok("first-request fires when the two arms with the list differ", () => assert.deepEqual(check([rec({ arm: "raw-sigs", perTurn: listedTurns }), rec({ arm: "flong-next-sigs", perTurn: [[4, 0, 2400, 60], [2, 2400, 200, 90]] })], 0).map((t) => t.rule), ["first-request"]));
const sharedTurns = [[4, 900, 200, 60], [2, 1100, 200, 90], [2, 1300, 300, 150]];
fires("shared-prefix", Array.from({ length: LIMITS.sharedPrefixEpisodes }, (_, i) => rec({ task: `t/${i}`, perTurn: sharedTurns })));
ok("shared-prefix fires on a fault that starts after 800 clean episodes of the same arm", () => {
  const rs = [...Array.from({ length: 800 }, (_, i) => rec({ task: `t/${i}` })), ...Array.from({ length: 6 }, (_, i) => rec({ task: `u/${i}`, perTurn: sharedTurns }))];
  assert.deepEqual(firstTrip(rs)?.rules, ["shared-prefix"]);
});
ok("shared-prefix is not applied to a model whose vendor takes no cache key (glm-5.4)", () => assert.equal(firstTrip(Array.from({ length: 60 }, (_, i) => rec({ model: "glm-5.4", task: `t/${i}`, perTurn: sharedTurns }))), undefined));
const broken = (i: number) => rec({ task: `t/${i}`, arm: ["raw", "raw-compact", "flong-next-full", "flong-next"][i % 4], harnessError: "server gone", turns: 0, perTurn: [], pass: false });
fires("harness-errors", [broken(0), broken(1)]);
ok("one job failing in every arm is not enough", () => assert.deepEqual(check([0, 1, 2, 3].map((i) => ({ ...broken(i), task: "t/0" })), 0), []));
ok("harness errors before this run started do not count", () => assert.deepEqual(check([broken(0), broken(1), rec({ task: "t/9" }), broken(2)], 2), []));
fires("arm-imbalance", [...Array.from({ length: 160 }, (_, i) => rec({ task: `t/${i}`, arm: ["raw", "raw-compact", "flong-next-full", "flong-next"][i % 4] })), ...Array.from({ length: 12 }, (_, i) => rec({ task: `t/r${i}`, arm: "flong-next", stop: "refusal", pass: false }))], 172 - 1);
fires("no-passes", Array.from({ length: LIMITS.noPassAfter }, (_, i) => rec({ task: `notion/x/${i}`, pass: false })));
ok("no-passes waits for grades that are pending", () => assert.deepEqual(check(Array.from({ length: LIMITS.noPassAfter }, (_, i) => rec({ task: `notion/x/${i}`, pass: false, grade: { pending: true } })), 0), []));
const jobsOf = (n: number, pass: (job: number, arm: number) => boolean, over: object = {}) => Array.from({ length: n * 4 }, (_, i) => rec({ task: `github/t/${i >> 2}`, arm: four[i % 4], pass: pass(i >> 2, i % 4), ...over }));
ok("no-passes fires on a service that worked and then stopped: 3 jobs with passes, then none", () => {
  const trip = firstTrip(jobsOf(100, (job, arm) => job < 3 && arm % 2 === 0))!;
  assert.deepEqual(trip.rules, ["no-passes"]); assert.equal(trip.at, 4 * (3 + 7));
});
ok("no-passes fires at the seventh job in a row where one job in ten had no pass before", () => {
  const trip = firstTrip(jobsOf(60, (job) => job < 40 ? job % 10 !== 0 : false))!;
  assert.deepEqual(trip.rules, ["no-passes"]); assert.equal(trip.at, 4 * 47);
});
ok("no-passes stays quiet on a hard service: half the jobs with no pass, six in a row at a time", () => assert.equal(firstTrip(jobsOf(120, (job, arm) => job % 12 < 6 && arm === 1)), undefined));
ok("no-passes fires on a resumed run whose service has stopped, whatever arms the earlier records had", () => {
  const earlier = [...jobsOf(30, (job) => job % 10 !== 0), ...Array.from({ length: 30 }, (_, i) => rec({ task: `github/t/${i}`, arm: "tools" }))];
  const rs = [...earlier, ...jobsOf(20, () => false).map((r) => ({ ...r, rep: 1 }))];
  const trip = firstTrip(rs, earlier.length)!;
  assert.deepEqual(trip.rules, ["no-passes"]); assert.equal(trip.at, earlier.length + 4 * 7);
});
ok("no-passes fires again at the first failed episode of a run started again with nothing passing", () => {
  const rs = Array.from({ length: 30 }, (_, i) => rec({ task: `notion/x/${i}`, pass: false }));
  assert.equal(firstTrip(rs, LIMITS.noPassAfter)?.at, LIMITS.noPassAfter + 1);
});
ok("a streak that stopped one run stops the next at its second job without a pass", () => {
  const rs = jobsOf(80, (job) => job < 40 ? job % 10 !== 0 : false), stopped = 4 * 47;  // where the first run stopped
  const trip = firstTrip(rs, stopped)!;
  assert.deepEqual(trip.rules, ["no-passes"]); assert.equal(trip.at, stopped + 4 * LIMITS.noPassAgain);
});
ok("after a fix, one job that fails for its own reasons does not stop the run again", () => {
  assert.equal(firstTrip(jobsOf(80, (job) => job < 40 ? job % 10 !== 0 : job >= 48), 4 * 47), undefined);
});
ok("no-passes does not count a streak from before this run started", () => { const rs = jobsOf(60, (job) => job < 40 ? job % 10 !== 0 : job >= 50); assert.equal(firstTrip(rs, 4 * 50), undefined); });
ok("ungraded fires once a model has 80 episodes on a service and no grade", () => {
  const trip = firstTrip(jobsOf(40, () => false, { grade: { pending: true } }))!;
  assert.deepEqual(trip.rules, ["ungraded"]); assert.equal(trip.at, LIMITS.ungraded);
});
const pendingJobs = (n: number, usd = 0.01) => jobsOf(n, () => false, { grade: { pending: true }, costUsdTiered: usd }).map((r) => ({ ...r, task: "github/u/" + r.task }));
ok("with grades deferred, a streak graded since the last run stops the next run at its first record", () => {
  const earlier = [...jobsOf(20, () => true), ...jobsOf(8, () => false).map((r) => ({ ...r, rep: 1 }))];
  const trip = firstTrip([...earlier, ...pendingJobs(5)], earlier.length)!;
  assert.deepEqual(trip.rules, ["no-passes"]); assert.equal(trip.at, earlier.length + 1);
});
ok("with grades deferred, a model whose graded answers all failed is stopped at its next record", () => {
  const earlier = jobsOf(20, () => false);
  const trip = firstTrip([...earlier, ...pendingJobs(5)], earlier.length)!;
  assert.deepEqual(trip.rules, ["no-passes"]); assert.equal(trip.at, earlier.length + 1);
});
ok("ungraded fires again once the answers run since the last grading have cost $20", () => {
  const earlier = jobsOf(20, () => true);
  const trip = firstTrip([...earlier, ...pendingJobs(100, 0.125)], earlier.length)!;
  assert.deepEqual(trip.rules, ["ungraded"]); assert.equal(trip.at, earlier.length + 160); assert.match(trip.detail, /which cost \$20\.00/);
});
ok("ungraded stays quiet once some of the model's episodes on the service are graded", () => assert.equal(firstTrip([...jobsOf(5, () => true), ...jobsOf(40, () => false, { grade: { pending: true } }).map((r) => ({ ...r, task: "github/u/" + r.task }))]), undefined));

section("4. vendor clients against a stand-in server");
const workspace = fs.mkdtempSync(path.join(os.tmpdir(), "offline-check-"));
fs.mkdirSync(path.join(workspace, "servers"));
const episode = (model: string, over: object = {}) => {
  seen.length = 0;
  return runEpisode({ client: openaiClient() as any, model, arm: "raw", system: "You are a careful agent.", prompt: "List the workspace, then say done.", servers: [], workspace, maxTurns: 20, maxTokens: 4096, effort: "high", ...over });
};
const close = (a: number, b: number) => assert.ok(Math.abs(a - b) < 1e-12, `${a} is not ${b}`);

// Chat completions (Z.ai, Together): a call with reasoning text, a call with unreadable arguments, then the answer.
const chatUsage = [{ prompt_tokens: 1200, completion_tokens: 50, prompt_tokens_details: { cached_tokens: 0 } }, { prompt_tokens: 1400, completion_tokens: 60, prompt_tokens_details: { cached_tokens: 1200 } }, { prompt_tokens: 1600, completion_tokens: 70, cached_tokens: 1400 }];
const chat = (n: number) => ({
  usage: chatUsage[n - 1],
  choices: [n === 1 ? { finish_reason: "tool_calls", message: { role: "assistant", content: "", reasoning_content: "first I look", tool_calls: [{ id: "call_a", type: "function", function: { name: "list_workspace", arguments: "{\"path\": \".\"}" } }] } }
    : n === 2 ? { finish_reason: "tool_calls", message: { role: "assistant", content: null, reasoning: "then I read", tool_calls: [{ id: "call_b", type: "function", function: { name: "read_workspace_file", arguments: "{\"path\": " } }] } }
    : { finish_reason: "stop", message: { role: "assistant", content: "done" } }],
});
for (const [model, apiModel, sheet] of [["glm-5.4", "glm-5.4", { in: 1.4, read: 0.26, out: 4.4 }], ["deepseek-v4.1-flash", "deepseek-ai/DeepSeek-V4.1-Flash-1017", { in: 0.3, read: 0.006, out: 1.2 }]] as const) {
  script = chat;
  const ep = await episode(model), reqs = seen.map((s) => s.body);
  ok(`${model}: three turns, answered, usage and cost as its price sheet gives`, () => {
    assert.equal(ep.stop, "answered"); assert.equal(ep.finalText, "done"); assert.equal(ep.error, undefined);
    assert.deepEqual(ep.perTurn, [[1200, 0, 0, 50], [200, 1200, 0, 60], [200, 1400, 0, 70]]);
    close(ep.costUsdTiered, (1600 * sheet.in + 2600 * sheet.read + 180 * sheet.out) / 1e6);
    assert.deepEqual(ep.rawUsage, chatUsage); assert.equal(ep.perTurnMs.length, 3);
    assert.equal(ep.toolTurns, 2); assert.equal(ep.failedTurns, 1);  // the second call's arguments were unreadable
  });
  ok(`${model}: requests carry the vendor's model id, the episode's reasoning effort, the tools and the key`, () => {
    assert.ok(seen.every((s) => s.path === "/chat/completions" && s.auth === `Bearer test-${modelOf(model).provider}`));
    assert.ok(reqs.every((b) => b.model === apiModel && b.max_tokens === 4096 && b.tools.length === 3 && b.tools[0].function.name === "execute" && b.messages[0].role === "system"));
    assert.deepEqual(reqs.map((b) => b.reasoning_effort), ["high", "high", "high"]);
    const keys = new Set(reqs.map((b) => b.prompt_cache_key));
    assert.equal(keys.size, 1); assert.equal(keys.has(undefined), model === "glm-5.4");
  });
  ok(`${model}: the model's message goes back as it came, and each call gets its result`, () => {
    const m = reqs[2].messages;
    assert.deepEqual(m.map((x: any) => x.role), ["system", "user", "assistant", "tool", "assistant", "tool"]);
    assert.equal(m[2].reasoning_content, "first I look"); assert.equal(m[4].reasoning, "then I read"); assert.equal(m[2].tool_calls[0].id, "call_a");
    assert.equal(m[3].tool_call_id, "call_a"); assert.equal(m[3].content, "servers/");
    assert.equal(m[5].tool_call_id, "call_b"); assert.match(m[5].content, /^Error: the arguments of this call are not a JSON object/);
  });
}
script = chat;
const first = await episode("deepseek-v4.1-flash"), firstKey = seen[0].body.prompt_cache_key;
await episode("deepseek-v4.1-flash");
ok("each episode has its own prompt_cache_key", () => { assert.equal(first.stop, "answered"); assert.ok(firstKey); assert.notEqual(seen[0].body.prompt_cache_key, firstKey); });

// Responses (OpenAI): a reasoning item and a call, then the answer; cache writes are billed.
const respUsage = [{ input_tokens: 1200, output_tokens: 50, input_tokens_details: { cached_tokens: 0, cache_write_tokens: 1100 } }, { input_tokens: 1400, output_tokens: 70, input_tokens_details: { cached_tokens: 1100, cache_write_tokens: 200 } }];
script = (n) => ({
  status: "completed", usage: respUsage[n - 1],
  output: n === 1 ? [{ type: "reasoning", id: "rs_1", encrypted_content: "sealed" }, { type: "function_call", id: "fc_1", call_id: "call_x", name: "list_workspace", arguments: "{}" }]
    : [{ type: "message", role: "assistant", content: [{ type: "output_text", text: "done" }] }],
});
{
  const ep = await episode("gpt-6.2-sol"), reqs = seen.map((s) => s.body);
  ok("gpt-6.2-sol: two turns, answered, cache writes counted and billed", () => {
    assert.equal(ep.stop, "answered"); assert.equal(ep.finalText, "done");
    assert.deepEqual(ep.perTurn, [[100, 0, 1100, 50], [100, 1100, 200, 70]]);
    close(ep.costUsdTiered, (200 * 2 + 1300 * 2.5 + 1100 * 0.1 + 120 * 10) / 1e6);
    assert.deepEqual(ep.rawUsage, respUsage);
  });
  ok("gpt-6.2-sol: the Responses request, with reasoning handed back and nothing stored", () => {
    assert.ok(seen.every((s) => s.path === "/responses" && s.auth === "Bearer test-openai"));
    assert.ok(reqs.every((b) => b.model === "gpt-6.2-sol" && b.store === false && b.include[0] === "reasoning.encrypted_content" && b.reasoning.effort === "high" && b.max_output_tokens === 4096 && b.instructions.startsWith("You are a careful agent.") && b.tools[0].type === "function" && b.tools[0].name === "execute"));
    assert.equal(new Set(reqs.map((b) => b.prompt_cache_key)).size, 1);
    assert.deepEqual(reqs[1].input.map((i: any) => i.type ?? i.role), ["user", "reasoning", "function_call", "function_call_output"]);
    assert.equal(reqs[1].input[1].encrypted_content, "sealed"); assert.equal(reqs[1].input[3].call_id, "call_x"); assert.equal(reqs[1].input[3].output, "servers/");
  });
}

// Claude, through the Anthropic SDK itself: the request the pilots sent, and Haiku's long-prompt price.
const claudeUsage = [{ input_tokens: 4, cache_read_input_tokens: 0, cache_creation_input_tokens: 1100, output_tokens: 60 }, { input_tokens: 2, cache_read_input_tokens: 100_100, cache_creation_input_tokens: 200, output_tokens: 90 }];
script = (n) => ({ id: `msg_${n}`, type: "message", role: "assistant", model: "claude-haiku-5-5", usage: claudeUsage[n - 1], stop_reason: n === 1 ? "tool_use" : "end_turn", content: n === 1 ? [{ type: "tool_use", id: "toolu_1", name: "read_workspace_file", input: { path: "nothing.txt" } }] : [{ type: "text", text: "done" }] });
{
  const { default: Anthropic } = await import("@anthropic-ai/sdk");
  const ep = await episode("claude-haiku-5-5", { client: new Anthropic({ baseURL: base, apiKey: "test-anthropic", maxRetries: 0 }) }), reqs = seen.map((s) => s.body);
  ok("claude-haiku-5-5 through the SDK: the request is the pilots', and a prompt above 100,000 tokens is billed fivefold", () => {
    assert.equal(ep.stop, "answered"); assert.deepEqual(ep.perTurn, [[4, 0, 1100, 60], [2, 100_100, 200, 90]]);
    assert.ok(reqs.every((b) => b.model === "claude-haiku-5-5" && b.cache_control.type === "ephemeral" && b.output_config.effort === "high" && b.tools.length === 3 && b.system[0].text.startsWith("You are a careful agent.")));
    close(ep.costUsd, (6 * 0.1 + 1300 * 0.125 + 100_100 * 0.01 + 150 * 0.5) / 1e6);
    close(ep.costUsdTiered, (4 * 0.1 + 1100 * 0.125 + 60 * 0.5 + 5 * (2 * 0.1 + 200 * 0.125 + 100_100 * 0.01 + 90 * 0.5)) / 1e6);
    assert.deepEqual(ep.rawUsage.map((u: any) => u.cache_creation_input_tokens), [1100, 200]);
    assert.equal(ep.toolTurns, 1); assert.equal(ep.failedTurns, 1);
  });
}

// The guards in the episode loop.
script = () => ({ usage: { prompt_tokens: 300_000, completion_tokens: 100 }, choices: [{ finish_reason: "tool_calls", message: { role: "assistant", content: null, tool_calls: [{ id: "c", type: "function", function: { name: "list_workspace", arguments: "{}" } }] } }] });
{
  const ep = await episode("deepseek-v4.1-flash", { maxCostUsd: 0.2 });
  ok("an episode ends at its dollar ceiling (3 turns at $0.09 against $0.20), with no further request", () => { assert.equal(ep.stop, "max_cost"); assert.equal(ep.turns, 3); assert.equal(seen.length, 3); assert.ok(ep.costUsdTiered >= 0.2); });
  const full = await episode("deepseek-v4.1-flash");
  ok("the default ceiling is the model's episodeCapUsd", () => { assert.equal(full.stop, "max_cost"); assert.equal(full.turns, Math.ceil(modelOf("deepseek-v4.1-flash").episodeCapUsd / 0.09012)); });
}
script = () => ({ choices: [{ finish_reason: "stop", message: { role: "assistant", content: "done" } }] });
{
  const ep = await episode("glm-5.4");
  ok("a response without usage is a harness error, not a free episode", () => { assert.equal(ep.stop, "harness_error"); assert.match(ep.error!, /no prompt_tokens/); });
}
{
  script = chat;
  const low = await episode("glm-5.4", { effort: "low" });
  ok("the level is the episode's: low is sent as low", () => { assert.equal(low.stop, "answered"); assert.deepEqual(seen.map((s) => s.body.reasoning_effort), ["low", "low", "low"]); });
  const medium = await episode("glm-5.4", { effort: "medium" });
  ok("a level the model does not take makes no request", () => { assert.equal(medium.stop, "harness_error"); assert.match(medium.error!, /takes reasoning effort low, high, max/); assert.equal(seen.length, 0); });
}
// A conversation that has outgrown the model's context window: the vendor refuses the request. That is an outcome
// of the arm, kept with what the turns before it cost; any other refused request is a harness error.
const tooLong = { chat: { __status: 400, error: { message: "This model's maximum context length is 200000 tokens. However, your messages resulted in 215330 tokens. Please reduce the length of the messages.", code: "context_length_exceeded" } },
  claude: { __status: 400, type: "error", error: { type: "invalid_request_error", message: "prompt is too long: 215330 tokens > 200000 maximum" } } };
for (const model of ["glm-5.4", "deepseek-v4.1-flash"]) {
  script = (n) => (n === 3 ? tooLong.chat : chat(n));
  const ep = await episode(model);
  ok(`${model}: a request refused for its length ends the episode as context_overflow, with two turns billed`, () => {
    assert.equal(ep.stop, "context_overflow"); assert.equal(ep.turns, 2); assert.equal(ep.perTurn.length, 2); assert.ok(ep.costUsdTiered > 0);
    assert.match(ep.error!, /maximum context length/); assert.equal(seen.length, 3);
  });
}
{
  script = (n) => (n === 2 ? { __status: 400, error: { message: "exceeds the context window of this model", code: "context_length_exceeded" } } : { status: "completed", usage: respUsage[0], output: [{ type: "function_call", id: "fc_1", call_id: "call_x", name: "list_workspace", arguments: "{}" }] });
  const ep = await episode("gpt-6.2-sol");
  ok("gpt-6.2-sol: the same, through the Responses API", () => { assert.equal(ep.stop, "context_overflow"); assert.equal(ep.turns, 1); assert.ok(ep.costUsdTiered > 0); });
  const { default: Anthropic } = await import("@anthropic-ai/sdk");
  script = (n) => (n === 2 ? tooLong.claude : { id: "msg_1", type: "message", role: "assistant", model: "claude-haiku-5-5", usage: claudeUsage[0], stop_reason: "tool_use", content: [{ type: "tool_use", id: "toolu_1", name: "list_workspace", input: {} }] });
  const claude = await episode("claude-haiku-5-5", { client: new Anthropic({ baseURL: base, apiKey: "test-anthropic", maxRetries: 0 }) });
  ok("claude-haiku-5-5 through the SDK: the same", () => { assert.equal(claude.stop, "context_overflow"); assert.equal(claude.turns, 1); assert.match(claude.error!, /prompt is too long/); });
  script = (n) => (n === 2 ? { __status: 400, error: { message: "Invalid value for 'tools[0].function.parameters'", code: "invalid_request_error" } } : chat(n));
  const bad = await episode("deepseek-v4.1-flash");
  ok("a request refused for any other reason is a harness error", () => { assert.equal(bad.stop, "harness_error"); assert.match(bad.error!, /HTTP 400/); });
  ok("only a refusal for length counts: not a rate limit, a server error or a turn limit that mentions tokens", () => {
    assert.equal(overflowed(Object.assign(new Error("maximum context length exceeded"), { status: 429 })), false);
    assert.equal(overflowed(new Error("https://x/chat/completions: HTTP 500 context window service unavailable")), false);
    assert.equal(overflowed(new Error("Gemini gemini-3.8-flash: HTTP 400 The input token count (1200000) exceeds the maximum number of tokens allowed")), true);
    assert.equal(overflowed(new Error("max_tokens must be at most 32768")), false);
  });
}
seen.length = 0;
const unlisted = await runEpisode({ client: openaiClient() as any, model: "gpt-9", arm: "raw", system: "", prompt: "x", servers: [], workspace, maxTurns: 2 }).then(() => "ran", (e) => String(e.message));
ok("a model that is not listed makes no request", () => { assert.match(unlisted, /not in models\.json/); assert.equal(seen.length, 0); });

section("5. the runner, end to end");
// The stand-in model: lists the workspace, reads a file that is not there, then says done. `warm` says whether
// its prompt cache works.
const turnOf = (body: any) => body.messages.filter((m: any) => m.role === "assistant").length + 1;
const agent = (warm: boolean) => (_n: number, body: any) => {
  const t = turnOf(body), prompt = 1000 + 300 * t;
  return {
    usage: { prompt_tokens: prompt, completion_tokens: 40, prompt_tokens_details: { cached_tokens: warm && t > 1 ? prompt - 300 : 0 } },
    choices: [t < 4 ? { finish_reason: "tool_calls", message: { role: "assistant", content: null, tool_calls: [{ id: `call_${t}`, type: "function", function: { name: "list_workspace", arguments: "{}" } }] } } : { finish_reason: "stop", message: { role: "assistant", content: "done" } }],
  };
};
const runner = (out: string, extra: string[] = [], env: object = {}) => new Promise<{ code: number | null; log: string }>((resolve) => {
  const child = spawn(process.execPath, ["src/run.mts", "--bench", "selfcheck", "--models", "deepseek-v4.1-flash", "--arms", "raw,raw-compact", "--effort", "low,high", "--out", out, ...extra], { cwd: path.resolve(here, ".."), env: { ...process.env, ...env } as any });
  let log = "";
  child.stdout.on("data", (d) => (log += d)); child.stderr.on("data", (d) => (log += d));
  child.on("close", (code) => resolve({ code, log }));
});
const outDir = fs.mkdtempSync(path.join(os.tmpdir(), "offline-check-run-"));
const recordsOf = (name: string) => load(path.join(outDir, name, "selfcheck", "runs.jsonl"));
script = agent(true);
const healthy = await runner(path.join(outDir, "healthy"));
if (/rebuild it|ENOENT.*flong/.test(healthy.log)) {
  failed++;
  console.log(`  NOT RUN  the runner needs a built flong (cargo build --release in cli/): ${healthy.log.trim().split("\n").at(-1)!.slice(0, 200)}`);
} else {
  ok("a healthy run finishes: 12 episodes, each with its price date, its effort and setting, timings and a priced cost", () => {
    assert.equal(healthy.code, 0, healthy.log.slice(-600));
    const rs = recordsOf("healthy");
    assert.equal(rs.length, 12);
    assert.ok(rs.every((r) => r.pass && r.stop === "answered" && r.priced === pricedAsOf && JSON.stringify(r.request) === JSON.stringify({ reasoning_effort: r.effort }) && r.perTurnMs.length === 4 && r.costUsdTiered > 0 && r.costUsdIsolated === r.costUsdTiered && r.rawUsage === undefined));
    // Each job's two arms ran at one level, the level the rule gives its task, and that level is what was sent.
    for (const r of rs) assert.equal(r.effort, effortOf(["low", "high"], "deepseek-v4.1-flash", r.task, 0));
    assert.deepEqual([...new Set(rs.map((r) => r.effort))].sort(), ["high", "low"]);
    assert.deepEqual([...new Set(seen.map((s) => s.body.reasoning_effort))].sort(), ["high", "low"]);
    const t = JSON.parse(fs.readFileSync(path.join(outDir, "healthy", "selfcheck", "transcripts", "deepseek-v4.1-flash__check_one__0__raw.json"), "utf8"));
    assert.equal(t.usage.length, 4); assert.equal(t.usage[1].prompt_tokens, 1600);
    assert.ok(!fs.existsSync(path.join(outDir, "healthy", "selfcheck", "pauses.jsonl")));
  });
  // The default clients, so no --arms after the helper's own would do; it is given so the check does not rest on
  // which of two --arms wins. flong-next's build is the one built here.
  const noBuild = await runner(path.join(outDir, "nobuild"), ["--arms", "raw,flong-next"], { FLONG_NEXT: "" });
  ok("flong-next without FLONG_NEXT is refused before any episode", () => {
    assert.notEqual(noBuild.code, 0); assert.match(noBuild.log, /flong-next arm needs FLONG_NEXT/);
    assert.ok(!fs.existsSync(path.join(outDir, "nobuild", "selfcheck", "runs.jsonl")));
  });
  const nextBuild = { FLONG_NEXT: (await import("./servers.mts")).FLONG };
  const two = await runner(path.join(outDir, "two"), ["--arms", "raw,flong-next"], nextBuild);
  ok("the study's two clients end to end: 12 episodes, raw and flong-next in every job, each first in half the jobs, no pause", () => {
    assert.equal(two.code, 0, two.log.slice(-600));
    const rs = recordsOf("two"), jobs = new Map<string, string[]>();
    assert.equal(rs.length, 12);
    assert.ok(rs.every((r) => r.pass && r.stop === "answered" && r.costUsdTiered > 0));
    for (const r of rs) { jobs.set(r.task, [...(jobs.get(r.task) ?? []), r.arm]); assert.equal(r.effort, effortOf(["low", "high"], "deepseek-v4.1-flash", r.task, 0)); }
    assert.equal(jobs.size, 6);
    for (const order of jobs.values()) assert.deepEqual([...order].sort(), ["flong-next", "raw"]);
    assert.equal([...jobs.values()].filter((order) => order[0] === "raw").length, 3);
    assert.match(two.log, /jobs × 2 arms/);
    assert.ok(!fs.existsSync(path.join(outDir, "two", "selfcheck", "pauses.jsonl")));
  });
  // The same records with flong-next's marked as another build's, then a resume for a second run of each task.
  const sameBuild = await runner(path.join(outDir, "two"), ["--arms", "raw,flong-next"], nextBuild);
  fs.mkdirSync(path.join(outDir, "rebuilt", "selfcheck"), { recursive: true });
  fs.writeFileSync(path.join(outDir, "rebuilt", "selfcheck", "runs.jsonl"), recordsOf("two").map((r) => JSON.stringify(r.arm === "flong-next" ? { ...r, flong: "0".repeat(40) } : r)).join("\n") + "\n");
  const rebuilt = await runner(path.join(outDir, "rebuilt"), ["--arms", "raw,flong-next", "--reps", "2"], nextBuild);
  ok("one flong build per client in a results folder: a resume with another build is refused before any episode, one with the same build is not", () => {
    assert.equal(sameBuild.code, 0, sameBuild.log.slice(-600)); assert.match(sameBuild.log, /12 episodes already done/); assert.equal(recordsOf("two").length, 12);
    assert.notEqual(rebuilt.code, 0); assert.match(rebuilt.log, /has flong-next episodes made with flong 0000000/); assert.equal(recordsOf("rebuilt").length, 12);
  });
  // The agent prompt's wording: the study's says what Node's fs reaches, pilot 11's did not, and a folder holds one.
  {
    const said = (env: object) => spawnSync(process.execPath, ["-e", 'import("./src/agent.mts").then((m) => console.log(m.environment("raw", [])))'], { cwd: path.resolve(here, ".."), env: { ...process.env, ARMS_PROMPT: "", ...env }, encoding: "utf8" }).stdout;
    const other = await runner(path.join(outDir, "two"), ["--arms", "raw,flong-next"], { ...nextBuild, ARMS_PROMPT: "pilot11" });
    ok("the agent prompt says Node's fs reads only the workspace; ARMS_PROMPT=pilot11 gives pilot 11's wording; a resume with the other wording is refused", () => {
      assert.match(said({}), /import\("node:fs"\)`\)\. Node's fs reads the workspace and nothing else, and writes nothing: files and data a server manages are reached only through that server's tools\. Programs run in Node\.js/);
      assert.doesNotMatch(said({ ARMS_PROMPT: "pilot11" }), /nothing else/); assert.match(said({ ARMS_PROMPT: "pilot11" }), /import\("node:fs"\)`\)\. Programs run in Node\.js/);
      assert.ok(recordsOf("two").every((r) => r.prompt === "fs-workspace-only"));
      assert.notEqual(other.code, 0); assert.match(other.log, /has episodes run with the fs-workspace-only prompt, and this run's is pilot11/); assert.equal(recordsOf("two").length, 12);
    });
  }
  // The signature arms (pilots/pilot13-plan.md): flong-next's and raw's prompt and files, then each tool's signature
  // in the words flong's runtime uses when a program names a tool the server does not have.
  {
    const { environment } = await import("./agent.mts");
    const { writeWorkspace, flongClient } = await import("./servers.mts");
    const servers = ["filesystem", "postgres", "wikipedia"].map((name) => ({ name, tools: JSON.parse(fs.readFileSync(path.resolve(here, "../fixtures/servers", `${name}.json`), "utf8")), client: { callTool: async () => ({ content: [] }) }, close: async () => {} }));
    const unknown = "zz_not_a_tool";
    const thrown = await Promise.all(servers.map(async (s) => {
      const dir = fs.mkdtempSync(path.join(os.tmpdir(), "offline-check-sigs-"));
      for (const [file, text] of Object.entries(flongClient(s.name, s.tools, nextBuild.FLONG_NEXT))) fs.writeFileSync(path.join(dir, file), text);
      const { client } = await import(path.join(dir, "index.mjs"));
      try { return String(client({ callTool: async () => ({ content: [] }) })[unknown]); } catch (e) { return (e as Error).message; }
    }));
    const files = (arm: string) => {
      const dir = fs.mkdtempSync(path.join(os.tmpdir(), "offline-check-sigs-ws-"));
      writeWorkspace(dir, arm as any, servers);
      return Object.fromEntries((fs.readdirSync(dir, { recursive: true }) as string[]).sort().filter((f) => fs.statSync(path.join(dir, f)).isFile()).map((f) => [f, fs.readFileSync(path.join(dir, f), "utf8")]));
    };
    const before = process.env.FLONG_NEXT;
    process.env.FLONG_NEXT = nextBuild.FLONG_NEXT;
    try {
      const plain = environment("flong-next", servers as any), sigs = environment("flong-next-sigs", servers as any);
      const header = "\n\nThe tools of each server, one per line, each with the names of its arguments (`?` marks an optional argument):\n";
      const listed = new Map<string, string[]>();
      let server = "";
      for (const line of sigs.slice((plain + header).length).split("\n")) if (line.startsWith("  ")) listed.get(server)!.push(line.slice(2)); else listed.set((server = line), []);
      ok("flong-next-sigs's prompt is flong-next's, then a list of each server's tools", () => { assert.ok(sigs.startsWith(plain + header), sigs.slice(plain.length, plain.length + 200)); assert.deepEqual([...listed.keys()], servers.map((s) => s.name)); });
      ok("the list holds one line per tool, and each server's lines are what flong's runtime prints for a tool the server does not have", () => {
        for (const [i, s] of servers.entries()) {
          assert.equal(listed.get(s.name)!.length, s.tools.length);
          assert.equal(`${unknown}: no such tool; the tools are ${listed.get(s.name)!.join(", ")}`, thrown[i]);
        }
      });
      ok("raw-sigs's prompt is raw's with the same list", () => assert.equal(environment("raw-sigs", servers as any), environment("raw", servers as any) + sigs.slice(plain.length)));
      ok("the signature arms' workspaces are flong-next's and raw's, file for file", () => { assert.deepEqual(files("flong-next-sigs"), files("flong-next")); assert.deepEqual(files("raw-sigs"), files("raw")); });
    } finally {
      if (before === undefined) delete process.env.FLONG_NEXT; else process.env.FLONG_NEXT = before;
    }
    const signedPair = await runner(path.join(outDir, "sigs"), ["--arms", "flong-next,flong-next-sigs"], nextBuild);
    ok("flong-next and flong-next-sigs as a pair end to end: 12 episodes, both in every job, each first in half the jobs, both on flong-next's build, no pause", () => {
      assert.equal(signedPair.code, 0, signedPair.log.slice(-600));
      const rs = recordsOf("sigs"), jobs = new Map<string, string[]>();
      for (const r of rs) jobs.set(r.task, [...(jobs.get(r.task) ?? []), r.arm]);
      assert.equal(rs.length, 12); assert.ok(rs.every((r) => r.pass && r.stop === "answered" && r.flong === rs[0].flong));
      for (const order of jobs.values()) assert.deepEqual([...order].sort(), ["flong-next", "flong-next-sigs"]);
      assert.equal([...jobs.values()].filter((order) => order[0] === "flong-next").length, 3);
      assert.ok(!fs.existsSync(path.join(outDir, "sigs", "selfcheck", "pauses.jsonl")));
    });
    const rawSigsNoBuild = await runner(path.join(outDir, "nobuild-sigs"), ["--arms", "raw,raw-sigs"], { FLONG_NEXT: "" });
    ok("raw-sigs without FLONG_NEXT is refused before any episode: its list comes from that build", () => {
      assert.notEqual(rawSigsNoBuild.code, 0); assert.match(rawSigsNoBuild.log, /raw-sigs arm needs FLONG_NEXT/);
      assert.ok(!fs.existsSync(path.join(outDir, "nobuild-sigs", "selfcheck", "runs.jsonl")));
    });
  }
  // A dry run: the runner against src/session-relay.mts, with this process answering in place of a session.
  {
    const relay = path.join(outDir, "relay"), relayed = (...args: string[]) => new Promise<{ code: number | null; log: string }>((resolve) => {
      const child = spawn(process.execPath, ["src/session-relay.mts", ...args], { cwd: path.resolve(here, "..") });
      let log = "";
      child.stdout.on("data", (d) => (log += d)); child.stderr.on("data", (d) => (log += d));
      child.on("close", (code) => resolve({ code, log }));
    });
    const dry = relayed("run", relay, "--bench", "selfcheck", "--tasks", "check/one", "--models", "claude-haiku-5-5", "--arms", "raw", "--reps", "2", "--out", path.join(outDir, "dry"));
    const asked: any[] = [], refused: string[] = [];
    for (;;) {
      const request = JSON.parse((await relayed("next", relay)).log);
      if (request.over) break;
      if (request.waiting) continue;
      asked.push(request);
      const reply = path.join(outDir, `reply-${request.turn}.json`);
      if (request.turn === 1) {
        fs.writeFileSync(reply, JSON.stringify([{ type: "tool_use", name: "no_such_tool", input: {} }]));
        refused.push((await relayed("answer", relay, "1", reply)).log);
      }
      fs.writeFileSync(reply, JSON.stringify(request.system !== undefined ? [{ type: "text", text: "Listing." }, { type: "tool_use", name: "list_workspace", input: { path: "." } }] : [{ type: "text", text: "done" }]));
      await relayed("answer", relay, String(request.turn), reply);
    }
    const ended = await dry;
    ok("a dry run through session-relay.mts: two episodes of the same task answered turn by turn, each later request holding only the new results, and a tool the episode does not have refused", () => {
      assert.equal(ended.code, 0, ended.log.slice(-600));
      assert.deepEqual(asked.map((r) => [r.turn, r.episode, r.system !== undefined, r.messages.length]), [[1, 1, true, 1], [2, 1, false, 1], [3, 2, true, 1], [4, 2, false, 1]]);
      assert.equal(asked[1].messages[0].content[0].type, "tool_result");
      assert.match(refused[0], /no_such_tool is not a tool of this episode/);
      const records = recordsOf("dry");
      assert.deepEqual(records.map((r) => [r.rep, r.pass, r.turns, r.cacheReadTokens > 0, r.costUsd > 0]), [[0, true, 2, true, true], [1, true, 2, true, true]]);
      assert.ok(!fs.existsSync(path.join(outDir, "dry", "selfcheck", "pauses.jsonl")));
    });
  }
  // The same through the plain-text commands a measuring session uses: one command per request.
  {
    const relay = path.join(outDir, "relay-plain"), relayed = (...args: string[]) => new Promise<{ code: number | null; log: string }>((resolve) => {
      const child = spawn(process.execPath, ["src/session-relay.mts", ...args], { cwd: path.resolve(here, "..") });
      let log = "";
      child.stdout.on("data", (d) => (log += d)); child.stderr.on("data", (d) => (log += d));
      child.on("close", (code) => resolve({ code, log }));
    });
    const dry = relayed("run", relay, "--bench", "selfcheck", "--tasks", "check/one", "--models", "claude-haiku-5-5", "--arms", "raw", "--reps", "1", "--out", path.join(outDir, "dry-plain"));
    const reply = path.join(relay, "e1-1.txt"), seen: string[] = [];
    seen.push((await relayed("turn", relay, "1")).log);
    fs.writeFileSync(reply, "Listing.\n>>> list_workspace\n.\n>>> no end");
    seen.push((await relayed("turn", relay, "1", "1", reply)).log);
    fs.writeFileSync(reply, "Listing.\n>>> list_workspace\n{\"path\": \".\"}\n<<<\n>>> execute\nreturn \"a \\\"quoted\\\" word\";\n<<<\n>>> list_workspace\n{}\n<<<\n");
    seen.push((await relayed("turn", relay, "1", "1", reply)).log);
    // The last answer on standard input, as a session's here-document gives it.
    seen.push(spawnSync(process.execPath, ["src/session-relay.mts", "turn", relay, "1", "2"], { cwd: path.resolve(here, ".."), input: "done\n", encoding: "utf8" }).stdout);
    const ended = await dry;
    ok("a dry run through the relay's plain-text commands: the request printed as text, an unclosed call refused in one line, a path wrapped in JSON unwrapped, an empty object taken as no path, a program taken as written, the results printed by number, an answer taken from standard input, and OVER at the end", () => {
      assert.equal(ended.code, 0, ended.log.slice(-600));
      assert.match(seen[0], /^REQUEST 1\n\[system\]\n[^]*\n\[tools\]\n\{"name":"execute"[^]*\n\[user\]\n/);
      assert.match(seen[1], /^session-relay: the call opened on line 2 is never closed[^\n]*\n$/);
      assert.match(seen[2], /^REQUEST 2\n\[result of call 1\]\n[^]*\n\[result of call 2\]\n/);
      const answered = JSON.parse(fs.readFileSync(path.join(relay, "0001.response.json"), "utf8"));
      assert.deepEqual(answered, [{ type: "text", text: "Listing." }, { type: "tool_use", name: "list_workspace", input: { path: "." } }, { type: "tool_use", name: "execute", input: { code: 'return "a \\"quoted\\" word";' } }, { type: "tool_use", name: "list_workspace", input: {} }]);
      assert.match(seen[3], /^OVER: episode 1 has ended/);
      assert.deepEqual(recordsOf("dry-plain").map((r) => [r.pass, r.turns]), [[true, 2]]);
    });
  }
  // A session that never answers: the request is refused after RELAY_PATIENCE_S, and the run goes on.
  {
    const relay = path.join(outDir, "relay-lost"), cwd = path.resolve(here, "..");
    const dry = new Promise<number | null>((resolve) => spawn(process.execPath, ["src/session-relay.mts", "run", relay, "--bench", "selfcheck", "--tasks", "check/one", "--models", "claude-haiku-5-5", "--arms", "raw", "--reps", "2", "--out", path.join(outDir, "dry-lost")], { cwd, env: { ...process.env, RELAY_PATIENCE_S: "1" } }).on("close", resolve));
    const turn = (...args: string[]) => spawnSync(process.execPath, ["src/session-relay.mts", "turn", relay, ...args], { cwd, input: "done\n", encoding: "utf8", env: { ...process.env, RELAY_WAIT_S: "20" } });
    const first = turn("1").stdout;
    const second = turn("2").stdout;  // printed once episode 1's request has been refused
    const late = turn("1", "1"), after = turn("1").stdout;
    const done = turn("2", second.match(/^REQUEST (\d+)/)?.[1] ?? "0").stdout;
    await dry;
    ok("a request no session answers is refused after RELAY_PATIENCE_S: the episode is a harness error, its late answer is turned away, and the next episode runs", () => {
      assert.match(first, /^REQUEST 1\n/); assert.match(second, /^REQUEST 2\n\[system\]/);
      assert.match(late.stderr, /already answered/); assert.match(after, /^OVER: episode 1 has ended/); assert.match(done, /^OVER/);
      const records = recordsOf("dry-lost");
      assert.equal(records.length, 2); assert.match(records[0].harnessError, /no session answered within 1 seconds/); assert.ok(!records[1].harnessError, records[1].harnessError);
    });
  }
  // The runner's --plan lists the episodes a command would run with each one's effort, and a relay given another
  // order of levels refuses the episodes that differ.
  {
    const cwd = path.resolve(here, ".."), job = (out: string) => ["--bench", "selfcheck", "--tasks", "check/one", "--models", "claude-haiku-5-5", "--arms", "raw", "--reps", "2", "--effort", "low,high", "--out", path.join(outDir, out)];
    const plan = spawnSync(process.execPath, ["src/run.mts", ...job("dry-plan"), "--plan"], { cwd, encoding: "utf8" }).stdout.split("\n").filter((l) => l.startsWith('{"plan"')).map((l) => JSON.parse(l).plan);
    const relay = path.join(outDir, "relay-effort");
    // Both episodes' sessions "started" at the first episode's level: the first matches, the second does not.
    const dry = new Promise<number | null>((resolve) => spawn(process.execPath, ["src/session-relay.mts", "run", relay, ...job("dry-effort")], { cwd, env: { ...process.env, RELAY_EFFORTS: `${plan[0]?.effort},${plan[0]?.effort}` } }).on("close", resolve));
    const turn = (...args: string[]) => spawnSync(process.execPath, ["src/session-relay.mts", "turn", relay, ...args], { cwd, input: "done\n", encoding: "utf8", env: { ...process.env, RELAY_WAIT_S: "20" } }).stdout;
    const first = turn("1"), answered = turn("1", "1"), second = turn("2");
    await dry;
    ok("--plan lists a command's episodes in order with their effort and runs none, and a relay refuses an episode asked for at another level than its session was started at", () => {
      assert.deepEqual(plan.map((e: any) => [e.task, e.rep, e.arm]), [["check/one", 0, "raw"], ["check/one", 1, "raw"]]);
      assert.deepEqual(plan.map((e: any) => e.effort).sort(), ["high", "low"]);
      assert.ok(!fs.existsSync(path.join(outDir, "dry-plan", "selfcheck", "runs.jsonl")) || fs.readFileSync(path.join(outDir, "dry-plan", "selfcheck", "runs.jsonl"), "utf8") === "");
      assert.match(first, /^REQUEST 1\n/); assert.match(answered, /^OVER/); assert.match(second, /^OVER/);
      assert.equal(JSON.parse(fs.readFileSync(path.join(relay, "0001.request.json"), "utf8")).effort, plan[0].effort);
      const records = recordsOf("dry-effort");
      assert.equal(records.length, 2); assert.ok(!records[0].harnessError, records[0].harnessError);
      assert.match(records[1].harnessError, new RegExp(`episode 2 is asked for at ${plan[1].effort} effort and its session is started at ${plan[0].effort}`));
    });
  }
  // --again names a finished record to run again; a record it does not name stays done.
  {
    const cwd = path.resolve(here, ".."), kept = recordsOf("dry-plain")[0], list = path.join(outDir, "again.jsonl");
    const planned = (at: string) => {
      fs.writeFileSync(list, JSON.stringify({ model: kept.model, task: kept.task, rep: kept.rep, arm: kept.arm, at }) + "\n");
      return spawnSync(process.execPath, ["src/run.mts", "--bench", "selfcheck", "--tasks", "check/one", "--models", "claude-haiku-5-5", "--arms", "raw", "--reps", "1", "--out", path.join(outDir, "dry-plain"), "--plan", "--again", list], { cwd, encoding: "utf8" }).stdout.split("\n").filter((l) => l.startsWith('{"plan"')).length;
    };
    const named = planned(kept.at), other = planned("2000-01-01T00:00:00.000Z");
    ok("--again runs a finished episode again when it names its record, and not when it names another", () => {
      assert.equal(named, 1); assert.equal(other, 0);
    });
  }
  // An episode one session left half answered is ended when another arrives, never continued.
  {
    const relay = path.join(outDir, "relay-taken"), cwd = path.resolve(here, "..");
    const dry = new Promise<number | null>((resolve) => spawn(process.execPath, ["src/session-relay.mts", "run", relay, "--bench", "selfcheck", "--tasks", "check/one", "--models", "claude-haiku-5-5", "--arms", "raw", "--reps", "1", "--out", path.join(outDir, "dry-taken")], { cwd }).on("close", resolve));
    const relayed = (input: string, ...args: string[]) => spawnSync(process.execPath, ["src/session-relay.mts", ...args], { cwd, input, encoding: "utf8", env: { ...process.env, RELAY_WAIT_S: "20" } }).stdout;
    relayed("", "turn", relay, "1");
    const fresh = relayed("", "ready", relay, "1"), still = relayed("", "turn", relay, "1").slice(0, 9);  // nothing answered yet: the newcomer may start
    relayed(">>> list_workspace\n.\n<<<\n", "turn", relay, "1", "1");
    const taken = relayed("", "ready", relay, "1");
    await dry;
    ok("a session arriving at an episode another left half answered ends it as a harness error, and one arriving before any answer may start", () => {
      assert.equal(fresh, "ready\n"); assert.equal(still, "REQUEST 1"); assert.equal(taken, "ready\n");
      assert.match(recordsOf("dry-taken")[0].harnessError, /another session took over/);
      assert.match(relayed("", "turn", relay, "1"), /^OVER/);
    });
  }
  // A request too long for one command's output comes in parts, every part must be read before the answer, and
  // the parts joined are the request.
  {
    const relay = path.join(outDir, "relay-parts"), cwd = path.resolve(here, "..");
    const dry = new Promise<number | null>((resolve) => spawn(process.execPath, ["src/session-relay.mts", "run", relay, "--bench", "selfcheck", "--tasks", "check/one", "--models", "claude-haiku-5-5", "--arms", "raw", "--reps", "1", "--out", path.join(outDir, "dry-parts")], { cwd }).on("close", resolve));
    const relayed = (chars: string, input: string, ...args: string[]) => { const r = spawnSync(process.execPath, ["src/session-relay.mts", ...args], { cwd, input, encoding: "utf8", env: { ...process.env, RELAY_WAIT_S: "20", RELAY_PART_CHARS: chars } }); return r.stdout + r.stderr; };
    const whole = relayed("1000000", "", "turn", relay, "1");
    const first = relayed("400", "", "turn", relay, "1");
    const total = Number(/\nMORE 2 of (\d+)\n$/.exec(first)?.[1]);
    const early = relayed("400", "All done.\n", "turn", relay, "1", "1");
    const skipped = relayed("400", "", "more", relay, "1", "1", "3");
    let joined = first.replace(/\nMORE 2 of \d+\n$/, ""), last = "";
    for (let k = 2; k <= total; k++) {
      last = relayed("400", "", "more", relay, "1", "1", String(k));
      joined += last.replace(new RegExp(`^PART ${k} of ${total} of request 1\n`), "").replace(/\n(MORE \d+ of \d+|END of request 1)\n$/, "");
    }
    const answered = relayed("400", "All done.\n", "turn", relay, "1", "1");
    await dry;
    ok("a request longer than one command's output comes in parts, is answered only when all are read, and the parts joined are the request", () => {
      assert.ok(total >= 3, `parts: ${total}`); assert.ok(first.length < 500 && last.length < 500);
      assert.match(early, /came in \d+ parts and you have read 1/); assert.match(skipped, /read part 2 of request 1 first/);
      assert.match(last, /\nEND of request 1\n$/);
      assert.equal(joined.replace(/\n/g, ""), whole.replace(/\n/g, ""));
      assert.match(answered, /^OVER/); assert.equal(recordsOf("dry-parts")[0].harnessError, undefined);
    });
  }
  script = agent(false);
  const cold = await runner(path.join(outDir, "cold"));
  ok("a cache that never hits stops the run after three episodes, with exit code 2 and a line in pauses.jsonl", () => {
    assert.equal(cold.code, 2, cold.log.slice(-600)); assert.equal(recordsOf("cold").length, 3);
    assert.match(cold.log, /TRIPWIRE cache/); assert.match(cold.log, /STOPPED: cache/);
    assert.deepEqual(load(path.join(outDir, "cold", "selfcheck", "pauses.jsonl")).map((p) => p.rule), ["cache"]);
  });
  const resumed = await runner(path.join(outDir, "cold"), ["--ack", "cache"]);
  ok("--ack cache resumes it: the other nine episodes run, and the acknowledgement is logged", () => {
    assert.equal(resumed.code, 0, resumed.log.slice(-600)); assert.equal(recordsOf("cold").length, 12);
    assert.deepEqual(load(path.join(outDir, "cold", "selfcheck", "pauses.jsonl")).map((p) => p.rule ?? `ack ${p.ack}`), ["cache", "ack cache"]);
  });
  script = agent(true);
  // One job first, so the runner knows what an episode costs here; then a cap with room for three and a half more.
  await runner(path.join(outDir, "capped"), ["--tasks", "check/one"]);
  const paidFor = recordsOf("capped").map((r) => r.costUsdTiered as number), each = Math.max(...paidFor), cap = paidFor.reduce((a, b) => a + b, 0) + 3.5 * each;
  const capped = await runner(path.join(outDir, "capped"), [], { BUDGET_USD: cap.toFixed(6) });
  ok("BUDGET_USD stops the run with exit code 3 before the episode that would pass the limit, and no earlier", () => {
    assert.equal(capped.code, 3, capped.log.slice(-600));
    const rs = recordsOf("capped"), spent = rs.reduce((n, r) => n + r.costUsdTiered, 0);
    assert.equal(paidFor.length, 2); assert.ok(rs.length > 2 && rs.length < 12, `${rs.length} records`); assert.ok(spent <= cap && spent > cap - 2 * each, `spent ${spent} of ${cap}, ${each} an episode`);
    assert.match(capped.log, /STOPPED: budget: .* and the next episode would add about \$0\.00\d\d: past the \$0\.\d+ limit/);
  });
  script = () => ({ choices: [{ finish_reason: "stop", message: { role: "assistant", content: "done" } }] });
  const broken = await runner(path.join(outDir, "broken"));
  ok("harness errors in two jobs stop the run", () => { assert.equal(broken.code, 2, broken.log.slice(-600)); assert.equal(recordsOf("broken").length, 3); assert.match(broken.log, /STOPPED: harness-errors/); });

  // A resume gives every job the level it had, and refuses a command that would give it another.
  script = agent(true);
  const again = await runner(path.join(outDir, "healthy"));
  ok("running a finished folder again runs nothing", () => { assert.equal(again.code, 0, again.log.slice(-600)); assert.equal(recordsOf("healthy").length, 12); assert.match(again.log, /12 episodes already done/); });
  const otherEffort = await runner(path.join(outDir, "healthy"), ["--effort", "high"]);
  ok("resuming with another --effort is refused before any episode", () => { assert.equal(otherEffort.code, 1); assert.match(otherEffort.log, /ran at another reasoning effort/); assert.equal(recordsOf("healthy").length, 12); });

  // A command with a mistake in it stops before anything is spent or written.
  for (const [what, extra, env, message] of [
    ["an arm that is misspelt", ["--arms", "raw,raw-compat"], {}, /"raw-compat" is not an arm/],
    ["a cap written with a $ sign", [], { BUDGET_USD: "$0.002" }, /BUDGET_USD is "\$0\.002"/],
    ["a cap written with a unit", [], { BUDGET_USD: "0.002 USD" }, /BUDGET_USD is/],
    ["a cap written with a comma", [], { BUDGET_USD: "0,002" }, /BUDGET_USD is/],
    ["an effort level the model does not take", ["--effort", "medium"], {}, /takes reasoning effort low, high, max, not "medium"/],
    ["runs that cannot cover the levels equally", ["--reps", "3"], {}, /would not cover the levels equally/],
    ["a count that is not a number", ["--concurrency", "four"], {}, /--concurrency is "four"/],
  ] as const) {
    seen.length = 0;
    const r = await runner(path.join(outDir, "mistake"), [...extra], env);
    ok(`${what} is refused: no request, no record`, () => { assert.equal(r.code, 1, r.log.slice(-400)); assert.match(r.log, message); assert.equal(seen.length, 0); assert.ok(!fs.existsSync(path.join(outDir, "mistake", "selfcheck", "runs.jsonl"))); });
  }

  // A model or a task named twice would be run and billed twice.
  seen.length = 0;
  const twiceTask = await runner(path.join(outDir, "twice"), ["--tasks", "check/one,check/one"]), twiceModel = await runner(path.join(outDir, "twice"), ["--models", "deepseek-v4.1-flash,deepseek-v4.1-flash"]);
  ok("a task or a model listed twice is refused before anything runs", () => {
    assert.deepEqual([twiceTask.code, twiceModel.code], [1, 1]); assert.match(twiceTask.log, /--tasks lists "check\/one" twice/); assert.match(twiceModel.log, /--models lists "deepseek-v4\.1-flash" twice/);
    assert.equal(seen.length, 0); assert.ok(!fs.existsSync(path.join(outDir, "twice", "selfcheck", "runs.jsonl")));
  });

  // One runner per records file.
  const lockDir = path.join(outDir, "locked", "selfcheck");
  fs.mkdirSync(lockDir, { recursive: true });
  fs.writeFileSync(path.join(lockDir, "runs.jsonl.lock"), String(process.pid));  // this check's own process: alive
  seen.length = 0;
  const second = await runner(path.join(outDir, "locked"));
  ok("a runner whose folder another live runner holds refuses to start", () => { assert.equal(second.code, 1); assert.match(second.log, new RegExp(`another runner \\(pid ${process.pid}\\) is working on`)); assert.equal(seen.length, 0); assert.ok(fs.existsSync(path.join(lockDir, "runs.jsonl.lock"))); });
  fs.writeFileSync(path.join(lockDir, "runs.jsonl.lock"), `${process.pid} judge-batch.mts`);
  const judging = await runner(path.join(outDir, "locked"));
  ok("a runner refuses to start on a file the batch judge is grading", () => { assert.equal(judging.code, 1); assert.match(judging.log, new RegExp(`judge-batch\\.mts \\(pid ${process.pid}\\) is working on`)); assert.equal(seen.length, 0); });
  fs.writeFileSync(path.join(lockDir, "runs.jsonl.lock"), "999999999");  // no such process
  const takeover = await runner(path.join(outDir, "locked"));
  ok("a lock left by a runner that is gone is taken over, and removed at the end", () => { assert.equal(takeover.code, 0, takeover.log.slice(-600)); assert.equal(recordsOf("locked").length, 12); assert.ok(!fs.existsSync(path.join(lockDir, "runs.jsonl.lock"))); });
  // Two runners started together on one folder: one runs, the other refuses, and no episode is recorded twice.
  const pair = await Promise.all([runner(path.join(outDir, "pair")), runner(path.join(outDir, "pair"))]);
  ok("of two runners started at once on one folder, one runs and one refuses; every episode is recorded once", () => {
    assert.deepEqual(pair.map((r) => r.code).sort(), [0, 1]); assert.match(pair.find((r) => r.code === 1)!.log, /another runner/);
    const keys = recordsOf("pair").map((r) => `${r.task}|${r.arm}`);
    assert.equal(keys.length, 12); assert.equal(new Set(keys).size, 12);
  });

  const sixDir = path.join(outDir, "six", "selfcheck");
  fs.mkdirSync(sixDir, { recursive: true });
  fs.writeFileSync(path.join(sixDir, "runs.jsonl.lock"), "999999999 run.mts");
  const six = await Promise.all(Array.from({ length: 6 }, () => runner(path.join(outDir, "six"))));
  ok("of six runners started at once on the lock a finished runner left, one runs", () => {
    assert.deepEqual(six.map((r) => r.code).sort(), [0, 1, 1, 1, 1, 1], six.map((r) => r.log.slice(-200)).join("\n"));
    const keys = recordsOf("six").map((r) => `${r.task}|${r.arm}`);
    assert.equal(keys.length, 12); assert.equal(new Set(keys).size, 12);
  });

  // The raw arm's conversation outgrows the model on its third request, every time: an outcome, recorded once.
  const isRaw = (body: any) => /as the server describes them/.test(body.messages[0].content);
  script = (n, body) => (isRaw(body) && turnOf(body) === 3 ? tooLong.chat : agent(true)(n, body));
  const overflow = await runner(path.join(outDir, "overflow"));
  ok("a request one arm's vendor always refuses for length is that arm's outcome: the run finishes, with nothing to run again", () => {
    assert.equal(overflow.code, 0, overflow.log.slice(-600));
    const rs = recordsOf("overflow"), raw = rs.filter((r) => r.arm === "raw");
    assert.equal(rs.length, 12); assert.ok(rs.every((r) => !r.harnessError));
    assert.ok(raw.every((r) => r.stop === "context_overflow" && !r.pass && r.turns === 2 && r.costUsdTiered > 0));
    assert.ok(rs.filter((r) => r.arm === "raw-compact").every((r) => r.stop === "answered" && r.pass));
  });
  const overflowAgain = await runner(path.join(outDir, "overflow"));
  ok("running it again bills nothing more", () => { assert.equal(overflowAgain.code, 0); assert.equal(recordsOf("overflow").length, 12); });

  // An episode that ends in a harness error every time is tried --attempts times in all, then left out and reported.
  script = (n, body) => (isRaw(body) && turnOf(body) === 3 ? { __status: 400, error: { message: "Invalid value for 'messages[4].content'" } } : agent(true)(n, body));
  const flags = ["--ack", "harness-errors,arm-imbalance", "--attempts", "2"];
  const stuck = [await runner(path.join(outDir, "stuck"), flags), await runner(path.join(outDir, "stuck"), flags)];
  const cost = () => recordsOf("stuck").reduce((n, r) => n + r.costUsdTiered, 0), paid = cost();
  const third = await runner(path.join(outDir, "stuck"), flags);
  ok("an episode that fails every time is run twice with --attempts 2, then not again: a third run bills nothing and says what is left", () => {
    assert.deepEqual(stuck.map((r) => r.code), [0, 0], stuck[1].log.slice(-600)); assert.equal(third.code, 0);
    const rs = recordsOf("stuck");
    assert.equal(rs.length, 18); assert.equal(rs.filter((r) => r.harnessError).length, 12); assert.ok(rs.filter((r) => r.harnessError).every((r) => r.arm === "raw"));
    assert.equal(cost(), paid); assert.match(third.log, /NOT RUN: 6 episodes have each ended in a harness error 2 times/);
  });
  const oneModel = await runner(path.join(outDir, "stuck2"), ["--ack", "harness-errors:claude-haiku-5-5"]);
  ok("--ack <rule>:<model> does not acknowledge the rule for another model", () => { assert.equal(oneModel.code, 2, oneModel.log.slice(-400)); assert.match(oneModel.log, /STOPPED: harness-errors/); });

  // The cap is on what the folder has cost, judges included.
  script = agent(true);
  const paidDir = path.join(outDir, "judged");
  fs.mkdirSync(path.join(paidDir, "atlas-all"), { recursive: true });
  fs.writeFileSync(path.join(paidDir, "atlas-all", "runs.jsonl"), [
    { model: "claude-haiku-5-5", task: "1", rep: 0, arm: "raw", costUsdTiered: 0.2, grade: { judge: "claude-sonnet-5-5", judgeUsd: 0.05 }, at: "2026-12-09T10:00:00Z" },
    { model: "claude-haiku-5-5", task: "2", rep: 0, arm: "raw", costUsdTiered: 0.2, grade: { pending: true }, at: "2026-12-09T10:00:01Z" },
  ].map((r) => JSON.stringify(r)).join("\n") + "\n");
  fs.writeFileSync(path.join(paidDir, "judge-second.jsonl"), JSON.stringify({ key: "k", judge: "gemini-3.1-pro-preview", usd: 0.06 }) + "\n");
  seen.length = 0;
  const overCap = await runner(paidDir, [], { BUDGET_USD: "0.5" });
  ok("a cap the agent cost alone is under stops the run when the judges' cost takes the folder over it", () => {
    assert.equal(overCap.code, 3, overCap.log.slice(-600)); assert.equal(seen.length, 0);
    assert.match(overCap.log, /STOPPED: budget: \$0\.52 \(agent \$0\.40, judges \$0\.11, and \$0\.01 held for 1 answers not yet graded\)/);
  });
  // $0.51 is billed, and the MCP-Atlas answer still to grade takes the folder to $0.5171. This runner is another benchmark's.
  const held = await runner(paidDir, [], { BUDGET_USD: "0.515" });
  ok("the cap holds back the judging an ungraded MCP-Atlas answer still needs, in another benchmark's runner too", () => { assert.equal(held.code, 3, held.log.slice(-600)); assert.equal(seen.length, 0); assert.match(held.log, /\$0\.01 held for 1 answers not yet graded/); });
  const sinceForms = await runner(paidDir, [], { BUDGET_USD: "0.5", BUDGET_SINCE: "Wed, 09 Dec 2026 09:00:00 GMT" });
  ok("BUDGET_SINCE written in another form than ISO still counts what was spent after it", () => { assert.equal(sinceForms.code, 3, sinceForms.log.slice(-600)); assert.equal(seen.length, 0); assert.match(sinceForms.log, /BUDGET_SINCE: spend counts from 2026-12-09T09:00:00\.000Z/); });
  const noCap = await runner(paidDir, [], { BUDGET_USD: "Infinity" });
  ok("BUDGET_USD=Infinity is refused, not taken as no cap", () => { assert.equal(noCap.code, 1); assert.match(noCap.log, /BUDGET_USD is "Infinity"/); assert.equal(seen.length, 0); });
  const underCap = await runner(paidDir, [], { BUDGET_USD: "5" });
  ok("under the cap, the run goes on", () => { assert.equal(underCap.code, 0, underCap.log.slice(-600)); assert.equal(recordsOf("judged").length, 12); });
  const fresh = await runner(path.join(outDir, "fresh"), ["--concurrency", "6"], { BUDGET_USD: "0.0005" });
  ok("under a cap smaller than one episode of a model not yet run here, none of six slots starts one", () => { assert.equal(fresh.code, 3, fresh.log.slice(-600)); assert.ok(!fs.existsSync(path.join(outDir, "fresh", "selfcheck", "runs.jsonl"))); assert.match(fresh.log, /the next episode would add about \$0\.0\d+: past the \$0\.0005 limit/); });
}
const unpriced = await new Promise<string>((resolve) => { const c = spawn(process.execPath, ["src/run.mts", "--bench", "selfcheck", "--models", "gpt-9", "--out", path.join(outDir, "unpriced")], { cwd: path.resolve(here, "..") }); let log = ""; c.stderr.on("data", (d) => (log += d)); c.on("close", (code) => resolve(`${code} ${log}`)); });
ok("the runner refuses a model that is not in models.json before anything else", () => { assert.match(unpriced, /^1 /); assert.match(unpriced, /gpt-9 is not in models\.json/); assert.ok(!fs.existsSync(path.join(outDir, "unpriced", "selfcheck", "runs.jsonl"))); });

section("6. the judge scripts, against a stand-in for both batch APIs");
{
  // Every claim comes back fulfilled. A Gemini batch is done when it is made; so is an Anthropic one.
  const calls: string[] = [], batches = new Map<string, string[]>();
  const verdict = JSON.stringify({ claim_text: "c", coverage_outcome: "fulfilled", justification: "ok", confidence_level: 1 });
  let judgeBase = "";
  const judgeServer = http.createServer((req, res) => {
    let data = "";
    req.on("data", (c) => (data += c));
    req.on("end", () => {
      const body = data ? JSON.parse(data) : undefined, url = req.url!;
      if (req.method === "POST") calls.push(url);
      res.setHeader("content-type", "application/json");
      if (req.method === "POST" && url.endsWith(":batchGenerateContent"))
        return res.end(JSON.stringify({ name: `batches/g${calls.length}`, done: true, response: { inlinedResponses: { inlinedResponses: body.batch.input_config.requests.requests.map((r: any) => ({ metadata: r.metadata, response: { usageMetadata: { promptTokenCount: 1000, candidatesTokenCount: 100, thoughtsTokenCount: 100 }, candidates: [{ content: { parts: [{ text: verdict }] } }] } })) } } }));
      const made = (id: string) => JSON.stringify({ id, type: "message_batch", processing_status: "ended", results_url: `${judgeBase}/v1/messages/batches/${id}/results` });
      if (req.method === "POST" && url.endsWith("/v1/messages/batches")) {
        const id = `msgbatch_${batches.size + 1}`;
        batches.set(id, body.requests.map((r: any) => r.custom_id));
        return res.end(made(id));
      }
      const m = /\/v1\/messages\/batches\/([^/?]+)(\/results)?/.exec(url);
      if (m?.[2]) {
        res.setHeader("content-type", "application/binary");
        return res.end(batches.get(m[1])!.map((custom_id) => JSON.stringify({ custom_id, result: { type: "succeeded", message: { id: "m", type: "message", role: "assistant", model: "x", content: [{ type: "text", text: verdict }], usage: { input_tokens: 1000, output_tokens: 100 }, stop_reason: "end_turn" } } })).join("\n"));
      }
      if (m) return res.end(made(m[1]));
      res.statusCode = 404; res.end("{}");
    });
  });
  await new Promise<void>((r) => judgeServer.listen(0, "127.0.0.1", r));
  judgeBase = `http://127.0.0.1:${(judgeServer.address() as any).port}`;
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "offline-check-judge-")), work = path.join(dir, "work");
  fs.mkdirSync(work);
  fs.writeFileSync(path.join(work, "tasks.json"), JSON.stringify(Array.from({ length: 100 }, (_, i) => ({ id: `t${i}`, prompt: "p", enabled: [], claims: ["one", "two"], reference_answer: "" }))));
  const judgeEnv = { ANTHROPIC_BASE_URL: judgeBase, ANTHROPIC_API_KEY: "test-anthropic", GEMINI_BASE_URL: judgeBase, GEMINI_API_KEY: "test-gemini", ATLAS_WORK: work };
  const tool = (file: string, args: string[], env: object = {}) => new Promise<{ code: number | null; log: string }>((resolve) => {
    const child = spawn(process.execPath, [`src/${file}`, ...args], { cwd: path.resolve(here, ".."), env: { ...process.env, ...judgeEnv, ...env } as any });
    let log = "";
    child.stdout.on("data", (d) => (log += d)); child.stderr.on("data", (d) => (log += d));
    child.on("close", (code) => resolve({ code, log }));
  });
  const GEMINI = "gemini-3.1-pro-preview", SONNET = "claude-sonnet-5-5";
  const answer = (i: number, judge: string, over: object = {}) => ({ bench: "atlas-all", model: "claude-haiku-5-5", task: `t${i}`, rep: 0, arm: "raw", costUsdTiered: 0.01, finalText: "an answer", pass: false, grade: { judge, pending: true }, at: "2026-12-09T10:00:00Z", ...over });
  const study = (name: string, rows: object[]) => {
    const file = path.join(dir, name, "atlas-all", "runs.jsonl");
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, rows.map((r) => JSON.stringify(r)).join("\n") + "\n");
    return file;
  };
  const posts = (what: string) => calls.filter((c) => c.includes(what)).length;

  // Each answer is graded once, by the judge its record names: MCP-Atlas's own for most, Claude for one.
  const kept = JSON.stringify(answer(9, SONNET, { pass: true, score: 1, grade: { judge: SONNET, judgeUsd: 0.004 } })), broken = JSON.stringify(answer(8, GEMINI, { harnessError: "set-up failed" }));
  const mixed = study("mixed", [answer(0, GEMINI), answer(1, GEMINI), JSON.parse(kept), answer(2, SONNET), JSON.parse(broken)]);
  const first = await tool("judge-batch.mts", [mixed]), after = load(mixed);
  ok("the batch judge grades each pending answer once, with the judge its record names, and leaves every other line as it was", () => {
    assert.equal(first.code, 0, first.log.slice(-600)); assert.match(first.log, /graded 3 of 3 pending records/);
    assert.deepEqual(after.map((r) => r.grade.judge), [GEMINI, GEMINI, SONNET, SONNET, GEMINI]); assert.deepEqual(after.map((r) => !!r.grade.pending), [false, false, false, false, true]);
    assert.ok(after.slice(0, 2).every((r) => r.pass && r.score === 1 && Math.abs(r.grade.judgeUsd - 2 * (1000 * 1 + 200 * 6) / 1e6) < 1e-12)); assert.ok(Math.abs(after[3].grade.judgeUsd - 2 * 0.5 * (1000 * 2 + 100 * 10) / 1e6) < 1e-12);
    const lines = fs.readFileSync(mixed, "utf8").split("\n"); assert.equal(lines[2], kept); assert.equal(lines[4], broken);
    assert.equal(posts(":batchGenerateContent"), 1); assert.equal(posts("/v1/messages/batches"), 1);
  });
  const again = await tool("judge-batch.mts", [mixed]);
  ok("run again, it sends nothing", () => { assert.equal(again.code, 0); assert.match(again.log, /nothing pending/); assert.equal(calls.length, 2); });

  // While a runner holds the file, or another batch judge does, nothing is read, sent or rewritten.
  const busy = study("busy", [answer(0, GEMINI), answer(1, GEMINI)]), before = fs.readFileSync(busy, "utf8");
  fs.writeFileSync(busy + ".lock", `${process.pid} run.mts`);
  const refused = await tool("judge-batch.mts", [busy]);
  fs.writeFileSync(busy + ".lock", `${process.pid} judge-batch.mts`);
  const refusedToo = await tool("judge-batch.mts", [busy]);
  ok("the batch judge leaves a file alone while a runner, or another batch judge, is working on it", () => {
    assert.deepEqual([refused.code, refusedToo.code], [1, 1]); assert.match(refused.log, new RegExp(`skipped: run\\.mts \\(pid ${process.pid}\\) is working on`)); assert.match(refusedToo.log, /skipped: judge-batch\.mts/);
    assert.equal(fs.readFileSync(busy, "utf8"), before); assert.equal(calls.length, 2);
  });
  fs.rmSync(busy + ".lock");

  // The cap: $1.00 of episodes and 100 answers to grade at $0.0079 each.
  const hundred = study("hundred", Array.from({ length: 100 }, (_, i) => answer(i, GEMINI)));
  const capped = await tool("judge-batch.mts", [hundred], { BUDGET_USD: "1.5" });
  ok("the batch judge sends nothing when the grading would take the folder past the cap", () => { assert.equal(capped.code, 3, capped.log.slice(-600)); assert.match(capped.log, /STOPPED: budget: .* grading 100 answers .* would add about \$0\.79 \(\$0\.79 of it already held\), past the \$1\.5 limit \(BUDGET_USD=1\.79 would cover it\)/); assert.equal(calls.length, 2); assert.ok(!fs.existsSync(hundred + ".lock")); });
  const fits = await tool("judge-batch.mts", [hundred], { BUDGET_USD: "1.8" });
  ok("within the cap it grades them, and what was held for them is not counted twice", () => { assert.equal(fits.code, 0, fits.log.slice(-600)); assert.match(fits.log, /graded 100 of 100 pending records/); const s = spent(path.join(dir, "hundred")); assert.equal(s.pending, 0); assert.ok(Math.abs(s.judge - 100 * 2 * 0.0022) < 1e-9, String(s.judge)); });

  // The second judge: a sample, by another model, counted in the study's own folder.
  const root = path.join(dir, "hundred"), sent = () => calls.length;
  let n = sent();
  const elsewhere = await tool("judge-second.mts", ["--runs", hundred, "--judge", SONNET, "--out", path.join(dir, "elsewhere.jsonl")]);
  ok("a second judge whose rows would land outside the study's folder is refused", () => { assert.equal(elsewhere.code, 1); assert.match(elsewhere.log, /is not a file in .*hundred, the results folder of --runs/); assert.equal(sent(), n); });
  const sameJudge = await tool("judge-second.mts", ["--runs", hundred, "--judge", GEMINI]);
  ok("the judge that graded the answers is refused as their second judge", () => { assert.equal(sameJudge.code, 1); assert.match(sameJudge.log, /is the judge that graded/); assert.equal(sent(), n); });
  // The folder has cost $1.44. An Opus judge on all 100 answers is $1.42, not the $0.80 a flat $0.008 an answer made it.
  const opus = await tool("judge-second.mts", ["--runs", hundred, "--share", "1"], { BUDGET_USD: "2.5" });
  ok("the second judge's cap check prices the judge it will use: Opus at twice Sonnet", () => { assert.equal(opus.code, 3, opus.log.slice(-600)); assert.match(opus.log, /a second grade for 100 answers by claude-opus-5-5 would add about \$1\.42/); assert.equal(sent(), n); });
  const sample = await tool("judge-second.mts", ["--runs", hundred, "--judge", SONNET, "--share", "0.05"], { BUDGET_USD: "2.5" });
  ok("a 5% sample by Claude Sonnet is graded and counted in the study's folder", () => {
    assert.equal(sample.code, 0, sample.log.slice(-600)); assert.match(sample.log, /graded 5 of 5 sampled answers/);
    const rows = load(path.join(root, "judge-second.jsonl")); assert.equal(rows.length, 5); assert.ok(rows.every((r) => r.judge === SONNET && r.firstPass === true && r.secondPass === true));
    assert.ok(Math.abs(spent(root).judge - 100 * 2 * 0.0022 - 5 * 2 * 0.0015) < 1e-9);
  });
  n = sent();
  const cut = await tool("judge-second.mts", ["--runs", hundred, "--judge", SONNET, "--share", "1", "--cap", "0.1"]);
  ok("--cap limits a Claude second judge too: the answers past it are left ungraded", () => { assert.equal(cut.code, 0, cut.log.slice(-600)); assert.match(cut.log, /spend cap \$0\.1: 81 of 95 answers left ungraded/); assert.equal(load(path.join(root, "judge-second.jsonl")).length, 19); assert.equal(sent(), n + 1); });

  // MCP-Atlas's own judge grades in batches only: a run that would grade each answer as it ends is refused.
  const inline = await tool("run.mts", ["--bench", "atlas-all", "--models", "claude-haiku-5-5", "--tasks", "t0", "--out", path.join(dir, "inline")], { ATLAS_JUDGE: GEMINI });
  ok("a run with MCP-Atlas's own judge and no deferred grading is refused before anything runs", () => { assert.equal(inline.code, 1); assert.match(inline.log, /grades in batches only: set ATLAS_DEFER_JUDGE=1/); assert.ok(!fs.existsSync(path.join(dir, "inline", "atlas-all", "runs.jsonl"))); });
  judgeServer.close();
  fs.rmSync(dir, { recursive: true });
}

section("7. MCP-Atlas's judge on sessions, against a scripted stand-in");
{
  const { judgePrompt, SCHEMA } = await import("./bench-atlas.mts");
  const cwd = path.resolve(here, ".."), dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "offline-check-judge-session-"))), work = path.join(dir, "work");
  const SONNET = "claude-sonnet-5-5", CLAIMS = ["The total is 42.", "The city is Oslo."];
  fs.mkdirSync(work);
  fs.writeFileSync(path.join(work, "tasks.json"), JSON.stringify(Array.from({ length: 8 }, (_, i) => ({ id: `t${i}`, prompt: "p", enabled: [], claims: CLAIMS, reference_answer: "" }))));
  const env = { ...process.env, ATLAS_WORK: work, RELAY_WAIT_S: "20" } as any;
  const answer = (i: number, text: string, over: object = {}) => ({ bench: "atlas", model: "claude-haiku-5-5", task: `t${i}`, rep: 0, arm: "raw", finalText: text, lastText: text, pass: false, grade: { judge: SONNET, pending: true }, at: "2026-12-10T10:00:00Z", ...over });
  const study = (name: string, rows: object[]) => {
    const file = path.join(dir, name, "atlas", "runs.jsonl");
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, rows.map((r) => JSON.stringify(r)).join("\n") + "\n");
    return file;
  };
  // In order: judged whole, empty, graded before, judged whole by a session that also ran a command of its own,
  // left half judged, a harness error, another judge's, and judged whole but rewritten before its grade is.
  const runs = study("study", [answer(0, "The total is 42, in Oslo."), answer(1, ""), answer(2, "x", { pass: true, score: 1, grade: { judge: SONNET, judgeUsd: 0.004, perClaim: [] } }), answer(3, "It is 41, in Bergen."),
    answer(4, "Forty-two."), answer(5, "y", { harnessError: "set-up failed" }), answer(6, "z", { grade: { judge: "gemini-3.1-pro-preview", pending: true } }), answer(7, "42, Oslo.")]);
  const before = fs.readFileSync(runs, "utf8").split("\n");
  const tool = (file: string, args: string[], more: object = {}) => { const r = spawnSync(file.endsWith(".py") ? "python3" : process.execPath, [...(file.endsWith(".py") ? ["-I"] : []), file, ...args], { cwd, env: { ...env, ...more }, encoding: "utf8" }); return { code: r.status, log: r.stdout + r.stderr }; };
  const planned = (...args: string[]) => tool("src/judge-session.mts", ["plan", ...args, runs]).log.split("\n").filter((l) => l.startsWith('{"plan"')).map((l) => JSON.parse(l).plan);
  const split = planned("--lanes", "2");
  const judging = (relay: string, file: string, more: object = {}) => new Promise<{ code: number | null; log: string }>((resolve) => {
    const child = spawn(process.execPath, ["src/session-relay.mts", "judge", relay, "--lane", "0/1", file], { cwd, env: { ...env, ...more } });
    let log = "";
    child.stdout.on("data", (d) => (log += d)); child.stderr.on("data", (d) => (log += d));
    child.on("close", (code) => resolve({ code, log }));
  });
  const judgeDir = path.join(dir, "judge"), relay = path.join(judgeDir, "relay-p1-0"), pass = judging(relay, runs);
  const session = (input: string, ...args: string[]) => { const r = spawnSync(process.execPath, ["src/session-relay.mts", ...args], { cwd, env, input, encoding: "utf8" }); return r.stdout + r.stderr; };
  const verdict = (claim: string, outcome: string, why: string) => JSON.stringify({ claim_text: claim, coverage_outcome: outcome, justification: why, confidence_level: 0.9 }) + "\n";
  session("", "ready", relay, "1");
  const shown = session("", "turn", relay, "1");
  const prose = session("The claim is fulfilled.\n", "turn", relay, "1", "1");
  const fenced = session("```json\n" + verdict(CLAIMS[0], "fulfilled", "It says 42.") + "```\n", "turn", relay, "1", "1");
  const misfits = [verdict(CLAIMS[0], "yes", "w"), JSON.stringify({ claim_text: CLAIMS[0], coverage_outcome: "fulfilled", justification: "w" }), JSON.stringify({ claim_text: CLAIMS[0], coverage_outcome: "fulfilled", justification: "w", confidence_level: 0.9, note: "n" })].map((a) => session(a, "turn", relay, "1", "1"));
  const stillOpen = !fs.existsSync(path.join(relay, "0001.response.json"));
  const next = session(verdict(CLAIMS[0], "fulfilled", "It says 42."), "turn", relay, "1", "1");
  const over = session(verdict(CLAIMS[1], "partially_fulfilled", "Oslo is named in passing."), "turn", relay, "1", "2");
  session("", "ready", relay, "2"); session("", "turn", relay, "2");
  session(verdict(CLAIMS[0], "not_fulfilled", "41 is given."), "turn", relay, "2", "3");
  session(verdict(CLAIMS[1], "not_fulfilled", "Bergen is given."), "turn", relay, "2", "4");
  // The third answer's session answers one claim and goes; the session sent after it finds the answer part judged.
  session("", "ready", relay, "3"); session("", "turn", relay, "3");
  session(verdict(CLAIMS[0], "fulfilled", "Forty-two is 42."), "turn", relay, "3", "5");
  session("", "ready", relay, "3");
  const taken = session("", "turn", relay, "3");
  session("", "ready", relay, "4"); session("", "turn", relay, "4");
  session(verdict(CLAIMS[0], "fulfilled", "42."), "turn", relay, "4", "7");
  session(verdict(CLAIMS[1], "fulfilled", "Oslo."), "turn", relay, "4", "8");
  const ended = await pass;
  const requests = fs.readdirSync(relay).filter((f) => f.endsWith(".request.json")).sort().map((f) => JSON.parse(fs.readFileSync(path.join(relay, f), "utf8")));
  ok("a session judging an answer is shown each claim as the request the batch judge sends: MCP-Atlas's prompt word for word, and its schema", () => {
    assert.equal(shown, `REQUEST 1\n[format]\n${JSON.stringify(SCHEMA)}\n[user]\n${judgePrompt(CLAIMS[0], "The total is 42, in Oslo.")}\n`);
    assert.deepEqual(requests.map((r) => [r.turn, r.episode, r.model, r.messages[0].content]), [0, 1, 0, 1, 0, 1, 0, 1].map((c, n) => [n + 1, (n >> 1) + 1, SONNET, judgePrompt(CLAIMS[c], ["The total is 42, in Oslo.", "It is 41, in Bergen.", "Forty-two.", "42, Oslo."][n >> 1])]));
    assert.ok(requests.every((r) => r.format.type === "json_schema" && JSON.stringify(r.format.schema) === JSON.stringify(SCHEMA)));
  });
  ok("an answer that is not the JSON the schema asks for is refused in one line, and the same request is answered again", () => {
    for (const refused of [prose, fenced]) assert.match(refused, /^session-relay: the answer must be one JSON object and nothing else[^\n]*\n$/);
    assert.match(misfits[0], /^session-relay: "coverage_outcome" must be one of: fulfilled, partially_fulfilled, not_fulfilled\.[^\n]*\n$/);
    assert.match(misfits[1], /^session-relay: the answer has no "confidence_level"/); assert.match(misfits[2], /^session-relay: the answer has "note", which the format does not/);
    assert.ok(stillOpen); assert.match(next, /^REQUEST 2\n/); assert.match(over, /^OVER/);
  });
  ok("an answer one session left part judged is ended when another arrives, and has no grade; the pass goes on to its end", () => {
    assert.match(taken, /^OVER/); assert.equal(ended.code, 0, ended.log.slice(-600));
    assert.match(ended.log, /\[3\] claude-haiku-5-5 t4 #0 raw: left pending after 1 of 2 claims: .*another session took over/);
    assert.deepEqual(load(path.join(relay, "grades.jsonl")).map((g) => [g.answer, g.line, g.coverage]), [[1, 0, 0.75], [2, 3, 0], [4, 7, 1]]);
  });
  ok("the plan gives every k-th answer to a lane and numbers each lane's answers from 1; empty answers, graded records, harness errors and another judge's records need no session", () => {
    assert.deepEqual(split.map((p: any) => [p.task, p.lane, p.answer, p.claims]), [["t0", 0, 1, 2], ["t3", 1, 1, 2], ["t4", 0, 2, 2], ["t7", 1, 2, 2]]);
  });

  // The transcripts the two whole gradings' sessions would leave: one call a line with the API's usage, then its
  // result. The second session also ran a command of its own.
  const transcripts = path.join(dir, "transcripts"), me = `node ${path.join(cwd, "src/session-relay.mts")}`;
  fs.mkdirSync(transcripts);
  const transcript = (name: string, n: number, turn: number, own: string[] = []) => {
    const calls: [string, string][] = [...own.map((c) => [c, "x"] as [string, string]), [`${me} ready ${relay} ${n}`, "ready\n"], [`${me} turn ${relay} ${n}`, `REQUEST ${turn}\n[format]\n`],
      [`${me} turn ${relay} ${n} ${turn} <<'ANSWER'\n{}\nANSWER`, `REQUEST ${turn + 1}\n[format]\n`], [`${me} turn ${relay} ${n} ${turn + 1} <<'ANSWER'\n{}\nANSWER`, `OVER: episode ${n} has ended\n`]];
    const said = (k: number, content: object[]) => ({ type: "assistant", effort: "medium", timestamp: `2026-12-10T10:00:0${k}.000Z`, message: { id: `m${k}`, model: SONNET, usage: { input_tokens: 10, cache_read_input_tokens: 5000 + 400 * k, cache_creation_input_tokens: 0, output_tokens: 120 }, content } });
    const rows = [...calls.flatMap(([command, result], k) => [said(k, [{ type: "tool_use", id: `u${k}`, name: "Bash", input: { command } }]), { type: "user", message: { content: [{ type: "tool_result", tool_use_id: `u${k}`, content: result }] } }]), said(calls.length, [{ type: "text", text: "done" }])];
    fs.writeFileSync(path.join(transcripts, name), rows.map((r) => JSON.stringify(r)).join("\n") + "\n");
  };
  transcript("first.jsonl", 1, 1); transcript("fourth.jsonl", 4, 7); transcript("second.jsonl", 2, 3, ["ls /tmp"]);
  const moved = JSON.stringify({ ...answer(7, "42, Oslo."), at: "2026-12-10T11:00:00Z" });
  fs.writeFileSync(runs, [...before.slice(0, 7), moved, ""].join("\n"));
  const applied = tool("session-run/judge_apply.py", [judgeDir, "p1", transcripts, runs]), after = fs.readFileSync(runs, "utf8").split("\n"), graded = after.filter(Boolean).map((l) => JSON.parse(l));
  ok("the grade of a session that kept to the relay's commands is written as the batch judge writes one, with its session named; every other line is as it was", () => {
    assert.equal(applied.code, 0, applied.log.slice(-800));
    assert.deepEqual([graded[0].pass, graded[0].score, graded[0].grade.judge, graded[0].grade.pending], [true, 0.75, SONNET, undefined]);
    assert.deepEqual(graded[0].grade.perClaim, [{ claim: CLAIMS[0], outcome: "fulfilled", reason: "It says 42." }, { claim: CLAIMS[1], outcome: "partially_fulfilled", reason: "Oslo is named in passing." }]);
    assert.deepEqual([graded[0].grade.session.transcript, graded[0].grade.session.effort], ["first.jsonl", "medium"]);
    for (const i of [2, 5, 6]) assert.equal(after[i], before[i]);
    assert.ok(!fs.existsSync(runs + ".lock"));
  });
  ok("an empty answer is scored 0 with no session and no request", () => {
    assert.deepEqual([graded[1].pass, graded[1].score, graded[1].grade.session, graded[1].grade.pending], [false, 0, undefined, undefined]);
    assert.deepEqual(graded[1].grade.perClaim.map((c: any) => [c.outcome, c.reason]), [["not_fulfilled", "empty response"], ["not_fulfilled", "empty response"]]);
    assert.equal(requests.length, 8);
  });
  ok("the grade of a session that ran a command of its own is thrown away, and its answer and the part-judged one stay pending for the next pass", () => {
    assert.match(applied.log, /pass p1: 4 answers given to sessions: kept 2, thrown 1, lost 0, unfinished 1/); assert.match(applied.log, /thrown +relay-p1-0 answer 2: Bash: \{"command": "ls \/tmp"\}/);
    assert.equal(after[3], before[3]); assert.equal(after[4], before[4]);
    assert.deepEqual(load(path.join(judgeDir, "p1-sessions.jsonl")).map((s) => [s.transcript, s.state, s.claims, s.sessionTokens > 0]), [["first.jsonl", "kept", 2, true], ["fourth.jsonl", "kept", 2, true], ["second.jsonl", "thrown", 2, true]]);
  });
  ok("a grade is not written to a record whose line changed after it was judged: the record as it now stands is judged in the next pass", () => {
    assert.equal(after[7], moved);
    assert.deepEqual(planned().map((p: any) => [p.task, p.answer]), [["t3", 1], ["t4", 2], ["t7", 3]]);
  });
  const kept = path.join(judgeDir, "p1-kept.jsonl"), again = tool("src/judge-session.mts", ["write", "--kept", kept, runs]);
  fs.writeFileSync(runs + ".lock", `${process.pid} run.mts`);
  const busy = tool("src/judge-session.mts", ["write", "--kept", kept, runs]);
  fs.rmSync(runs + ".lock");
  ok("a record graded once is not graded again, and nothing is written while a runner holds the file", () => {
    assert.equal(again.code, 0, again.log.slice(-600)); assert.match(again.log, /0 answers graded by sessions, 0 empty answers scored 0, 3 still pending/);
    assert.equal(busy.code, 1); assert.match(busy.log, new RegExp(`skipped: run\\.mts \\(pid ${process.pid}\\) is working on`));
    assert.equal(fs.readFileSync(runs, "utf8"), after.join("\n"));
  });

  // No session comes: each answer's first claim is refused after RELAY_PATIENCE_S, and the pass does not wait
  // through the rest of a long list.
  const silent = study("silent", [0, 3, 4, 7].map((i) => answer(i, "An answer."))), unheard = await judging(path.join(dir, "judge-silent", "relay-p1-0"), silent, { RELAY_PATIENCE_S: "1" });
  ok("a pass that no session answers ends after three answers, with nothing graded", () => {
    assert.equal(unheard.code, 2, unheard.log.slice(-600)); assert.match(unheard.log, /STOPPED: three answers in a row were not graded/);
    assert.equal(fs.readdirSync(path.join(dir, "judge-silent", "relay-p1-0")).filter((f) => f.endsWith(".request.json")).length, 3);
    assert.ok(!fs.existsSync(path.join(dir, "judge-silent", "relay-p1-0", "grades.jsonl")));
  });

  // An episode with no system prompt (MCP-Atlas with native tools): its first request is its session's to answer.
  const bare = path.join(dir, "bare"), request = (turn: number, more: object) => fs.writeFileSync(path.join(bare, `000${turn}.request.json`), JSON.stringify({ turn, episode: 1, model: "claude-haiku-5-5", ...more }));
  fs.mkdirSync(bare);
  request(1, { tools: [{ name: "fetch_fetch", input_schema: { type: "object" } }], messages: [{ role: "user", content: "the task" }] });
  session("", "ready", bare, "1");
  const firstKept = !fs.existsSync(path.join(bare, "0001.response.json"));
  fs.writeFileSync(path.join(bare, "0001.response.json"), JSON.stringify([{ type: "tool_use", name: "fetch_fetch", input: {} }]));
  request(2, { messages: [{ role: "user", content: [{ type: "tool_result", tool_use_id: "t", content: "a page" }] }] });
  session("", "ready", bare, "1");
  ok("a session arriving at the first request of an episode that has no system prompt may answer it, and one arriving after its first answer ends it", () => {
    assert.ok(firstKept); assert.match(JSON.parse(fs.readFileSync(path.join(bare, "0002.response.json"), "utf8")).abandoned, /another session took over/);
  });

  // The episode brief is part of what the study froze. It names the relay by its path, which differs by checkout.
  const briefOf = (kind: string) => session("", kind, "/LANEDIR", "77777").split(path.join(cwd, "src/session-relay.mts")).join("RELAY");
  ok("the episode brief is the frozen one, and a judging session is given a text of its own", () => {
    assert.equal(createHash("sha256").update(briefOf("brief")).digest("hex"), "7316c8d485e20b023cfc7b681e484cd17b9ba266490c10c2024f0461306ec600");
    assert.notEqual(briefOf("judge-brief"), briefOf("brief")); assert.match(briefOf("judge-brief"), /RELAY turn \/LANEDIR 77777 N <<'ANSWER'/);
  });
  fs.rmSync(dir, { recursive: true });
}

server.close();
fs.rmSync(outDir, { recursive: true });
fs.rmSync(workspace, { recursive: true });
console.log(failed ? `\n${failed} check(s) FAILED` : "\nall checks passed");
process.exitCode = failed ? 1 : 0;
