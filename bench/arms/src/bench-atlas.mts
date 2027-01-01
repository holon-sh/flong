// MCP-Atlas (scaleapi/mcp-atlas at f8c0e6e; tasks from Hugging Face ScaleAI/MCP-Atlas at 8c563b55).
//
// What is MCP-Atlas's own: the task text (sent as the only message: MCP-Atlas uses no system
// prompt), each task's list of enabled tools (distractors included), the servers, their versions
// and data (the published sandbox image), the limits (256 turns, 100 tool calls), the tool-result
// conventions (an empty result reads "success"; met-museum objects are fetched without images), and
// the grader: the final answer is checked claim by claim with MCP-Atlas's judge prompt and schema,
// fulfilled 1, partly 0.5, not 0, and the task passes at a mean of 0.75 or more.
//
// What differs, and why:
//  - The servers are reached over MCP itself (stdio, inside the sandbox container, with the
//    environment the sandbox gives them), not through the sandbox's REST layer. That layer passes on
//    only a result's content blocks and drops its structured content, which a typed client needs;
//    every arm gets the same servers the same way. The layer's 48-hour result cache goes with it.
//  - The judge is JUDGE below: Claude by default, as the pilots ran, or MCP-Atlas's own judge model with
//    ATLAS_JUDGE=gemini-3.1-pro-preview (src/judge-gemini.mts), which grades in batches only, so the run defers
//    grading (ATLAS_DEFER_JUDGE=1) and src/judge-batch.mts grades each answer once with the judge its record names.
//    A run on a subscription has no API to grade with: it defers too, and src/judge-session.mts has sessions grade.
//    The judge sees only the claim and the answer, never the arm. Claude samples at the model's default
//    temperature: the current Claude models take no temperature (MCP-Atlas asks for 0, and Gemini is given 0).
//  - Each episode gets a fresh container. MCP-Atlas runs every task against one long-lived sandbox,
//    so a memory, file or code-executor workspace one run writes is there for the next; here no arm
//    or task can see another's writes.
//  - A server that needs a key runs for real when the keys file has its key, as MCP-Atlas's sandbox decides it
//    (KEYS below). Without its key it is a stub (stubServer below): it lists the server's real tools, read once
//    from the sandbox image with placeholder keys (atlas/stub-tools.json), and answers every call with an error.
//    MCP-Atlas's own sandbox leaves a server without its key out of the tool list. Tasks are limited to those
//    whose reference solution calls only servers that run for real here (see atlas/prepare.py).

import { execFile } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import Anthropic from "@anthropic-ai/sdk";
import type { CallToolResult, Tool } from "@modelcontextprotocol/sdk/types.js";
import type { Adapter, BenchTask } from "./run.mts";
import { connect, type Connected } from "./servers.mts";

const here = path.dirname(fileURLToPath(import.meta.url));
const WORK = process.env.ATLAS_WORK ?? path.resolve(here, "../.work/atlas");  // the override is for src/offline-check.mts
// The published sandbox image after one start-up (its server packages resolved and cached, and
// desktop-commander limited to /data, as the sandbox does when it starts); /data is untouched.
const IMAGE = process.env.ATLAS_IMAGE ?? "flong-atlas-env:1.2.8";
// The certificate bundle of the pilot machine's proxy, mounted where it exists.
const CA = process.env.ATLAS_CA ?? "/root/.ccr/ca-bundle.crt";
export const JUDGE = process.env.ATLAS_JUDGE ?? "claude-sonnet-5-5";
const run = promisify(execFile);

interface AtlasTask extends BenchTask { enabled: string[]; claims: string[]; reference_answer: string }

// The environment MCP-Atlas's client gives a stdio server: these variables and the server's own.
export const BASE_ENV = { HOME: "/root", LOGNAME: "root", USER: "root", SHELL: "/bin/sh", TERM: "xterm", PATH: "/usr/local/bin:/usr/local/sbin:/usr/sbin:/usr/bin:/sbin:/bin" };
type Server = { command: string; args: string[]; env?: Record<string, string> };
const config = (): Record<string, Server> => JSON.parse(fs.readFileSync(path.join(WORK, "mcp_server_config.json"), "utf8")).mcpServers;

