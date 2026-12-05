// One episode: a model works on one task in one arm until it answers without calling a tool, or
// runs out of turns. The arms differ only in the tools offered and in one paragraph that says what
// those tools are; the benchmark's own system prompt and task text are passed through unchanged.
//
//   tools  the servers' MCP tools as native tools (what an agent gets without flong)
//   raw    execute + read_workspace_file + list_workspace; programs call servers.<name>.callTool(tool, args),
//          and the workspace holds each server's tools/list result as JSON
//   flong  execute + read_workspace_file + list_workspace; programs call servers.<name>.<tool>(args), and the
//          workspace holds flong's generated client

import fs from "node:fs";
import path from "node:path";
import Anthropic from "@anthropic-ai/sdk";
import type { CallToolResult, Tool } from "@modelcontextprotocol/sdk/types.js";
import { runProgram } from "./sandbox.mts";
import type { Connected } from "./servers.mts";

export type Arm = "tools" | "raw" | "flong";
export const ARMS: Arm[] = ["tools", "raw", "flong"];

// $ per million tokens: input, output, cache read. Cache writes cost 1.25x input.
const PRICE: Record<string, { in: number; out: number; read: number }> = {
  "claude-haiku-5-5": { in: 0.1, out: 0.5, read: 0.01 },
  "claude-sonnet-5-5": { in: 2, out: 10, read: 0.1 },
  "claude-opus-5-5": { in: 4, out: 20, read: 0.2 },
};

export interface Episode {
  model: string; arm: Arm; turns: number; stop: string; error?: string; finalText: string;
  lastText: string;  // the last assistant text, whether or not the episode ended with an answer
  toolCalls: number; toolErrors: number; programs: number; programErrors: number; reads: number;
  inputTokens: number; cacheReadTokens: number; cacheWriteTokens: number; outputTokens: number;
  costUsd: number; seconds: number; messages: Anthropic.MessageParam[];
}

// The paragraph each code-mode arm adds; nothing in it suggests a strategy.
export function environment(arm: Arm, servers: Connected[]): string {
  if (arm === "tools") return "";
  const names = servers.map((s) => `\`${s.name}\``).join(", ");
  const call = arm === "raw"
    ? "Call a tool with `await servers.<server>.callTool(<tool name>, <arguments>)`. `servers/<server>/tools.json` in the workspace lists each server's tools as the server describes them (its MCP tools/list result)."
    : "Call a tool with `await servers.<server>.<tool name>(<arguments>)`. `servers/<server>/index.d.mts` in the workspace declares each server's client: its tools, their argument and result types, and their documentation.";
  return [
    `You can use the MCP servers ${names} by running TypeScript programs with the execute tool. A program's body runs inside an async function where \`servers\` holds one client per server.`,
    call,
    "A call returns the tool's structured result, or the raw MCP result if the tool has none, and throws if the tool reports an error. Only what a program returns or prints comes back to you.",
    "The workspace holds only these files and is separate from anything the servers manage; read_workspace_file and list_workspace read it, and programs can too.",
  ].join(" ");
}

const CODE_TOOLS: Anthropic.Tool[] = [
  { name: "execute", description: "Runs a TypeScript program and returns what it printed and returned, or its error.", input_schema: { type: "object", properties: { code: { type: "string", description: "The body of an async function; `servers` is in scope." } }, required: ["code"] } },
  // Named so they cannot be mistaken for a server's own tools (MCP-Atlas's filesystem server has a read_file).
  { name: "read_workspace_file", description: "Reads a text file in the workspace.", input_schema: { type: "object", properties: { path: { type: "string", description: "A path relative to the workspace." } }, required: ["path"] } },
  { name: "list_workspace", description: "Lists the files and directories in a workspace directory.", input_schema: { type: "object", properties: { path: { type: "string", description: "A directory relative to the workspace; the workspace itself if omitted." } } } },
];

