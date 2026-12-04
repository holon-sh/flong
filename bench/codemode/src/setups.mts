// The setups under test. All code-mode setups run programs through a flong
// client, so they differ in what the prompt shows, which client runs the
// program, and what the gate checks.
//   A   tool calls       each MCP tool is a native model tool
//   B   TypeScript, untyped        the API described by the raw JSON Schemas
//   C   TypeScript, flong types    flong's declarations (before tool docs), not checked
//   D   as C, and every program must pass tsc --strict before it runs
//   E   as D, plus the full JSON Schemas
//   F   as D, and the gate also rejects escape hatches: any, as unknown as, @ts-ignore, @ts-expect-error
//   G   as D, plus JSON Schemas stripped to names and types (kept only to label old runs)
//   H   as C, with flong's documented declarations and argument-checking client
//   I   as F, with flong's documented declarations and argument-checking client
//   PB  Python, untyped            the API described by the raw JSON Schemas
//   PC  Python, flong types        flong's module (before tool docs), not checked
//   PH  as PC, with flong's documented module and argument-checking client
//   PI  as PH, and every program must pass mypy --strict, with no Any, cast or type: ignore
//   PS  as PH, showing flong's stub (__init__.pyi) instead of the module: round 1 of HILLCLIMB.md

import ts from "typescript";
import fs from "node:fs";
import path from "node:path";
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { fileURLToPath } from "node:url";
import type { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { SUITES, CLIENT_NAME, type Suite } from "./suites.mts";

export type SetupId = "A" | "B" | "C" | "D" | "E" | "F" | "G" | "H" | "I" | "PB" | "PC" | "PH" | "PI" | "PS";
export const SETUPS: Record<SetupId, string> = {
  A: "tool-calling", B: "code-untyped", C: "code-typed-docs", D: "code-type-checked", E: "code-type-checked-full-docs",
  F: "code-type-checked-no-escapes", G: "code-type-checked-bare-schemas", H: "code-flong-docs", I: "code-flong-docs-checked-no-escapes",
  PB: "python-untyped", PC: "python-flong-types", PH: "python-flong-docs", PI: "python-flong-docs-mypy-no-escapes",
  PS: "python-flong-stub",
};
const PYTHON = new Set<SetupId>(["PB", "PC", "PH", "PI", "PS"]);
export const isPython = (setup: SetupId) => PYTHON.has(setup);

// ---- the generated clients: before tool docs, and with them -------------------------

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
// generated/ is flong before tool docs, generated-docs/ with them, generated-compact/ with the Python stub.
type Version = "before" | "docs" | "compact";
const GENERATED: Record<Version, string> = { before: path.join(root, "generated"), docs: path.join(root, "generated-docs"), compact: path.join(root, "generated-compact") };
const versionOf = (setup: SetupId): Version => setup === "PS" ? "compact" : ["H", "I", "PH", "PI"].includes(setup) ? "docs" : "before";
const read = (version: Version, suite: Suite, file: string) => fs.readFileSync(path.join(GENERATED[version], "clients", CLIENT_NAME[suite], file), "utf8");
const bySuite = <T,>(f: (suite: Suite) => T): Record<Suite, T> => ({ standard: f("standard"), hard: f("hard") });
const DECLARATIONS = { before: bySuite(s => read("before", s, "index.d.mts")), docs: bySuite(s => read("docs", s, "index.d.mts")), compact: bySuite(s => read("compact", s, "index.d.mts")) };
// The module as the model sees it: without the embedded JSON Schemas, which would describe the API a second time.
const pythonModule = (version: Version, suite: Suite) => read(version, suite, "__init__.py").replace(/^TOOLS: .*$/m, "TOOLS: _builtins.list[_builtins.dict[_builtins.str, _typing.Any]] = [...]  # omitted");
// The stub has no code and no embedded schemas, so it is shown as generated.
const PYTHON_MODULES = { before: bySuite(s => pythonModule("before", s)), docs: bySuite(s => pythonModule("docs", s)), compact: bySuite(s => read("compact", s, "__init__.pyi")) };
const PYTHON_CLASS: Record<Suite, string> = { standard: "Shop", hard: "ShopHard" };
const load = async (version: Version, suite: Suite) => (await import(path.join(GENERATED[version], "clients", CLIENT_NAME[suite], "index.mjs"))).client;
const FLONG_CLIENTS = { before: { standard: await load("before", "standard"), hard: await load("before", "hard") }, docs: { standard: await load("docs", "standard"), hard: await load("docs", "hard") } };

// ---- prompts ---------------------------------------------------------------------

const RULES = `You operate an online shop's back office through its MCP server.
Work autonomously: never ask the user questions. Money amounts are integers in cents.
When the task asks a question, end your final message with one line of the form "ANSWER: <value>" (a bare number, id or word).
When the task asks you to change something, make exactly the requested changes and nothing else, then reply DONE.`;

const CODE_RULES = `You have one tool, execute, which runs a TypeScript program. In the program, \`shop\` is a client for the shop's MCP server: call a tool as \`await shop.<tool_name>(args)\`.
A call returns the tool's structured result (for a tool without an output schema, the raw MCP result with a content array). A failed call throws an Error whose message explains the failure.
The program's body runs inside an async function: use await freely, \`return\` a value to see it, and console.log to print. Only the returned value and printed output come back to you, so print or return just what you need.
Each execute starts afresh: variables do not persist between runs, but changes made on the server do. Prefer one program that does all the work, loops and filtering included, over many small calls.`;

const pythonRules = (suite: Suite) => `You have one tool, execute, which runs a Python program. Send either the body of \`async def main(shop: ${PYTHON_CLASS[suite]}) -> object:\`, or a whole module that defines that function; either way the module begins with \`from clients.${CLIENT_NAME[suite]} import *\`, so the client's classes and types are in scope, and main is called with the client. Call a tool as \`await shop.<tool_name>(**arguments)\`, passing its arguments as keyword arguments.
A call returns the tool's structured result as a dict (for a tool without an output schema, the raw MCP CallToolResult, whose \`content\` is a list of content parts). A failed call raises an exception whose message explains the failure.
Use await freely, \`return\` a value to see it, and print() to print. Only the returned value and printed output come back to you, so print or return just what you need.
Each execute starts afresh: variables do not persist between runs, but changes made on the server do. Prefer one program that does all the work, loops and filtering included, over many small calls.`;

const TS_GATE = "Every program is type-checked with tsc --strict before it runs; a program with type errors does not run, and you get the errors back instead.";
const TS_NO_ESCAPES = " Programs may not opt out of type checking: `any` (as a type or in `as any`), double assertions through `unknown` (`as unknown as T`), `@ts-ignore` and `@ts-expect-error` are rejected like type errors.";
const PY_GATE = "Every program is type-checked with mypy --strict before it runs; a program with type errors does not run, and you get the errors back instead. Programs may not opt out of type checking: `Any`, `cast(...)` and `# type: ignore` comments are rejected like type errors.";

const descriptions = (suite: Suite) => `What each tool does:\n${SUITES[suite].published.map(t => `- ${t.name}: ${t.description}`).join("\n")}`;
const schemas = (suite: Suite, shape: (schema: unknown) => unknown = s => s) => JSON.stringify(SUITES[suite].published.map(({ name, inputSchema, outputSchema }) =>
  ({ name, inputSchema: shape(inputSchema), ...(outputSchema ? { outputSchema: shape(outputSchema) } : {}) })), null, 1);
const declared = (version: Version, suite: Suite) => `\`shop\` has type Client from this declaration file; Inputs and Outputs give each tool's argument and result types:\n\n\`\`\`ts\n${DECLARATIONS[version][suite]}\`\`\``;
const moduled = (version: Version, suite: Suite) => `\`shop\` is an instance of ${PYTHON_CLASS[suite]} from this module; Inputs and Outputs give each tool's argument and result types:\n\n\`\`\`python\n${PYTHON_MODULES[version][suite]}\`\`\``;

export function systemPrompt(setup: SetupId, suite: Suite = "standard"): string {
  const version = versionOf(setup);
  switch (setup) {
    case "A": return RULES;
    case "B": return `${RULES}\n\n${CODE_RULES}\n\nThe tools, with their JSON Schemas:\n\n${schemas(suite)}\n\n${descriptions(suite)}`;
    case "C": case "H": return `${RULES}\n\n${CODE_RULES}\n\n${declared(version, suite)}\n\n${descriptions(suite)}`;
    case "D": return `${RULES}\n\n${CODE_RULES}\n${TS_GATE}\n\n${declared(version, suite)}\n\n${descriptions(suite)}`;
    case "E": return `${systemPrompt("D", suite)}\n\nThe same tools' JSON Schemas, with field descriptions and limits that the declarations leave out:\n\n${schemas(suite)}`;
    case "G": return `${systemPrompt("D", suite)}\n\nThe same tools' JSON Schemas:\n\n${schemas(suite, bare)}`;
    case "F": case "I": return `${RULES}\n\n${CODE_RULES}\n${TS_GATE}${TS_NO_ESCAPES}\n\n${declared(version, suite)}\n\n${descriptions(suite)}`;
    case "PB": return `${RULES}\n\n${pythonRules(suite)}\n\nThe tools, with their JSON Schemas:\n\n${schemas(suite)}\n\n${descriptions(suite)}`;
    case "PC": case "PH": case "PS": return `${RULES}\n\n${pythonRules(suite)}\n\n${moduled(version, suite)}\n\n${descriptions(suite)}`;
    case "PI": return `${RULES}\n\n${pythonRules(suite)}\n${PY_GATE}\n\n${moduled(version, suite)}\n\n${descriptions(suite)}`;
  }
}

// A JSON Schema cut down to what a TypeScript type also says.
const KEEP = new Set(["type", "properties", "required", "items", "enum", "const", "anyOf", "oneOf", "additionalProperties"]);
export function bare(schema: unknown): unknown {
  if (Array.isArray(schema)) return schema.map(bare);
  if (!schema || typeof schema !== "object") return schema;
  return Object.fromEntries(Object.entries(schema).filter(([k]) => KEEP.has(k)).map(([k, v]) =>
    [k, k === "properties" ? Object.fromEntries(Object.entries(v as object).map(([p, s]) => [p, bare(s)])) : bare(v)]));
}

const executeTool = (language: string, body: string) => ({
  name: "execute",
  description: `Run a ${language} program against the shop. Returns the program's printed output and return value, or its error.`,
  input_schema: { type: "object", properties: { code: { type: "string", description: body } }, required: ["code"] },
});

export function modelTools(setup: SetupId, suite: Suite = "standard") {
  if (setup === "A") return SUITES[suite].published.map(t => ({ name: t.name, description: t.description, input_schema: t.inputSchema }));
  if (isPython(setup)) return [executeTool("Python", "The body of `async def main(shop)`; `shop` is in scope.")];
  return [executeTool("TypeScript", "The body of an async function; `shop` is in scope.")];
}

// ---- TypeScript type checking (D, E, F, G, I) ----------------------------------------------

const prelude = (suite: Suite) => `import type { Client } from "./clients/${CLIENT_NAME[suite]}/index.mjs";
declare const shop: Client;
declare const console: { log(...data: unknown[]): void; error(...data: unknown[]): void };
export async function __main() {
`;
const PRELUDE_LINES = prelude("standard").split("\n").length - 1;
const options: ts.CompilerOptions = {
  strict: true, noEmit: true, target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.NodeNext, moduleResolution: ts.ModuleResolutionKind.NodeNext,
  lib: ["lib.es2023.d.ts"], types: [], skipLibCheck: true,
};
const sourceCache = new Map<string, ts.SourceFile>();
const baseHost = ts.createCompilerHost(options);

export function typeCheck(code: string, suite: Suite = "standard", version: Version = "before"): string[] {
  const mainPath = path.join(GENERATED[version], "__program.mts");
  const text = `${prelude(suite)}${code}\n}\n`;
  const host: ts.CompilerHost = {
    ...baseHost,
    getSourceFile(fileName, lang) {
      if (path.resolve(fileName) === mainPath) return ts.createSourceFile(fileName, text, lang, true);
      let sf = sourceCache.get(fileName);
      if (!sf) { sf = baseHost.getSourceFile(fileName, lang); if (sf) sourceCache.set(fileName, sf); }
      return sf;
    },
    fileExists: f => path.resolve(f) === mainPath || baseHost.fileExists(f),
    readFile: f => path.resolve(f) === mainPath ? text : baseHost.readFile(f),
  };
  const program = ts.createProgram([mainPath], options, host);
  return ts.getPreEmitDiagnostics(program).map(d => {
    const msg = ts.flattenDiagnosticMessageText(d.messageText, "\n");
    if (!d.file || d.start === undefined) return msg;
    const { line, character } = d.file.getLineAndCharacterOfPosition(d.start);
    return `line ${line + 1 - PRELUDE_LINES}:${character + 1} - error TS${d.code}: ${msg}`;
  });
}

// Escape hatches that switch TypeScript checking off: F and I reject them.
export function escapes(code: string): string[] {
  const sf = ts.createSourceFile("p.ts", `async function __m() {\n${code}\n}`, ts.ScriptTarget.ES2022, true);
  const found: string[] = [];
  const at = (n: ts.Node) => `line ${sf.getLineAndCharacterOfPosition(n.getStart()).line}`;
  const visit = (n: ts.Node) => {
    if (n.kind === ts.SyntaxKind.AnyKeyword) found.push(`${at(n)} - escape: the type \`any\` is not allowed`);
    if (ts.isAsExpression(n) && ts.isAsExpression(n.expression) && n.expression.type.kind === ts.SyntaxKind.UnknownKeyword) found.push(`${at(n)} - escape: \`as unknown as\` is not allowed`);
    ts.forEachChild(n, visit);
  };
  visit(sf);
  code.split("\n").forEach((l, i) => { if (/@ts-(ignore|expect-error|nocheck)/.test(l)) found.push(`line ${i + 1} - escape: ${/@ts-[a-z-]+/.exec(l)![0]} is not allowed`); });
  return found;
}

// Escape hatches that switch mypy off: PI rejects them.
export function pythonEscapes(code: string): string[] {
  const found: string[] = [];
  code.split("\n").forEach((l, i) => {
    if (/\bAny\b/.test(l)) found.push(`line ${i + 1} - escape: \`Any\` is not allowed`);
    if (/\bcast\s*\(/.test(l)) found.push(`line ${i + 1} - escape: \`cast\` is not allowed`);
    if (/#\s*type:\s*ignore/.test(l)) found.push(`line ${i + 1} - escape: \`# type: ignore\` is not allowed`);
  });
  return found;
}

// ---- execution ---------------------------------------------------------------------------

const AsyncFunction = Object.getPrototypeOf(async () => {}).constructor;
const LIMIT = 6000;
const clip = (s: string) => s.length > LIMIT ? `${s.slice(0, LIMIT)}\n… [output truncated at ${LIMIT} characters]` : s;
const show = (v: unknown) => typeof v === "string" ? v : JSON.stringify(v, null, 1);

export interface Refusal { tool: string; message: string; args: unknown }
export interface Execution { output: string; isError: boolean; kind: "ok" | "type_error" | "syntax_error" | "runtime_error" | "timeout"; typeErrors?: string[]; refusals: Refusal[] }

const typeError = (errors: string[]): Execution =>
  ({ kind: "type_error", isError: true, typeErrors: errors, refusals: [], output: `Type check failed; the program did not run.\n${errors.slice(0, 20).join("\n")}` });

// Records the calls a documented client refuses before they reach the server.
function logged(client: Record<string, (input?: unknown) => Promise<unknown>>, refusals: Refusal[]) {
  return new Proxy(client, {
    get: (target, key: string) => typeof target[key] !== "function" ? target[key] : async (input?: unknown) => {
      try { return await target[key](input); }
      catch (e) {
        if (e instanceof TypeError && e.message.includes("invalid arguments")) refusals.push({ tool: key, message: e.message, args: input });
        throw e;
      }
    },
  });
}

export async function execute(setup: SetupId, code: string, mcp: Client, suite: Suite = "standard"): Promise<Execution> {
  const version = versionOf(setup);
  if (["D", "E", "F", "G", "I"].includes(setup)) {
    const errors = [...(setup === "F" || setup === "I" ? escapes(code) : []), ...typeCheck(code, suite, version)];
    if (errors.length) return typeError(errors);
  }
  const js = ts.transpileModule(code, { reportDiagnostics: true, compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext } });
  if (js.diagnostics?.length) return { kind: "syntax_error", isError: true, refusals: [], output: `SyntaxError: ${js.diagnostics.map(d => ts.flattenDiagnosticMessageText(d.messageText, "\n")).join("\n")}` };
  let fn: (shop: unknown, console: unknown) => Promise<unknown>;
  try { fn = new AsyncFunction("shop", "console", js.outputText); }
  catch (e) { return { kind: "syntax_error", isError: true, refusals: [], output: `SyntaxError: ${(e as Error).message}` }; }
  const printed: string[] = [], refusals: Refusal[] = [];
  const con = { log: (...a: unknown[]) => printed.push(a.map(show).join(" ")), error: (...a: unknown[]) => printed.push(a.map(show).join(" ")) };
  const shop = logged(FLONG_CLIENTS[version][suite](mcp), refusals);
  let timer: NodeJS.Timeout | undefined;
  try {
    const result = await Promise.race([fn(shop, con), new Promise((_, reject) => { timer = setTimeout(() => reject(new Error("__timeout")), 60_000); })]);
    const out = [...printed, ...(result === undefined ? [] : [`=> ${show(result)}`])].join("\n");
    return { kind: "ok", isError: false, refusals, output: clip(out || "(no output)") };
  } catch (e) {
    const err = e as Error;
    if (err.message === "__timeout") return { kind: "timeout", isError: true, refusals, output: clip(`${printed.join("\n")}\nError: the program ran for over 60 s and was stopped.`) };
    return { kind: "runtime_error", isError: true, refusals, output: clip(`${printed.join("\n")}\n${err.name}: ${err.message}`.trim()) };
  } finally { clearTimeout(timer); }
}

// ---- Python execution (PB, PC, PH, PI) ---------------------------------------------------------

const PYTHON_BIN = path.join(root, "../../tooling/.venv/bin/python");
const RUNNER = path.join(root, "src/runner.py");
const pythonImports = (suite: Suite) => `from __future__ import annotations\nimport typing\nfrom clients.${CLIENT_NAME[suite]} import *\n\n`;
// A program is the body of main, or a whole module that defines main itself.
function pythonProgram(code: string, suite: Suite): { text: string; offset: number; indent: number } {
  const imports = pythonImports(suite), lines = imports.split("\n").length - 1;
  if (/^async def main\s*\(/m.test(code)) return { text: imports + code + "\n", offset: lines, indent: 0 };
  const header = `${imports}async def main(shop: ${PYTHON_CLASS[suite]}) -> object:\n`;
  return { text: header + code.split("\n").map(l => `    ${l}`).join("\n") + "\n    return None\n", offset: lines + 1, indent: 4 };
}

function run(command: string, args: string[], cwd: string, ms: number): Promise<{ code: number | null; output: string; timedOut: boolean }> {
  return new Promise(resolve => {
    const child = spawn(command, args, { cwd });
    let output = "", timedOut = false;
    child.stdout.on("data", d => output += d);
    child.stderr.on("data", d => output += d);
    const timer = setTimeout(() => { timedOut = true; child.kill("SIGKILL"); }, ms);
    child.on("close", code => { clearTimeout(timer); resolve({ code, output, timedOut }); });
  });
}

export async function mypy(file: string, dir: string, offset: number, indent: number): Promise<string[]> {
  const { output } = await run(PYTHON_BIN, ["-m", "mypy", "--strict", "--cache-dir", ".mypy_cache", "--no-error-summary", "--hide-error-context", "--no-pretty", "--no-color-output", "--show-column-numbers", path.basename(file)], dir, 120_000);
  return output.split("\n").filter(l => l.startsWith(path.basename(file) + ":")).map(l => {
    const [, line, col, rest] = /^[^:]+:(\d+):(\d+): (.*)$/.exec(l) ?? [, "0", "0", l];
    return `line ${Number(line) - offset}:${Math.max(1, Number(col) - indent)} - ${rest}`;
  });
}

export async function executePython(setup: SetupId, code: string, url: string, suite: Suite = "standard"): Promise<Execution> {
  const dir = GENERATED[versionOf(setup)], id = randomUUID().replaceAll("-", "");
  const file = path.join(dir, `_p_${id}.py`), refusalsFile = path.join(dir, `_r_${id}.jsonl`);
  const program = pythonProgram(code, suite);
  fs.writeFileSync(file, program.text);
  try {
    if (setup === "PI") {
      const errors = [...pythonEscapes(code), ...await mypy(file, dir, program.offset, program.indent)];
      if (errors.length) return typeError(errors);
    }
    const { code: exit, output, timedOut } = await run(PYTHON_BIN, [RUNNER, url, file, refusalsFile, PYTHON_CLASS[suite]], dir, 60_000);
    const refusals: Refusal[] = fs.existsSync(refusalsFile) ? fs.readFileSync(refusalsFile, "utf8").split("\n").filter(Boolean).map(l => JSON.parse(l)) : [];
    if (timedOut) return { kind: "timeout", isError: true, refusals, output: clip(`${output}\nError: the program ran for over 60 s and was stopped.`) };
    if (exit !== 0) return { kind: /^(SyntaxError|IndentationError)/m.test(output) ? "syntax_error" : "runtime_error", isError: true, refusals, output: clip(output.trim()) };
    return { kind: "ok", isError: false, refusals, output: clip(output.trim() || "(no output)") };
  } finally {
    fs.rmSync(file, { force: true }); fs.rmSync(refusalsFile, { force: true });
  }
}

// ---- direct tool calls (setup A) --------------------------------------------------------

export async function callDirect(mcp: Client, name: string, args: unknown): Promise<{ output: string; isError: boolean }> {
  try {
    const r = await mcp.callTool({ name, arguments: args as Record<string, unknown> }) as any;
    const text = r.structuredContent ? JSON.stringify(r.structuredContent) : (r.content ?? []).map((c: any) => c.text ?? "").join("\n");
    return { output: clip(text), isError: !!r.isError };
  } catch (e) {
    return { output: `Error: ${(e as Error).message}`, isError: true };
  }
}
