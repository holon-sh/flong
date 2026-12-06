// Runs both Python arms end to end without the API or the servers: programs a model could write, in
// workspaces written as run.mts writes them from real tool lists (fixtures/: met_museum and wikipedia
// as the pilot-6 raw arm read them), against a stub relay that answers as the servers would. Each
// case checks what the program printed and what left the sandbox. Each raw case also runs as
// TypeScript in the raw arm, which must print the same, with JavaScript's Error for Python's Exception.
//
//   FLONG_PY=<flong built from main> node src/python-check.mts

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { setTimeout } from "node:timers/promises";
import type { Tool } from "@modelcontextprotocol/sdk/types.js";
import { containerPrefix, runProgram, type Relay } from "./sandbox.mts";
import { language, typed, writeWorkspace } from "./servers.mts";

const fixtures = path.resolve(import.meta.dirname, "../fixtures");
const servers = ["met_museum", "wikipedia"].map((name) => ({ name, tools: JSON.parse(fs.readFileSync(path.join(fixtures, name, "tools.json"), "utf8")) as Tool[] }));

let relayed: unknown[] = [];
const relay: Relay = async (server, name, args) => {
  relayed.push([server, name, args]);
  if (name === "search_wikipedia") throw new Error("MCP error -32001: Request timed out");  // the benchmark's tool timeout, as agent.mts reports it
  if (name === "get-museum-object") return { isError: true, content: [{ type: "text", text: `Object ${args.objectId} not found` }] };
  if (name === "get_summary") return { content: [{ type: "text", text: "{}" }], structuredContent: { title: args.title, summary: "An English mathematician." } };
  if (servers.find((s) => s.name === server)?.tools.some((t) => t.name === name)) return { content: [{ type: "text", text: `${name} answered` }] };
  return { isError: true, content: [{ type: "text", text: `Unknown tool: ${name}` }] };
};

interface Case { name: string; code: string; ts?: string; ok: boolean; output: string | RegExp; relayed: unknown[]; timeoutMs?: number }
const cases: Record<"raw-py" | "flong-py", Case[]> = {
  "raw-py": [
    { name: "a normal call", code: `r = await servers.met_museum.call_tool("list-departments", {})\nreturn r["content"][0]["text"]`, ts: `const r = await servers.met_museum.callTool("list-departments", {}); return r.content[0].text`,
      ok: true, output: "=> list-departments answered", relayed: [["met_museum", "list-departments", {}]] },
    { name: "a tool error raises", code: `await servers.met_museum.call_tool("get-museum-object", {"objectId": 0})`, ts: `await servers.met_museum.callTool("get-museum-object", { objectId: 0 })`,
      ok: false, output: "Exception: get-museum-object: Object 0 not found", relayed: [["met_museum", "get-museum-object", { objectId: 0 }]] },
    { name: "a structured result", code: `r = await servers.wikipedia.call_tool("get_summary", {"title": "Ada Lovelace"})\nreturn r["summary"]`, ts: `const r = await servers.wikipedia.callTool("get_summary", { title: "Ada Lovelace" }); return r.summary`,
      ok: true, output: "=> An English mathematician.", relayed: [["wikipedia", "get_summary", { title: "Ada Lovelace" }]] },
    { name: "a misspelled name goes to the server", code: `await servers.met_museum.call_tool("search_objects", {"q": "sunflowers"})`, ts: `await servers.met_museum.callTool("search_objects", { q: "sunflowers" })`,
      ok: false, output: "Exception: search_objects: Unknown tool: search_objects", relayed: [["met_museum", "search_objects", { q: "sunflowers" }]] },
    { name: "an unknown name raises", code: `await servers.met_museum.call_tool("paint_picture")`, ts: `await servers.met_museum.callTool("paint_picture")`,
      ok: false, output: "Exception: paint_picture: Unknown tool: paint_picture", relayed: [["met_museum", "paint_picture", {}]] },
    { name: "a tool that times out raises", code: `await servers.wikipedia.call_tool("search_wikipedia", {"query": "Ada"})`, ts: `await servers.wikipedia.callTool("search_wikipedia", { query: "Ada" })`,
      ok: false, output: "Exception: MCP error -32001: Request timed out", relayed: [["wikipedia", "search_wikipedia", { query: "Ada" }]] },
    { name: "prints and a return value", code: `print("a")\nprint({"b": 1})\nreturn [1, 2]`, ok: true, output: "a\n{'b': 1}\n=> [1, 2]", relayed: [] },
    { name: "a syntax error", code: `return (`, ok: false, output: "SyntaxError: '(' was never closed (<program>, line 1)", relayed: [] },
    { name: "output past 50,000 characters is cut", code: `print("x" * 60000)`, ok: true, output: new RegExp(`^x{50000}\\n\\[output truncated at 50000 characters\\]$`), relayed: [] },
    { name: "a program past its limit is stopped", code: `import time\ntime.sleep(60)`, timeoutMs: 3000, ok: false, output: "TimeoutError: the program ran longer than 3 seconds and was stopped", relayed: [] },
  ],
  "flong-py": [
    { name: "a normal call", code: `r = await servers.met_museum.list_departments()\nreturn r.content[0].text`,
      ok: true, output: "=> list-departments answered", relayed: [["met_museum", "list-departments", {}]] },
    { name: "a tool error raises", code: `await servers.met_museum.get_museum_object(objectId=0)`,
      ok: false, output: "ToolError: get-museum-object: Object 0 not found", relayed: [["met_museum", "get-museum-object", { objectId: 0 }]] },
    { name: "a structured result", code: `r = await servers.wikipedia.get_summary(title="Ada Lovelace")\nreturn r["summary"]`,
      ok: true, output: "=> An English mathematician.", relayed: [["wikipedia", "get_summary", { title: "Ada Lovelace" }]] },
    { name: "a misspelled name resolves", code: `r = await servers.met_museum.search_objects(q="sunflowers")\nreturn r.content[0].text`,
      ok: true, output: "=> search-museum-objects answered", relayed: [["met_museum", "search-museum-objects", { q: "sunflowers" }]] },
    { name: "an unknown name raises, listing the tools", code: `await servers.met_museum.paint_picture()`,
      ok: false, output: /^AttributeError: paint_picture: no such tool; the tools are get_museum_object\(.*\), list_departments\(.*\), search_museum_objects\(.*\)$/, relayed: [] },
    { name: "a tool that times out raises", code: `await servers.wikipedia.search_wikipedia(query="Ada")`,
      ok: false, output: "Exception: MCP error -32001: Request timed out", relayed: [["wikipedia", "search_wikipedia", { query: "Ada" }]] },
  ],
};