// Native tool names must match ^[a-zA-Z0-9_-]{1,64}$ and be unique across servers.
function nativeTools(servers: Connected[]) {
  const byName = new Map<string, { server: Connected; tool: Tool }>();
  const prefix = servers.length > 1;
  const defs: Anthropic.Tool[] = [];
  for (const server of servers) for (const tool of server.tools) {
    let name = (server.toolPrefix !== undefined ? `${server.toolPrefix}_${tool.name}` : prefix ? `${server.name}_${tool.name}` : tool.name).replace(/[^a-zA-Z0-9_-]/g, "_").slice(0, 64);
    while (byName.has(name)) name = name.slice(0, 60) + "_" + byName.size;
    byName.set(name, { server, tool });
    defs.push({ name, description: tool.description ?? "", input_schema: tool.inputSchema as Anthropic.Tool.InputSchema });
  }
  return { defs, byName };
}

// A tool result as text: its text parts, or its structured content when it has no text.
export function resultText(r: CallToolResult): string {
  const parts = (r.content ?? []).map((p: any) => (p.type === "text" ? p.text : `[${p.type} content]`));
  if (!parts.length && r.structuredContent !== undefined) return JSON.stringify(r.structuredContent);
  return parts.join("\n");
}

function insideWorkspace(workspace: string, rel: unknown): string | undefined {
  const p = path.resolve(workspace, String(rel ?? "."));
  return p === workspace || p.startsWith(workspace + path.sep) ? p : undefined;
}