// The keys of the servers that need one: NAME=value lines in a file kept out of the repository. A server's entry
// in the config asks for its keys as ${NAME}, and gets those and no others.
const KEYS = process.env.ATLAS_KEYS ?? path.resolve(here, "../.work/atlas-keys.env");
const keys = (): Record<string, string> => Object.fromEntries((fs.existsSync(KEYS) ? fs.readFileSync(KEYS, "utf8") : "").split("\n")
  .flatMap((line) => { const m = line.match(/^(\w+)=(\S.*)$/); return m ? [[m[1], m[2].trim()]] : []; }));
const asked = (s: Server) => [...JSON.stringify(s).matchAll(/\$\{(\w+)\}/g)].map((m) => m[1]);
const filled = (text: string, have: Record<string, string>) => text.replace(/\$\{(\w+)\}/g, (_, name) => have[name] ?? "");
// A text with the keys taken out of it, whole or as the name and password of an address.
export const withoutKeys = (text: string) => Object.values(keys()).reduce((t, key) => t.split(key).join("<key>"), text).replace(/:\/\/[^@\s\/]+@/g, "://<key>@");
// The servers that need a key and have every key they ask for.
export const keyedServers = (): string[] => { const have = keys(); return Object.entries(config()).filter(([, s]) => asked(s).length && asked(s).every((k) => have[k])).map(([name]) => name); };

// One MCP-Atlas server, restricted to the task's enabled tools. Code mode names it with a valid
// identifier (desktop-commander -> desktop_commander); the tools arm keeps MCP-Atlas's tool names.
async function atlasServer(container: string, server: string, enabled: Set<string> | "all"): Promise<Connected> {
  const c = config()[server], have = keys();
  const env = Object.entries({ ...BASE_ENV, ...(c.env ?? {}) }).map(([k, v]) => `${k}=${filled(v, have)}`);
  const conn = await connect({ name: server, command: "docker", args: ["exec", "-i", "-w", "/agent-environment", container, "env", "-i", ...env, c.command, ...c.args.map((a) => filled(a, have))] });
  // What a server wrote before it dropped goes into the episode's record.
  const stderrTail = () => withoutKeys(conn.stderrTail?.() ?? "");
  const tools: Tool[] = conn.tools.filter((t) => enabled === "all" || enabled.has(`${server}_${t.name}`));
  return {
    name: server.replace(/[^A-Za-z0-9_$]/g, "_"), toolPrefix: server, tools, close: conn.close, stderrTail,
    client: {
      callTool: (async (params: { name: string; arguments?: Record<string, unknown> }) => {
        // A name the server does not have is unknown, in the words MCPMark's servers use; a real tool outside the
        // task's set is not enabled. Neither lists the tools: that is part of what flong's client adds.
        // A real tool outside the task's set is not enabled (MCP-Atlas's rule). A name the server does not have goes
        // to the server, which answers in its own words, as a raw MCP client would see.
        if (!tools.some((t) => t.name === params.name) && conn.tools.some((t) => t.name === params.name)) throw new Error(`Tool ${server}_${params.name} is not enabled for this task`);
        const args = { ...(params.arguments ?? {}) };
        if (server === "met-museum" && params.name === "get-museum-object") args.returnImage = false;
        // MCP-Atlas's 60-second limit is applied by the harness (agent.mts), without cancelling.
        const r = (await conn.client.callTool({ name: params.name, arguments: args }, undefined, { timeout: 3_600_000 })) as CallToolResult;
        const hasText = (r.content ?? []).some((p: any) => p.type === "text" && p.text.trim() !== "");
        return r.isError || hasText ? r : { ...r, content: [{ type: "text", text: "success" }] };
      }) as any,
    },
  };
}