const root = fs.mkdtempSync(path.join(os.tmpdir(), "python-check-"));
let bad = 0;
const check = (label: string, pass: boolean, detail: string) => {
  if (!pass) bad++;
  console.log(`${pass ? "ok  " : "FAIL"} ${label.padEnd(58)} ${detail.split("\n")[0].slice(0, 100)}`);
};
for (const [arm, list] of Object.entries(cases) as [keyof typeof cases, Case[]][]) {
  const workspace = path.join(root, arm);
  writeWorkspace(workspace, arm, servers);
  console.log(`${arm}: ${fs.readdirSync(path.join(workspace, "servers", "met_museum")).join(", ")}`);
  for (const c of list) {
    relayed = [];
    const r = await runProgram({ code: c.code, arm: typed(arm) ? "flong" : "raw", language: language(arm), servers: servers.map((s) => s.name), workspace, relay, timeoutMs: c.timeoutMs });
    const printed = typeof c.output === "string" ? r.output === c.output : c.output.test(r.output);
    check(`${arm} ${c.name}`, r.ok === c.ok && printed && JSON.stringify(relayed) === JSON.stringify(c.relayed), r.output + (printed ? "" : ` (expected ${c.output})`) + ` relayed ${JSON.stringify(relayed)}`);
    if (c.ts) {
      const t = await runProgram({ code: c.ts, arm: "raw", language: language("raw"), servers: servers.map((s) => s.name), workspace, relay });
      const same = t.ok === r.ok && t.output.replace(/^Error: /, "Exception: ") === r.output;
      check(`raw (TypeScript) ${c.name}`, same, t.output);
    }
  }
}
// Every program's container is gone once its result is in, including the one stopped at its limit
// (its removal runs in the background, so it gets a few seconds).
const leftover = () => execFileSync("docker", ["ps", "-aq", "--filter", `name=${containerPrefix}`]).toString().trim();
for (let i = 0; i < 20 && leftover(); i++) await setTimeout(250);
const left = leftover();
check("no program's container is left running", !left, left || "none left");
fs.rmSync(root, { recursive: true, force: true });
console.log(bad ? `${bad} check(s) failed` : "both Python arms behave as the TypeScript arms do");
process.exit(bad ? 1 : 0);