export async function runEpisode(opts: {
  client: Anthropic; model: string; arm: Arm; system: string; prompt: string;
  servers: Connected[]; workspace: string; maxTurns: number; effort?: string; maxTokens?: number;
  // The benchmark's cap on the model's tool calls, counted as MCP-Atlas counts them: every tool call
  // the model makes (in code mode: execute, read_workspace_file and list_workspace). The cap is checked before each
  // call; reaching it ends the episode without another model turn.
  maxToolCalls?: number;
  toolTimeoutMs?: number;  // the benchmark's own limit on one tool call (default 60 s)
  // "summarized" asks the API to return a summary of the model's thinking with each turn (it is
  // billed the same; by default these models return thinking blocks with the text omitted).
  thinkingDisplay?: "summarized" | "omitted";
}): Promise<Episode> {
  const started = Date.now();
  const ep: Episode = {
    model: opts.model, arm: opts.arm, turns: 0, stop: "max_turns", finalText: "", lastText: "", toolCalls: 0, toolErrors: 0, programs: 0, programErrors: 0, reads: 0,
    inputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0, outputTokens: 0, costUsd: 0, seconds: 0, messages: [],
  };
  const native = nativeTools(opts.servers);
  const tools = opts.arm === "tools" ? native.defs : CODE_TOOLS;
  const env = environment(opts.arm, opts.servers);
  const systemText = [opts.system, env].filter(Boolean).join("\n\n");
  const system: Anthropic.TextBlockParam[] | undefined = systemText ? [{ type: "text", text: systemText }] : undefined;
  const byServer = new Map(opts.servers.map((s) => [s.name, s]));
  // A server whose connection closes mid-episode is a harness fault, not the model's: the episode
  // stops and is recorded as one, with the server's last stderr, and a resume runs it again.
  let dropped: string | undefined;
  const call = async (server: Connected, name: string, args: Record<string, unknown>) => {
    ep.toolCalls++;
    if (dropped) throw new Error(dropped);
    // The benchmark's tool timeout, applied as its own runner applies it: the caller stops waiting,
    // and the server is not told to cancel (postgres-mcp 0.3.0 crashes on a cancellation). The
    // request itself runs on, and its late answer is dropped.
    const pending = server.client.callTool({ name, arguments: args }, undefined, { timeout: 3_600_000 });
    pending.catch(() => {});
    let timer: NodeJS.Timeout | undefined;
    const timeout = new Promise<never>((_, reject) => { timer = setTimeout(() => reject(new Error("MCP error -32001: Request timed out")), opts.toolTimeoutMs ?? 60_000); });
    const r = (await Promise.race([pending, timeout]).catch((e: Error) => {
      if (/Connection closed|Not connected/.test(e.message)) dropped ??= `MCP server ${server.name} disconnected: ${e.message}; stderr: ${(server.stderrTail?.() ?? "").slice(-1500)}`;
      throw e;
    }).finally(() => clearTimeout(timer))) as CallToolResult;
    if (r.isError) ep.toolErrors++;
    return r;
  };
  const messages: Anthropic.MessageParam[] = [{ role: "user", content: opts.prompt }];
  let modelCalls = 0;
  try {
    turns: while (ep.turns < opts.maxTurns) {
      ep.turns++;
      const res = await opts.client.messages.create({
        model: opts.model, max_tokens: opts.maxTokens ?? 16000, ...(system ? { system } : {}), tools, messages,
        cache_control: { type: "ephemeral" }, ...(opts.effort ? { output_config: { effort: opts.effort } } : {}),
        ...(opts.thinkingDisplay ? { thinking: { type: "adaptive", display: opts.thinkingDisplay } } : {}),
      } as Anthropic.MessageCreateParamsNonStreaming);
      const u = res.usage;
      ep.inputTokens += u.input_tokens; ep.outputTokens += u.output_tokens;
      ep.cacheReadTokens += u.cache_read_input_tokens ?? 0; ep.cacheWriteTokens += u.cache_creation_input_tokens ?? 0;
      messages.push({ role: "assistant", content: res.content });
      const text = res.content.filter((b): b is Anthropic.TextBlock => b.type === "text").map((b) => b.text).join("\n");
      if (text.trim()) ep.lastText = text;
      if (res.stop_reason === "refusal") { ep.stop = "refusal"; break; }
      const uses = res.content.filter((b): b is Anthropic.ToolUseBlock => b.type === "tool_use");
      if (!uses.length) {
        ep.finalText = text;
        ep.stop = res.stop_reason === "max_tokens" ? "max_tokens" : "answered";
        break;
      }
      const results: Anthropic.ToolResultBlockParam[] = [];
      for (const use of uses) {
        if (opts.maxToolCalls && modelCalls >= opts.maxToolCalls) { ep.stop = "max_tool_calls"; break turns; }
        modelCalls++;
        const input = use.input as Record<string, unknown>;
        let content: string, isError = false;
        try {
          if (opts.arm === "tools") {
            const target = native.byName.get(use.name);
            if (!target) throw new Error(`unknown tool ${use.name}`);
            const r = await call(target.server, target.tool.name, input);
            content = resultText(r); isError = !!r.isError;
          } else if (use.name === "execute") {
            ep.programs++;
            const r = await runProgram({
              code: String(input.code ?? ""), arm: opts.arm, workspace: opts.workspace,
              servers: opts.servers.map((s) => ({ name: s.name, client: path.join(opts.workspace, "servers", s.name, "index.mjs") })),
              relay: async (server, name, args) => {
                const s = byServer.get(server);
                if (!s) throw new Error(`no server named ${server}`);
                return call(s, name, args);
              },
            });
            if (!r.ok) ep.programErrors++;
            content = r.output; isError = !r.ok;
          } else if (use.name === "read_workspace_file" || use.name === "list_workspace") {
            ep.reads++;
            const p = insideWorkspace(opts.workspace, input.path);
            if (!p) throw new Error("that path is not in the workspace, which holds only servers/");
            // Errors name the path as the model gave it, not where the workspace sits on this machine.
            const rel = String(input.path ?? ".");
            if (!fs.existsSync(p)) throw new Error(`${rel}: no such file or directory in the workspace`);
            const dir = fs.statSync(p).isDirectory();
            if (dir !== (use.name === "list_workspace")) throw new Error(`${rel}: is ${dir ? "a directory" : "a file"}`);
            content = dir
              ? fs.readdirSync(p, { withFileTypes: true }).map((e) => (e.isDirectory() ? e.name + "/" : e.name)).join("\n")
              : fs.readFileSync(p, "utf8");
          } else throw new Error(`unknown tool ${use.name}`);
        } catch (e) {
          content = `Error: ${(e as Error).message}`; isError = true;
        }
        results.push({ type: "tool_result", tool_use_id: use.id, content, is_error: isError });
      }
      messages.push({ role: "user", content: results });
      if (dropped) { ep.stop = "harness_error"; ep.error = dropped.slice(0, 2000); break; }
    }
  } catch (e) {
    ep.stop = "harness_error"; ep.error = (e as Error).message.slice(0, 500);
  }
  const p = PRICE[opts.model] ?? { in: 0, out: 0, read: 0 };
  ep.costUsd = (ep.inputTokens * p.in + ep.cacheWriteTokens * p.in * 1.25 + ep.cacheReadTokens * p.read + ep.outputTokens * p.out) / 1e6;
  ep.seconds = (Date.now() - started) / 1000;
  ep.messages = messages;
  return ep;
}
