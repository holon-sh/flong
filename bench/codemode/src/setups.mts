// The four setups under test.
//   A  tool-calling   each MCP tool is a native model tool
//   B  code-untyped   one execute tool; API documented with the raw JSON Schemas
//   C  code-typed     one execute tool; API documented with flong's TypeScript declarations, not checked
//   D  code-checked   as C, and every program is type-checked against the flong client before it runs
//   E  as D, and the prompt also carries the JSON Schemas B sees (field descriptions and limits),
//      which flong's declarations leave out; B vs E isolates what types and the checker add
//   G  as E, but the JSON Schemas are stripped to what TypeScript already says (names, types,
//      required, enums): no descriptions, limits, formats or patterns. G vs E separates the
//      schemas' extra facts from seeing the same shapes twice in another format
//   F  as D, and the gate also rejects escape hatches: \`any\`, \`as unknown as\`, @ts-ignore, @ts-expect-error
// B, C and D run programs through the same flong runtime client, so they differ
// only in how the API is described and whether a checker gates execution.

import ts from "typescript";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import type { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { SUITES, CLIENT_NAME, type Suite } from "./suites.mts";

export type SetupId = "A" | "B" | "C" | "D" | "E" | "F" | "G";
export const SETUPS: Record<SetupId, string> = { A: "tool-calling", B: "code-untyped", C: "code-typed-docs", D: "code-type-checked", E: "code-type-checked-full-docs", F: "code-type-checked-no-escapes", G: "code-type-checked-bare-schemas" };

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const clientDir = (suite: Suite) => path.join(root, "generated/clients", CLIENT_NAME[suite]);
const declarations = { standard: fs.readFileSync(path.join(clientDir("standard"), "index.d.mts"), "utf8"), hard: fs.readFileSync(path.join(clientDir("hard"), "index.d.mts"), "utf8") };
const flongClients = { standard: (await import(path.join(clientDir("standard"), "index.mjs"))).client, hard: (await import(path.join(clientDir("hard"), "index.mjs"))).client };

// ---- prompts ---------------------------------------------------------------------

const RULES = `You operate an online shop's back office through its MCP server.
Work autonomously: never ask the user questions. Money amounts are integers in cents.
When the task asks a question, end your final message with one line of the form "ANSWER: <value>" (a bare number, id or word).
When the task asks you to change something, make exactly the requested changes and nothing else, then reply DONE.`;

const descriptions = (suite: Suite) => SUITES[suite].published.map(t => `- ${t.name}: ${t.description}`).join("\n");

const CODE_RULES = `You have one tool, execute, which runs a TypeScript program. In the program, \`shop\` is a client for the shop's MCP server: call a tool as \`await shop.<tool_name>(args)\`.
A call returns the tool's structured result (for a tool without an output schema, the raw MCP result with a content array). A failed call throws an Error whose message explains the failure.
The program's body runs inside an async function: use await freely, \`return\` a value to see it, and console.log to print. Only the returned value and printed output come back to you, so print or return just what you need.
Each execute starts afresh: variables do not persist between runs, but changes made on the server do. Prefer one program that does all the work, loops and filtering included, over many small calls.`;

export function systemPrompt(setup: SetupId, suite: Suite = "standard"): string {
  const published = SUITES[suite].published, decl = declarations[suite], desc = descriptions(suite);
  switch (setup) {
    case "A": return RULES;
    case "B": return `${RULES}\n\n${CODE_RULES}\n\nThe tools, with their JSON Schemas:\n\n${JSON.stringify(published.map(({ name, inputSchema, outputSchema }) => ({ name, inputSchema, ...(outputSchema ? { outputSchema } : {}) })), null, 1)}\n\nWhat each tool does:\n${desc}`;
    case "C": return `${RULES}\n\n${CODE_RULES}\n\n\`shop\` has type Client from this declaration file; Inputs and Outputs give each tool's argument and result types:\n\n\`\`\`ts\n${declarations}\`\`\`\n\nWhat each tool does:\n${desc}`;
    case "E": return `${systemPrompt("D", suite)}\n\nThe same tools' JSON Schemas, with field descriptions and limits that the declarations leave out:\n\n${JSON.stringify(published.map(({ name, inputSchema, outputSchema }) => ({ name, inputSchema, ...(outputSchema ? { outputSchema } : {}) })), null, 1)}`;
    case "G": return `${systemPrompt("D", suite)}\n\nThe same tools' JSON Schemas:\n\n${JSON.stringify(published.map(({ name, inputSchema, outputSchema }) => ({ name, inputSchema: bare(inputSchema), ...(outputSchema ? { outputSchema: bare(outputSchema) } : {}) })), null, 1)}`;
    case "F": return systemPrompt("D", suite).replace("you get the errors back instead.", "you get the errors back instead. Programs may not opt out of type checking: `any` (as a type or in `as any`), double assertions through `unknown` (`as unknown as T`), `@ts-ignore` and `@ts-expect-error` are rejected like type errors.");
    case "D": return `${RULES}\n\n${CODE_RULES}\nEvery program is type-checked with tsc --strict before it runs; a program with type errors does not run, and you get the errors back instead.\n\n\`shop\` has type Client from this declaration file; Inputs and Outputs give each tool's argument and result types:\n\n\`\`\`ts\n${declarations}\`\`\`\n\nWhat each tool does:\n${desc}`;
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

export const EXECUTE_TOOL = {
  name: "execute",
  description: "Run a TypeScript program against the shop. Returns the program's printed output and return value, or its error.",
  input_schema: { type: "object", properties: { code: { type: "string", description: "The body of an async function; `shop` is in scope." } }, required: ["code"] },
};

export function modelTools(setup: SetupId, suite: Suite = "standard") {
  if (setup !== "A") return [EXECUTE_TOOL];
  return SUITES[suite].published.map(t => ({ name: t.name, description: t.description, input_schema: t.inputSchema }));
}

// ---- type checking (setup D) ---------------------------------------------------------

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
const mainPath = path.join(root, "generated/__program.mts");
const sourceCache = new Map<string, ts.SourceFile>();
const baseHost = ts.createCompilerHost(options);

export function typeCheck(code: string, suite: Suite = "standard"): string[] {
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

// Escape hatches that switch type checking off: setup F rejects them.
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

// ---- execution (setups B, C, D, E, F) ----------------------------------------------------

const AsyncFunction = Object.getPrototypeOf(async () => {}).constructor;
const LIMIT = 6000;
const clip = (s: string) => s.length > LIMIT ? `${s.slice(0, LIMIT)}\n… [output truncated at ${LIMIT} characters]` : s;
const show = (v: unknown) => typeof v === "string" ? v : JSON.stringify(v, null, 1);

export interface Execution { output: string; isError: boolean; kind: "ok" | "type_error" | "syntax_error" | "runtime_error" | "timeout"; typeErrors?: string[] }

export async function execute(setup: SetupId, code: string, mcp: Client, suite: Suite = "standard"): Promise<Execution> {
  if (setup === "D" || setup === "E" || setup === "F" || setup === "G") {
    const errors = [...(setup === "F" ? escapes(code) : []), ...typeCheck(code, suite)];
    if (errors.length) return { kind: "type_error", isError: true, typeErrors: errors, output: `Type check failed; the program did not run.\n${errors.slice(0, 20).join("\n")}` };
  }
  const js = ts.transpileModule(code, { reportDiagnostics: true, compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext } });
  if (js.diagnostics?.length) return { kind: "syntax_error", isError: true, output: `SyntaxError: ${js.diagnostics.map(d => ts.flattenDiagnosticMessageText(d.messageText, "\n")).join("\n")}` };
  let fn: (shop: unknown, console: unknown) => Promise<unknown>;
  try { fn = new AsyncFunction("shop", "console", js.outputText); }
  catch (e) { return { kind: "syntax_error", isError: true, output: `SyntaxError: ${(e as Error).message}` }; }
  const printed: string[] = [];
  const con = { log: (...a: unknown[]) => printed.push(a.map(show).join(" ")), error: (...a: unknown[]) => printed.push(a.map(show).join(" ")) };
  const shop = flongClients[suite](mcp);
  let timer: NodeJS.Timeout | undefined;
  try {
    const result = await Promise.race([fn(shop, con), new Promise((_, reject) => { timer = setTimeout(() => reject(new Error("__timeout")), 60_000); })]);
    const out = [...printed, ...(result === undefined ? [] : [`=> ${show(result)}`])].join("\n");
    return { kind: "ok", isError: false, output: clip(out || "(no output)") };
  } catch (e) {
    const err = e as Error;
    if (err.message === "__timeout") return { kind: "timeout", isError: true, output: clip(`${printed.join("\n")}\nError: the program ran for over 60 s and was stopped.`) };
    return { kind: "runtime_error", isError: true, output: clip(`${printed.join("\n")}\n${err.name}: ${err.message}`.trim()) };
  } finally { clearTimeout(timer); }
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
