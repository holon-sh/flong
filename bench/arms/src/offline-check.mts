// Checks of the harness's cost, guard and vendor code that call no model and cost nothing. Run it before any paid
// run, and after any change to models.json, src/agent.mts, src/openai-agent.mts or src/tripwires.mts:
//
//   node src/offline-check.mts
//
//   1. models.json reproduces the cost of every stored record that keeps its per-request usage.
//   2. A model that is not listed, or has no price, cannot run.
//   3. The tripwires stay quiet over the stored pilots replayed in order, and each fires on the fault it is for.
//   4. Each vendor's client, against a stand-in server on this machine: the requests it sends, the usage and cost it
//      records, what it does with unreadable arguments and a response without usage, and the episode ceiling.
//   5. The runner itself (src/run.mts on src/bench-selfcheck.mts) against the same server: what a record keeps, a
//      tripwire stopping the run and --ack resuming it, and the spend guard. Needs a built flong, as any run does.

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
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
    res.end(JSON.stringify(script(seen.length, body)));
  });
});
await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${(server.address() as any).port}`;
Object.assign(process.env, { OPENAI_BASE_URL: base, ZAI_BASE_URL: base, TOGETHER_BASE_URL: base, OPENAI_API_KEY: "test-openai", ZAI_API_KEY: "test-zai", TOGETHER_API_KEY: "test-together", OPENAI_AGENT_RETRIES: "0" });

const { modelOf, turnCost, pricedAsOf } = await import("./models.mts");
const { check, imbalance, chiSquareTail, LIMITS } = await import("./tripwires.mts");
const { runEpisode } = await import("./agent.mts");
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
ok("cache does not fire on two cold episodes and a warm one", () => assert.deepEqual(check([rec({ perTurn: cold, task: "t/1" }), rec({ perTurn: cold, task: "t/2" }), rec({ task: "t/3" })], 0), []));
fires("first-request", [rec(), rec({ arm: "flong-next", perTurn: [[4, 0, 2400, 60], [2, 2400, 200, 90]] })]);
fires("shared-prefix", Array.from({ length: LIMITS.sharedPrefixEpisodes }, (_, i) => rec({ task: `t/${i}`, perTurn: [[4, 900, 200, 60], [2, 1100, 200, 90], [2, 1300, 300, 150]] })));
const broken = (i: number) => rec({ task: `t/${i}`, arm: ["raw", "raw-compact", "flong-next-full", "flong-next"][i % 4], harnessError: "server gone", turns: 0, perTurn: [], pass: false });
fires("harness-errors", [broken(0), broken(1)]);
ok("one job failing in every arm is not enough", () => assert.deepEqual(check([0, 1, 2, 3].map((i) => ({ ...broken(i), task: "t/0" })), 0), []));
ok("harness errors before this run started do not count", () => assert.deepEqual(check([broken(0), broken(1), rec({ task: "t/9" }), broken(2)], 2), []));
fires("arm-imbalance", [...Array.from({ length: 160 }, (_, i) => rec({ task: `t/${i}`, arm: ["raw", "raw-compact", "flong-next-full", "flong-next"][i % 4] })), ...Array.from({ length: 12 }, (_, i) => rec({ task: `u/${i}`, arm: "flong-next", stop: "refusal", pass: false }))], 172 - 1);
fires("no-passes", Array.from({ length: LIMITS.noPassAfter }, (_, i) => rec({ task: `notion/x/${i}`, pass: false })));
ok("no-passes waits for grades that are pending", () => assert.deepEqual(check(Array.from({ length: LIMITS.noPassAfter }, (_, i) => rec({ task: `notion/x/${i}`, pass: false, grade: { pending: true } })), 0), []));

section("4. vendor clients against a stand-in server");
const workspace = fs.mkdtempSync(path.join(os.tmpdir(), "offline-check-"));
fs.mkdirSync(path.join(workspace, "servers"));
const episode = (model: string, over: object = {}) => {
  seen.length = 0;
  return runEpisode({ client: openaiClient() as any, model, arm: "raw", system: "You are a careful agent.", prompt: "List the workspace, then say done.", servers: [], workspace, maxTurns: 20, maxTokens: 4096, effort: "medium", ...over });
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
  ok(`${model}: requests carry the vendor's model id, its fixed setting, the tools and the key`, () => {
    assert.ok(seen.every((s) => s.path === "/chat/completions" && s.auth === `Bearer test-${modelOf(model).provider}`));
    assert.ok(reqs.every((b) => b.model === apiModel && b.max_tokens === 4096 && b.tools.length === 3 && b.tools[0].function.name === "execute" && b.messages[0].role === "system"));
    assert.deepEqual(reqs.map((b) => b.reasoning_effort), model === "glm-5.4" ? ["high", "high", "high"] : [undefined, undefined, undefined]);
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
    assert.ok(reqs.every((b) => b.model === "gpt-6.2-sol" && b.store === false && b.include[0] === "reasoning.encrypted_content" && b.reasoning.effort === "medium" && b.max_output_tokens === 4096 && b.instructions.startsWith("You are a careful agent.") && b.tools[0].type === "function" && b.tools[0].name === "execute"));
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
    assert.ok(reqs.every((b) => b.model === "claude-haiku-5-5" && b.cache_control.type === "ephemeral" && b.output_config.effort === "medium" && b.tools.length === 3 && b.system[0].text.startsWith("You are a careful agent.")));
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
  const child = spawn(process.execPath, ["src/run.mts", "--bench", "selfcheck", "--models", "deepseek-v4.1-flash", "--arms", "raw,raw-compact", "--out", out, ...extra], { cwd: path.resolve(here, ".."), env: { ...process.env, ...env } as any });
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
  ok("a healthy run finishes: 12 episodes, each with its price date, its setting, timings and a priced cost", () => {
    assert.equal(healthy.code, 0, healthy.log.slice(-600));
    const rs = recordsOf("healthy");
    assert.equal(rs.length, 12);
    assert.ok(rs.every((r) => r.pass && r.stop === "answered" && r.priced === pricedAsOf && JSON.stringify(r.request) === "{}" && r.perTurnMs.length === 4 && r.costUsdTiered > 0 && r.rawUsage === undefined));
    const t = JSON.parse(fs.readFileSync(path.join(outDir, "healthy", "selfcheck", "transcripts", "deepseek-v4.1-flash__check_one__0__raw.json"), "utf8"));
    assert.equal(t.usage.length, 4); assert.equal(t.usage[1].prompt_tokens, 1600);
    assert.ok(!fs.existsSync(path.join(outDir, "healthy", "selfcheck", "pauses.jsonl")));
  });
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
  const capped = await runner(path.join(outDir, "capped"), [], { BUDGET_USD: "0.002" });
  ok("BUDGET_USD stops the run mid-job with exit code 3, within one episode of the limit", () => {
    assert.equal(capped.code, 3, capped.log.slice(-600));
    const rs = recordsOf("capped"), spent = rs.reduce((n, r) => n + r.costUsdTiered, 0), each = rs[0].costUsdTiered;
    assert.ok(rs.length < 12 && rs.length % 2 === 1, `${rs.length} records`); assert.ok(spent >= 0.002 - each && spent < 0.002 + each, `spent ${spent}, ${each} an episode`);
    assert.match(capped.log, /STOPPED: budget/);
  });
  script = () => ({ choices: [{ finish_reason: "stop", message: { role: "assistant", content: "done" } }] });
  const broken = await runner(path.join(outDir, "broken"));
  ok("harness errors in two jobs stop the run", () => { assert.equal(broken.code, 2, broken.log.slice(-600)); assert.equal(recordsOf("broken").length, 3); assert.match(broken.log, /STOPPED: harness-errors/); });
}
const unpriced = await new Promise<string>((resolve) => { const c = spawn(process.execPath, ["src/run.mts", "--bench", "selfcheck", "--models", "gpt-9", "--out", path.join(outDir, "unpriced")], { cwd: path.resolve(here, "..") }); let log = ""; c.stderr.on("data", (d) => (log += d)); c.on("close", (code) => resolve(`${code} ${log}`)); });
ok("the runner refuses a model that is not in models.json before anything else", () => { assert.match(unpriced, /^1 /); assert.match(unpriced, /gpt-9 is not in models\.json/); assert.ok(!fs.existsSync(path.join(outDir, "unpriced", "selfcheck", "runs.jsonl"))); });

server.close();
fs.rmSync(outDir, { recursive: true });
fs.rmSync(workspace, { recursive: true });
console.log(failed ? `\n${failed} check(s) FAILED` : "\nall checks passed");
process.exitCode = failed ? 1 : 0;