// The tool lists of the servers that need a key and have none here, as the sandbox image gives them with a
// placeholder for each key.
const STUBS = path.resolve(here, "../atlas/stub-tools.json");
export const stubTools = (): Record<string, Tool[]> => {
  if (!fs.existsSync(STUBS)) return {};
  const real = new Set(keyedServers());
  return Object.fromEntries(Object.entries(JSON.parse(fs.readFileSync(STUBS, "utf8")).servers as Record<string, Tool[]>).filter(([server]) => !real.has(server)));
};
export const stubError = (server: string) => `Error: the ${server} server has no credentials in this environment, so its tools cannot be called.`;

// A keyed server with no key: its real tools, restricted to the task's enabled ones like any other server, and
// one answer to every call. Nothing runs in the container for it.
function stubServer(server: string, all: Tool[], enabled: Set<string> | "all"): Connected {
  const tools = all.filter((t) => enabled === "all" || enabled.has(`${server}_${t.name}`));
  return {
    name: server.replace(/[^A-Za-z0-9_$]/g, "_"), toolPrefix: server, tools, close: async () => {},
    client: {
      callTool: (async (params: { name: string }) => {
        if (!tools.some((t) => t.name === params.name) && all.some((t) => t.name === params.name)) throw new Error(`Tool ${server}_${params.name} is not enabled for this task`);
        if (!all.some((t) => t.name === params.name)) throw new Error(`Unknown tool: ${params.name}`);
        return { isError: true, content: [{ type: "text", text: stubError(server) }] } as CallToolResult;
      }) as any,
    },
  };
}

// MCP-Atlas's judge prompt and schema (services/scoring/score_claims.py), word for word.
export const judgePrompt = (claim: string, response: string) => `You are evaluating how well a model's response addresses a specific expert-defined claim.
SCORING CRITERIA:
- fulfilled: Claim is completely and accurately addressed. The response covers all key details.
- partially_fulfilled: Claim is partially addressed. The response covers some but not all key details.
- not_fulfilled: Claim is not addressed. The response does not include any key details.
NUMERICAL COMPARISON GUIDELINES:
- For numerical values, use reasonable approximation thresholds:
  * Exact match NOT required for decimals
  * Values within 5% of the claimed number are considered matching
  * For percentages, ±1 percentage points is acceptable
  * Round to appropriate significant figures based on context
- Consider the precision appropriate to the domain:
  * Scientific measurements may need higher precision
  * General statistics/estimates can have looser matching
  * Financial figures should match to reasonable business precision (e.g., millions/billions don't need exact cents)
- If a number is expressed differently but mathematically equivalent (e.g., "0.5" vs "50%" vs "half"), consider it a match
CLAIM TO EVALUATE:
${claim}
MODEL RESPONSE TO ANALYZE:
${response}
INSTRUCTIONS:
1. Determine if the core requirement of the claim is met in the response
2. Check if all key components from the claim appear substantively in the response
   - For numerical values, apply the flexible matching guidelines above
   - Focus on whether the same magnitude and meaning are conveyed
3. Assign the appropriate coverage_outcome
4. Provide specific justification referencing what was/wasn't covered
   - When numbers differ slightly, note if they're within acceptable range
5. Provide a confidence level (0.0-1.0) for your assessment
Be rigorous but fair in your assessment. Focus on whether the response conveys the same information as the claim, not on exact numerical precision unless precision is critical to the claim's meaning.`;
export const SCHEMA = {
  type: "object", additionalProperties: false,
  properties: { claim_text: { type: "string" }, coverage_outcome: { type: "string", enum: ["fulfilled", "partially_fulfilled", "not_fulfilled"] }, justification: { type: "string" }, confidence_level: { type: "number" } },
  required: ["claim_text", "coverage_outcome", "justification", "confidence_level"],
};
export const SCORE: Record<string, number> = { fulfilled: 1, partially_fulfilled: 0.5, not_fulfilled: 0 };

