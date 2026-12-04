// Runs flong on every collected tool list (census/raw/*.json): generates the
// TypeScript and Python clients with `flong run`, records success or the
// refusal and the size of the generated code, then type-checks everything:
// tsc --strict over the TypeScript declarations plus a file per server that
// passes the MCP SDK's Client to the generated client, and mypy --strict over
// the Python package (its __init__.pyi stub, when flong writes one) plus a file
// per server that passes an mcp ClientSession, and mypy --strict again over the
// __init__.py implementations alone (mypy reads the stub instead when both exist).
// Writes census/flong.json, and a minimal reproducing tool list for every
// failure to census/failures/.
//
//   node census/flong.mts
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { loadRaw, toolsOf } from "./analyze.mts";

const here = path.dirname(fileURLToPath(import.meta.url));
const bench = path.dirname(here);
const FLONG = process.env.FLONG ?? path.join(bench, "../../cli/target/release/flong");
const TOOLING = path.join(bench, "../../tooling");
const WORK = path.join(process.env.CENSUS_WORK ?? "/tmp/claude-0/s/613653166136/scratchpad/census-work", "typecheck");
const TS = path.join(WORK, "ts");
const PY = path.join(WORK, "py");
const PY_IMPL = path.join(WORK, "py-impl");
const FAILURES = path.join(here, "failures");

type Target = "typescript" | "python";
interface Generated { ok: boolean; error?: string; files?: Record<string, string>; ms: number }

function generate(target: Target, name: string, tools: unknown[]): Generated {
  const started = process.hrtime.bigint();
  const result = spawnSync(FLONG, ["run"], { input: JSON.stringify({ generate: { target, name, tools } }), encoding: "utf8", maxBuffer: 1 << 30 });
  const ms = Number((process.hrtime.bigint() - started) / 1_000_000n);
  if (result.status !== 0) return { ok: false, error: (result.stdout + result.stderr).trim() || `exit ${result.status}`, ms };
  return { ok: true, files: JSON.parse(result.stdout), ms };
}

// The smallest list of tools that still makes flong refuse: one tool if any single tool does.
function minimalRefused(target: Target, name: string, tools: unknown[]): unknown[] {
  for (const tool of tools) if (!generate(target, name, [tool]).ok) return [tool];
  return tools;
}

const dirOf = (name: string) => name.replace(/-/g, "_");
const reset = (dir: string) => { fs.rmSync(dir, { recursive: true, force: true }); fs.mkdirSync(dir, { recursive: true }); };
const write = (file: string, text: string) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, text); };

// Type checker output, grouped by the server whose file it is about.
function errorsByServer(output: string, pattern: RegExp): Map<string, string[]> {
  const out = new Map<string, string[]>();
  for (const line of output.split("\n")) {
    const match = pattern.exec(line);
    if (!match) continue;
    (out.get(match[1]) ?? out.set(match[1], []).get(match[1])!).push(line.trim());
  }
  return out;
}

const raws = loadRaw();
reset(TS); reset(PY); reset(PY_IMPL); reset(FAILURES);
fs.symlinkSync(path.join(bench, "node_modules"), path.join(TS, "node_modules"));
write(path.join(TS, "package.json"), JSON.stringify({ private: true, type: "module", dependencies: { "@modelcontextprotocol/sdk": "1.32.2" } }));
write(path.join(TS, "tsconfig.json"), JSON.stringify({
  compilerOptions: { strict: true, noEmit: true, target: "es2022", module: "nodenext", moduleResolution: "nodenext", types: [], skipLibCheck: false },
  include: ["use/*.mts", "clients/**/*.d.mts"],
}, null, 1));
write(path.join(PY, "clients", "__init__.py"), "");
write(path.join(PY_IMPL, "clients", "__init__.py"), "");

