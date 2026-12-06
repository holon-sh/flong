// Runs one model-written TypeScript program in its own Node process. The harness starts it with
// --permission (reads only of this package's node_modules and the workspace, no writes, no child
// processes) and an environment holding no credentials. Node 22's permission model has no network
// switch, so this process removes the network itself: the fetch-style globals are deleted and the
// network modules refuse to load. Every tool call leaves through the IPC channel; the harness makes
// the MCP call and sends the result back.
//
// Message in:  {code, arm: "raw" | "flong", servers: [{name, client?}], timeoutMs}
// Message out: {ok, output} | {ok: false, output, error}

import module from "node:module";
import ts from "typescript";
import { inspect } from "node:util";

const NETWORK = new Set(["net", "http", "https", "http2", "tls", "dgram", "dns", "undici", "inspector", "worker_threads", "cluster", "child_process"]);
module.registerHooks({
  resolve(specifier, context, nextResolve) {
    if (NETWORK.has(specifier.replace(/^node:/, "").split("/")[0])) throw Object.assign(new Error(`${specifier} is not available to programs`), { code: "ERR_ACCESS_DENIED" });
    return nextResolve(specifier, context);
  },
});
for (const name of ["fetch", "WebSocket", "EventSource", "XMLHttpRequest", "Request", "Response", "Headers"]) delete globalThis[name];

let next = 0;
const pending = new Map();
process.on("message", (m) => {
  if (m.type === "result" && pending.has(m.id)) {
    const { resolve, reject } = pending.get(m.id);
    pending.delete(m.id);
    m.error ? reject(Object.assign(new Error(m.error), { name: m.errorName ?? "Error" })) : resolve(m.result);
  }
  if (m.type === "run") run(m).then((r) => process.send({ type: "done", ...r }));
});

// The raw MCP call: {name, arguments} in, the CallToolResult out.
const callTool = (server) => (params) => new Promise((resolve, reject) => {
  const id = ++next;
  pending.set(id, { resolve, reject });
  process.send({ type: "call", id, server, name: params.name, arguments: params.arguments ?? {} });
});

// The raw arms' result: the MCP SDK's CallToolResult as it is (content blocks, and structuredContent when the
// tool gives one). An error result throws, as it does in flong's client, so error handling is the same in every arm.
const unwrap = (name, result) => {
  if (result.isError) {
    const text = (result.content ?? []).filter((p) => p.type === "text").map((p) => p.text).join("\n");
    throw new Error(`${name}: ${text || "the tool failed"}`);
  }
  return result;
};

async function run({ code, arm, servers, maxOutput }) {
  const lines = [];
  const show = (args) => args.map((a) => (typeof a === "string" ? a : inspect(a, { depth: 6, breakLength: 120 }))).join(" ");
  const sandboxConsole = { log: (...a) => lines.push(show(a)), error: (...a) => lines.push(show(a)), warn: (...a) => lines.push(show(a)), info: (...a) => lines.push(show(a)) };
  const clients = {};
  for (const s of servers) {
    const call = callTool(s.name);
    if (arm === "flong") {
      const { client } = await import(s.client);
      clients[s.name] = client({ callTool: call });
    } else if (arm === "raw-names") {
      // callTool with flong's name resolution and unknown-name error, and the raw arms' result: the name goes through
      // flong's client (which resolves it or throws its "no such tool; the tools are ..." error), and the call's full
      // MCP result comes back rather than what flong's client would return.
      const { client } = await import(s.client);
      clients[s.name] = {
        callTool: async (name, args = {}) => {
          let full;
          const method = client({ callTool: async (params) => (full = await call(params)) })[name];
          try { await method(args); } catch (error) { if (full === undefined || full.isError) throw error; }
          return full;
        },
      };
    } else {
      clients[s.name] = { callTool: async (name, args = {}) => unwrap(name, await call({ name, arguments: args })) };
    }
  }
  const finish = (ok, value, error) => {
    let output = lines.join("\n");
    if (ok && value !== undefined) output += (output ? "\n" : "") + "=> " + (typeof value === "string" ? value : inspect(value, { depth: 8, breakLength: 120, maxArrayLength: 200 }));
    if (!ok) output += (output ? "\n" : "") + `${error.name ?? "Error"}: ${error.message}`;
    if (output.length > maxOutput) output = output.slice(0, maxOutput) + `\n[output truncated at ${maxOutput} characters]`;
    return { ok, output };
  };
  let js;
  try {
    js = ts.transpileModule(`(async () => {\n${code}\n})`, { compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.None }, reportDiagnostics: true });
    if (js.diagnostics?.length) return finish(false, undefined, { name: "SyntaxError", message: ts.flattenDiagnosticMessageText(js.diagnostics[0].messageText, "\n") });
  } catch (e) {
    return finish(false, undefined, e);
  }
  try {
    const fn = new Function("servers", "console", `"use strict"; return ${js.outputText.trim().replace(/;$/, "")}`)(clients, sandboxConsole);
    return finish(true, await fn());
  } catch (e) {
    return finish(false, undefined, e);
  }
}
process.send({ type: "ready" });