let anthropic: Anthropic | undefined;
export const judgeCost = { usd: 0 };
// One claim's request, the same whether sent alone or in a batch.
export const judgeParams = (claim: string, text: string, model: string) => ({
  model, max_tokens: 2000, messages: [{ role: "user", content: judgePrompt(claim, text) }],
  output_config: { format: { type: "json_schema", schema: SCHEMA } },
}) as Anthropic.MessageCreateParamsNonStreaming;
const judgePrice = (model: string) => model.includes("haiku") ? [0.1, 0.5] : model.includes("opus") ? [4, 20] : [2, 10];
export const coverageOf = (perClaim: { outcome: string }[]) => Math.round((perClaim.reduce((n, c) => n + (SCORE[c.outcome] ?? 0), 0) / perClaim.length) * 1000) / 1000;
export const emptyResponse = (response: string) => !response.trim() || response.startsWith("ERROR:");

// The judge through the Message Batches API: the same requests at half the price. Each answer's claims go in one
// batch; a claim whose request fails is sent again, up to three times in all. An answer with a claim still ungraded
// comes back null, so its record stays ungraded rather than scored as not fulfilled.
// With resume, the first batch is not sent: the results of that earlier batch, sent for the same items in the same
// order, are collected instead (a judge run that stopped while its batch was still queued).
export async function batchJudge(items: { claims: string[]; response: string }[], model = JUDGE, log = console.log, resume?: string) {
  anthropic ??= new Anthropic({ maxRetries: 8, timeout: 600_000 });
  const price = judgePrice(model);
  const res = items.map((it) => emptyResponse(it.response)
    ? { coverage: 0, perClaim: it.claims.map((claim) => ({ claim, outcome: "not_fulfilled", reason: "empty response" })), usd: 0, done: true }
    : { coverage: 0, perClaim: it.claims.map((claim) => ({ claim, outcome: "", reason: "" })), usd: 0, done: false });
  let todo: [number, number][] = items.flatMap((it, i) => res[i].done ? [] : it.claims.map((_, j) => [i, j] as [number, number]));
  for (let attempt = 0; attempt < 3 && todo.length; attempt++) {
    const failed: [number, number][] = [];
    for (let k = 0; k < todo.length; k += 5_000) {
      const chunk = todo.slice(k, k + 5_000);
      const batch = resume && attempt === 0 && k === 0 ? await anthropic.messages.batches.retrieve(resume)
        : await anthropic.messages.batches.create({ requests: chunk.map(([i, j]) => ({ custom_id: `i${i}-c${j}`, params: judgeParams(items[i].claims[j], items[i].response.slice(0, 500_000), model) })) } as any);
      log(`batch ${batch.id}: ${chunk.length} claims (attempt ${attempt + 1})`);
      let b = batch;
      while (b.processing_status !== "ended") { await new Promise((r) => setTimeout(r, 30_000)); b = await anthropic.messages.batches.retrieve(batch.id); }
      const seen = new Set<string>();
      for await (const r of await anthropic.messages.batches.results(batch.id)) {
        const [i, j] = r.custom_id.slice(1).split("-c").map(Number);
        seen.add(r.custom_id);
        try {
          if (r.result.type !== "succeeded") throw new Error(r.result.type);
          const msg = r.result.message;
          const o = JSON.parse(msg.content.filter((c): c is Anthropic.TextBlock => c.type === "text").map((c) => c.text).join(""));
          res[i].perClaim[j] = { claim: items[i].claims[j], outcome: o.coverage_outcome, reason: String(o.justification).slice(0, 400) };
          const cost = 0.5 * (msg.usage.input_tokens * price[0] + msg.usage.output_tokens * price[1]) / 1e6;
          res[i].usd += cost; judgeCost.usd += cost;
        } catch { failed.push([i, j]); }
      }
      for (const [i, j] of chunk) if (!seen.has(`i${i}-c${j}`)) failed.push([i, j]);
    }
    todo = failed;
  }
  const ungraded = new Set(todo.map(([i]) => i));
  return res.map((r, i) => ungraded.has(i) ? null : { coverage: r.done ? 0 : coverageOf(r.perClaim), perClaim: r.perClaim, usd: r.usd });
}
export async function judge(claims: string[], response: string, model = JUDGE) {
  anthropic ??= new Anthropic({ maxRetries: 8, timeout: 600_000 });
  // MCP-Atlas scores an empty or failed response 0 without asking the judge, and truncates at 500k characters.
  if (!response.trim() || response.startsWith("ERROR:")) return { coverage: 0, perClaim: claims.map((claim) => ({ claim, outcome: "not_fulfilled", reason: "empty response" })), usd: 0 };
  const text = response.slice(0, 500_000);
  let usd = 0;
  const perClaim = await Promise.all(claims.map(async (claim) => {
    try {
      const res = await anthropic!.messages.create(judgeParams(claim, text, model));
      const price = judgePrice(model);
      const cost = (res.usage.input_tokens * price[0] + res.usage.output_tokens * price[1]) / 1e6;
      judgeCost.usd += cost; usd += cost;
      const out = JSON.parse(res.content.filter((b): b is Anthropic.TextBlock => b.type === "text").map((b) => b.text).join(""));
      return { claim, outcome: out.coverage_outcome as string, reason: String(out.justification).slice(0, 400) };
    } catch (e) {
      return { claim, outcome: "not_fulfilled", reason: `Evaluation failed: ${(e as Error).message.slice(0, 200)}` };  // as MCP-Atlas does
    }
  }));
  const coverage = Math.round((perClaim.reduce((n, c) => n + (SCORE[c.outcome] ?? 0), 0) / claims.length) * 1000) / 1000;
  return { coverage, perClaim, usd };
}