const results = raws.map(raw => {
  const tools = toolsOf(raw);
  const rawChars = raw.pages.reduce((n, page) => n + JSON.stringify(page).length, 0);
  const dir = dirOf(raw.name);
  const ts = generate("typescript", raw.name, tools);
  const py = generate("python", raw.name, tools);
  const entry: Record<string, any> = { name: raw.name, tools: tools.length, rawChars };
  entry.typescript = { ok: ts.ok, ms: ts.ms, error: ts.error };
  entry.python = { ok: py.ok, ms: py.ms, error: py.error };
  for (const [target, generated] of [["typescript", ts], ["python", py]] as const) {
    if (generated.ok) continue;
    const file = path.join(FAILURES, `${raw.name}-${target}-refused.json`);
    write(file, JSON.stringify({ request: { generate: { target, name: raw.name, tools: minimalRefused(target, raw.name, tools) } }, refusal: generated.error }, null, 1) + "\n");
    entry[target].failure = path.relative(path.dirname(here), file);
  }
  if (ts.ok) {
    const files = ts.files!;
    entry.typescript.dtsChars = files["index.d.mts"]?.length ?? 0;
    entry.typescript.mjsChars = files["index.mjs"]?.length ?? 0;
    for (const [file, text] of Object.entries(files)) write(path.join(TS, "clients", dir, file), text);
    write(path.join(TS, "use", `${dir}.mts`), [
      `import { Client } from "@modelcontextprotocol/sdk/client/index.js";`,
      `import { client } from "../clients/${dir}/index.mjs";`,
      `declare const mcp: Client;`,
      `export const ${dir} = client(mcp);`, "",
    ].join("\n"));
  }
  if (py.ok) {
    const text = py.files!["__init__.py"] ?? "";
    entry.python.chars = Object.values(py.files!).reduce((n, t) => n + t.length, 0);
    entry.python.moduleChars = text.length;
    entry.python.stubChars = py.files!["__init__.pyi"]?.length ?? null;
    for (const [file, t] of Object.entries(py.files!)) write(path.join(PY, "clients", dir, file), t);
    write(path.join(PY_IMPL, "clients", dir, "__init__.py"), text);
    const cls = /^class (\w+):\n    def __init__\(self, caller: Caller\)/m.exec(text)?.[1];
    entry.python.className = cls;
    if (cls) write(path.join(PY, `use_${dir}.py`), [
      "from mcp import ClientSession", "", `from clients.${dir} import ${cls}`, "", "",
      `def use(session: ClientSession) -> ${cls}:`, `    return ${cls}(session)`, "",
    ].join("\n"));
  }
  console.error(`${raw.name}: TS ${ts.ok ? "ok" : "refused"} (${ts.ms} ms), Py ${py.ok ? "ok" : "refused"} (${py.ms} ms)`);
  return entry;
});

// tsc over everything at once; errors are attributed by file path.
const tsc = spawnSync(path.join(bench, "node_modules/.bin/tsc"), ["-p", TS, "--pretty", "false"], { cwd: TS, encoding: "utf8", maxBuffer: 1 << 28 });
const tscOutput = tsc.stdout + tsc.stderr;
const tsErrors = errorsByServer(tscOutput, /^(?:clients\/|use\/)([^/.]+)/);
const unattributedTs = tscOutput.split("\n").filter(line => /error TS/.test(line) && !/^(clients|use)\//.test(line));

// mypy --strict over every module and use file.
const uses = fs.readdirSync(PY).filter(f => f.startsWith("use_"));
const mypy = spawnSync("uv", ["run", "--frozen", "--project", TOOLING, "mypy", "--strict", "--cache-dir", path.join(WORK, "mypy-cache"), "--no-color-output", "--no-error-summary", "clients", ...uses], { cwd: PY, encoding: "utf8", maxBuffer: 1 << 28, env: { ...process.env, MYPY_FORCE_COLOR: "0" } });
const mypyImpl = spawnSync("uv", ["run", "--frozen", "--project", TOOLING, "mypy", "--strict", "--cache-dir", path.join(WORK, "mypy-cache-impl"), "--no-color-output", "--no-error-summary", "clients"], { cwd: PY_IMPL, encoding: "utf8", maxBuffer: 1 << 28 });
const mypyOutput = mypy.stdout + mypy.stderr + mypyImpl.stdout + mypyImpl.stderr;
const pyErrors = errorsByServer(mypyOutput, /^(?:clients\/|use_)([^/.]+)/);
const unattributedPy = mypyOutput.split("\n").filter(line => /error:/.test(line) && !/^(clients\/|use_)/.test(line));

for (const entry of results) {
  const dir = dirOf(entry.name);
  const tsErr = tsErrors.get(dir) ?? [];
  const pyErr = (pyErrors.get(dir) ?? []).filter(line => /error:/.test(line));
  if (entry.typescript.ok) Object.assign(entry.typescript, { typeErrors: tsErr.length, errors: tsErr.slice(0, 10) });
  if (entry.python.ok) Object.assign(entry.python, { typeErrors: pyErr.length, errors: pyErr.slice(0, 10) });
}

const summary = {
  flong: FLONG,
  flongCommit: execFileSync("git", ["-C", path.join(bench, "../.."), "rev-parse", "HEAD"], { encoding: "utf8" }).trim(),
  flongBinaryModified: fs.statSync(FLONG).mtime.toISOString(),
  typecheck: {
    tsc: { command: `tsc -p ${TS}`, exit: tsc.status, errors: (tscOutput.match(/error TS/g) ?? []).length, unattributed: unattributedTs.slice(0, 20) },
    mypy: { command: `uv run --frozen --project ${TOOLING} mypy --strict clients use_*.py (in ${PY}), then mypy --strict clients (in ${PY_IMPL})`, exit: mypy.status, implExit: mypyImpl.status, errors: (mypyOutput.match(/error:/g) ?? []).length, unattributed: unattributedPy.slice(0, 20) },
  },
  servers: results,
};
fs.writeFileSync(path.join(here, "flong.json"), JSON.stringify(summary, null, 1) + "\n");
console.log(`flong: TS ${results.filter(r => r.typescript.ok).length}/${results.length}, Py ${results.filter(r => r.python.ok).length}/${results.length}; tsc exit ${tsc.status} (${summary.typecheck.tsc.errors} errors), mypy exit ${mypy.status}/${mypyImpl.status} (${summary.typecheck.mypy.errors} errors)`);
if (!fs.readdirSync(FAILURES).length) fs.rmdirSync(FAILURES);
