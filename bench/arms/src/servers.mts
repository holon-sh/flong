// Connects to a task's MCP servers and writes what each arm may read into its workspace.
//
//   raw:   servers/<name>/tools.json      the tools/list result, exactly as served (compact JSON)
//   flong: servers/<name>/index.d.mts     flong's declarations, with each tool's documentation
//          servers/<name>/index.mjs       flong's client, which the program runs against
//   raw-compact: servers/<name>/tools.json  one line per tool: its name, its description's first sentence,
//                and its arguments (and result) with their types and facts, as JSON
//   flong-full:  servers/<name>/index.d.mts flong's index followed by client.d.mts's full documentation
//   flong-next-full: as flong-full, with FLONG_NEXT
//   flong-next-sigs, raw-sigs: the files of flong-next and raw; their prompt adds each tool's signature (signatures)
//   raw-py:   the same tools.json
//   flong-py: servers/<name>/__init__.pyi flong's Python declarations, with each tool's documentation
//             servers/<name>/__init__.py  flong's Python client, which the program runs against

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import type { Tool } from "@modelcontextprotocol/sdk/types.js";
import type { Arm } from "./agent.mts";
import type { Language } from "./sandbox.mts";

const here = path.dirname(fileURLToPath(import.meta.url));
export const FLONG = process.env.FLONG ?? path.resolve(here, "../../../cli/target/release/flong");

export type ServerSpec =
  | { name: string; command: string; args?: string[]; env?: Record<string, string>; cwd?: string }
  | { name: string; url: string; headers?: Record<string, string> }
  | { name: string; open: () => Promise<Connected> };  // a server reached some other way (MCP-Atlas's REST sandbox)
// toolPrefix: when set, the tools arm always names this server's tools `<toolPrefix>_<tool>`, as
// the benchmark does; otherwise tools get the server's name in front only when a task has several
// servers. callTool is the only client method the harness uses.
export interface Connected {
  name: string; toolPrefix?: string; tools: Tool[]; close: () => Promise<void>;
  client: Pick<Client, "callTool">;
  stderrTail?: () => string;  // the server's last words on stderr, for diagnosing a dropped connection
}

export async function connect(spec: ServerSpec): Promise<Connected> {
  if ("open" in spec) return spec.open();
  const client = new Client({ name: "flong-arms-bench", version: "1" });
  let tail = "";
  const transport = "url" in spec
    ? new StreamableHTTPClientTransport(new URL(spec.url), { requestInit: { headers: spec.headers ?? {} } })
    : new StdioClientTransport({ command: spec.command, args: spec.args ?? [], env: { ...process.env, ...(spec.env ?? {}) } as Record<string, string>, cwd: spec.cwd, stderr: "pipe" });
  if (transport instanceof StdioClientTransport) transport.stderr?.on("data", (d) => { tail = (tail + d).slice(-4000); });
  await client.connect(transport);
  const tools: Tool[] = [];
  let cursor: string | undefined;
  do {
    const page = await client.listTools(cursor ? { cursor } : {});
    tools.push(...page.tools);
    cursor = page.nextCursor;
  } while (cursor);
  return { name: spec.name, client, tools, close: () => client.close(), stderrTail: () => tail };
}

// What an arm's name says: whether its programs get flong's client, and their language.
export const typed = (arm: Arm) => arm.startsWith("flong");
export const language = (arm: Arm): Language => (arm.endsWith("-py") ? "Python" : "TypeScript");

// The flong build each flong arm uses: FLONG_NEXT is the build flong-next compares, FLONG_PY the build
// the Python arm runs, and FLONG_PY_NEXT the build flong-next-py compares with it.
export const flongBinary = (arm: string) => {
  const variable = ({ "flong-next": "FLONG_NEXT", "raw-names": "FLONG_NEXT", "flong-next-full": "FLONG_NEXT", "flong-next-sigs": "FLONG_NEXT", "raw-sigs": "FLONG_NEXT", "flong-pr": "FLONG_PR", "flong-py": "FLONG_PY", "flong-next-py": "FLONG_PY_NEXT" } as Record<string, string>)[arm];
  if (!variable) return FLONG;
  if (!process.env[variable]) throw new Error(`the ${arm} arm needs ${variable}, the path of the flong build it uses`);
  return process.env[variable];
};

// flong's generated client for one server, from its tool list.
export function flongClient(name: string, tools: Tool[], binary = FLONG, target: Language = "TypeScript"): Record<string, string> {
  const request = JSON.stringify({ generate: { target: target.toLowerCase(), name, tools } });
  return JSON.parse(execFileSync(binary, ["run"], { input: request, maxBuffer: 64 << 20 }).toString());
}

// Whether an arm's prompt lists each tool's signature.
export const signed = (arm: string) => arm.endsWith("-sigs");

// Each tool's signature in flong's wording, `name({arg, arg?})`, one per tool: the list the generated runtime's
// unknown-tool error prints ("no such tool; the tools are a({x}), b({})"), read from the generated index.mjs and cut
// at each tool. flong writes the list in its catalog's order, the tool names' byte order (src/share.rs no_such_tool).
const NO_SUCH_TOOL = "no such tool; the tools are ";
export function signatures(name: string, tools: Tool[], binary: string): string[] {
  const literal = /^const noSuchTool = (".*");$/m.exec(flongClient(name, tools, binary)["index.mjs"])?.[1];
  const message: string = literal === undefined ? "" : JSON.parse(literal);
  if (!message.startsWith(NO_SUCH_TOOL)) throw new Error(`flong's client for ${name} has no unknown-tool list in index.mjs`);
  const list = message.slice(NO_SUCH_TOOL.length);
  const names = tools.map((t) => t.name).sort((a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b)));
  const starts: number[] = [];
  for (const [i, tool] of names.entries()) starts.push(i === 0 ? 0 : list.indexOf(`, ${tool}(`, starts[i - 1]) + 2);
  const lines = starts.map((start, i) => list.slice(start, i + 1 < starts.length ? starts[i + 1] - 2 : undefined));
  if (lines.join(", ") !== list || lines.some((line, i) => !line.startsWith(`${names[i]}(`))) throw new Error(`flong's tool list for ${name} could not be cut into one signature per tool: ${list.slice(0, 300)}`);
  return lines;
}