const adapter: Adapter = {
  name: "atlas",
  system: "",  // MCP-Atlas sends the task as the only message
  maxTurns: 256,
  maxToolCalls: 100,
  maxTokens: 32768,  // MCP-Atlas sets none; this never binds in the pilots
  toolTimeoutMs: 60_000,  // MCP-Atlas's tool-call timeout
  ready() {
    if (JUDGE.startsWith("gemini") && process.env.ATLAS_DEFER_JUDGE !== "1") throw new Error(`ATLAS_JUDGE=${JUDGE} grades in batches only: set ATLAS_DEFER_JUDGE=1, and grade with src/judge-batch.mts`);
  },
  async tasks(ids) {
    const all: AtlasTask[] = JSON.parse(fs.readFileSync(path.join(WORK, "tasks.json"), "utf8"));
    const byId = new Map(all.map((t) => [t.id, t]));
    return ids.map((id) => {
      const t = byId.get(id);
      if (!t) throw new Error(`no MCP-Atlas task ${id}`);
      return t;
    });
  },
  async prepare(task, slot) {
    const t = task as AtlasTask;
    const available = config();
    // Servers in the order MCP-Atlas's sandbox lists them; tools of servers it does not run are
    // dropped, as MCP-Atlas does (here that includes weather, which does not start in this network).
    // A server that needs a key is there for real with its key, and without it as a stub if its tool list is on
    // file, in the same place in that order.
    const stubs = stubTools(), real = keyedServers();
    const servers = Object.keys(available).filter((s) => (KEYLESS_SERVERS.includes(s) || real.includes(s) || s in stubs) && t.enabled.some((n) => n.startsWith(s + "_")));
    const enabled = new Set(t.enabled);
    return start(slot, servers, enabled, stubs);
  },
  async grade(task, episode) {
    const t = task as AtlasTask;
    // MCP-Atlas grades the last assistant message with text, whether or not the episode ended with an answer.
    // With ATLAS_DEFER_JUDGE=1 the answer is graded later, in a batch (src/judge-batch.mts) or by a session
    // (src/judge-session.mts).
    if (process.env.ATLAS_DEFER_JUDGE === "1") return { pass: false, score: undefined, details: { judge: JUDGE, pending: true } };
    const g = await judge(t.claims, episode.lastText ?? episode.finalText);
    return { pass: g.coverage >= 0.75, score: g.coverage, details: { judge: JUDGE, judgeUsd: g.usd, perClaim: g.perClaim } };
  },
};
export default adapter;