// The raw-compact arm's listing: what flong's index states about each tool, untyped. A tool's summary is its
// description's first paragraph cut after the first sentence, and an argument's facts are the scalar schema
// keywords flong states as tags (src/tools.rs: summary, facts, TYPED), so the two arms carry the same facts.
const TYPED = new Set(["additionalProperties", "allOf", "anyOf", "const", "description", "enum", "items", "oneOf", "prefixItems", "properties", "propertyNames", "required", "title", "type", "unevaluatedItems", "unevaluatedProperties"]);
const scalar = (v: unknown) => v === null || typeof v !== "object";
type Schema = Record<string, any>;
function shape(schema: Schema): unknown {
  if (!schema || typeof schema !== "object") return "any";
  const facts = Object.entries(schema).filter(([k, v]) => !k.startsWith("$") && !TYPED.has(k) && (Array.isArray(v) ? v.every(scalar) : scalar(v))).map(([k, v]) => `${k} ${JSON.stringify(v)}`);
  const withFacts = (type: string) => (facts.length ? `${type} (${facts.join(", ")})` : type);
  if ("const" in schema) return withFacts(JSON.stringify(schema.const));
  if (Array.isArray(schema.enum)) return withFacts(schema.enum.map((v: unknown) => JSON.stringify(v)).join(" | "));
  const union = schema.anyOf ?? schema.oneOf;
  if (Array.isArray(union)) return union.map(shape);
  if (schema.properties) {
    const required = new Set<string>(schema.required ?? []);
    return Object.fromEntries(Object.entries(schema.properties as Record<string, Schema>).map(([k, v]) => [required.has(k) ? k : `${k}?`, shape(v)]));
  }
  if (schema.type === "array" || schema.items) return facts.length ? { [withFacts("array")]: shape(schema.items ?? {}) } : [shape(schema.items ?? {})];
  return withFacts([schema.type ?? "any"].flat().join(" | "));
}
const summary = (description = "") => {
  const lines = description.trim().split("\n").map((line) => line.trim());
  const blank = lines.indexOf("");
  const paragraph = (blank < 0 ? lines : lines.slice(0, blank)).join(" ");
  return (paragraph.match(/^.*?\. /)?.[0] ?? paragraph).trimEnd();
};
export const compactTools = (tools: Tool[]) =>
  "[\n" + tools.map((t) => JSON.stringify({ name: t.name, summary: summary(t.description), arguments: shape(t.inputSchema as Schema), ...(t.outputSchema ? { result: shape(t.outputSchema as Schema) } : {}) })).join(",\n") + "\n]\n";

// Where raw-names keeps flong's runtime: beside the workspace, under a name that is not a prefix of the workspace's
// own path (Node's permission model refuses the workspace folder when one grant is a plain prefix of another).
export const runtimeDir = (workspace: string) => path.join(path.dirname(path.resolve(workspace)), `runtime-${path.basename(path.resolve(workspace))}`);
export function writeWorkspace(dir: string, arm: Arm, servers: Pick<Connected, "name" | "tools">[]) {
  fs.rmSync(dir, { recursive: true, force: true });
  fs.rmSync(runtimeDir(dir), { recursive: true, force: true });
  fs.mkdirSync(dir, { recursive: true });
  for (const s of servers) {
    const d = path.join(dir, "servers", s.name);
    fs.mkdirSync(d, { recursive: true });
    if (arm.startsWith("raw")) fs.writeFileSync(path.join(d, "tools.json"), arm === "raw-compact" || arm === "raw-names" ? compactTools(s.tools) : JSON.stringify(s.tools));
    if (arm === "raw-names") {
      // flong's runtime, outside the workspace: the raw-names client uses it only to resolve tool names and to word
      // the unknown-name error; the agent sees only tools.json, as in raw-compact.
      const runtime = path.join(runtimeDir(dir), "servers", s.name);
      fs.mkdirSync(runtime, { recursive: true });
      fs.writeFileSync(path.join(runtime, "index.mjs"), flongClient(s.name, s.tools, flongBinary(arm))["index.mjs"]);
      continue;
    }
    if (!typed(arm)) continue;
    const files = flongClient(s.name, s.tools, flongBinary(arm), language(arm));
    if (arm === "flong-full" || arm === "flong-next-full") {
      // One file with the types and the full documentation: the index, then client.d.mts without its header and import.
      const docs = files["client.d.mts"].split("\n").filter((line) => !line.startsWith("//") && !line.startsWith("import ")).join("\n");
      files["index.d.mts"] = `${files["index.d.mts"].replace(" Full docs: client.d.mts.", "").trimEnd()}\n${docs.trimStart()}`;
      delete files["client.d.mts"];
    }
    for (const [file, text] of Object.entries(files)) {
      fs.mkdirSync(path.dirname(path.join(d, file)), { recursive: true });
      fs.writeFileSync(path.join(d, file), text);
    }
  }
}