// A fresh sandbox container with the given servers.
async function start(slot: string, servers: string[], enabled: Set<string> | "all", stubs: Record<string, Tool[]> = {}) {
    const container = `atlas-${process.pid}-${slot}-${Date.now()}`;  // unique across concurrent runs
    await run("docker", ["run", "-d", "--name", container, "--network", "host", ...(fs.existsSync(CA) ? ["-v", `${CA}:/ca.crt:ro`] : []), "--entrypoint", "sleep", IMAGE, "infinity"]);
    return {
      servers: servers.map((s) => ({ name: s, open: async () => (s in stubs ? stubServer(s, stubs[s], enabled) : atlasServer(container, s, enabled)) })),
      cleanup: async () => { await run("docker", ["rm", "-f", container]).catch(() => {}); },
    };
}

// The 19 keyless servers that start in this environment (weather does not; whois starts but its
// calls fail here, as in the task-list condition).
export const KEYLESS_SERVERS = ["arxiv", "calculator", "cli-mcp-server", "clinicaltrialsgov-mcp-server", "context7", "ddg-search", "desktop-commander", "fetch", "filesystem", "git",
  "mcp-code-executor", "mcp-server-code-runner", "memory", "met-museum", "open-library", "osm-mcp-server", "pubmed", "whois", "wikipedia"];

// A variant, not MCP-Atlas as published: every keyless server is connected with all its tools
// (132), instead of each task's enabled list (median 15). Everything else is the benchmark's own.
// It models an agent connected to many MCP servers, where finding the right tool means reading
// more description, the cost a compact typed client could cut.
export const allServers: Adapter = {
  ...adapter,
  name: "atlas-all",
  async prepare(_task, slot) {
    const available = config();
    return start(slot, Object.keys(available).filter((s) => KEYLESS_SERVERS.includes(s)), "all");
  },
};

// Ten runnable keyless tasks spanning 3 to 7 reference tool calls and nine servers.
export const PILOT = [
  "686d2c79e1db37ea23ddda26", "688706e2ca6b330849710721", "688ba1b3e95696e72dd93eaf", "6897a6002b64a8c831efa30c", "68993ef3cf3e953b8ab83fa9",
  "689f4d693e212e8ef3390740", "689cd6f8522029b7ad7b2017", "689f4d693e212e8ef339071f", "686bdf0ca7f3bf48518a1738", "689e0b1d9c8e2ac413c1f25c",
];

// The 25 keyless tasks no pilot has run, fixed before any of them did: the test set for flong
// changes designed on PILOT (9 of them avoid the tools this network breaks).
export const HELDOUT = [
  "688ba1b3e95696e72dd93e8a", "68993ef3cf3e953b8ab83fe3", "68993ef3cf3e953b8ab83fd3", "6896416f7b30e5d8ccd7c8b4", "688fb11183792b921381bd14",
  "6897a6002b64a8c831efa2fb", "686d2c79e1db37ea23ddd9fa", "6897a6002b64a8c831efa32f", "689e0b1d9c8e2ac413c1f23b", "6896416f7b30e5d8ccd7c8bf",
  "6897a6002b64a8c831efa317", "689e0b1d9c8e2ac413c1f202", "68a398aa2f58036e8d45ee0c", "68993ef3cf3e953b8ab83fdf", "68993ef3cf3e953b8ab83fbb",
  "68a398aa2f58036e8d45ede3", "68993ef3cf3e953b8ab83fd8", "6896416f7b30e5d8ccd7c909", "6890e7fd2516f66b0a628e68", "689cd6f8522029b7ad7b2026",
  "68a398aa2f58036e8d45ee09", "6896416f7b30e5d8ccd7c8c6", "68993ef3cf3e953b8ab83fc4", "6863f438a500a4b36aab0f24", "688ba1b3e95696e72dd93e8e",
];
