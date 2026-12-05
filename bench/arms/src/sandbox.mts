// Runs one program in a sandbox of its own and relays its tool calls to the MCP servers. A TypeScript
// program runs in sandbox-child.mjs, a Node process under Node's permission model; a Python program
// runs in sandbox-child.py, in a container (see pythonArgs). Both children take the same messages:
// once a child is ready the harness sends the program, answers each tool call with its result, and
// stops the child when it reports done.

import { execFile, fork, spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import type { CallToolResult } from "@modelcontextprotocol/sdk/types.js";

const here = path.dirname(fileURLToPath(import.meta.url));
const modules = fs.realpathSync(path.resolve(here, "../node_modules"));  // the permission model checks real paths
const run = promisify(execFile);

export type Relay = (server: string, name: string, args: Record<string, unknown>) => Promise<CallToolResult>;
export type Language = "TypeScript" | "Python";
export interface ProgramResult { ok: boolean; output: string; calls: number; timedOut: boolean }

// CPython has no permission model, so a Python program runs in a container, where the kernel holds it
// to the Node sandbox's limits:
//  - no network: --network none leaves only loopback;
//  - no credentials: env -i leaves PATH and LANG, and none of the host's files are visible, only the
//    image's (the Python runtime), the workspace and the packages below;
//  - no writes: the image, the workspace and the packages are read-only, /dev/shm is absent (--ipc
//    none) and the message-queue mount is read-only, so no path is writable;
//  - no other processes: --pids-limit 1 makes fork and threads fail (exec can only replace the
//    program's own process, which keeps every limit);
//  - user nobody, with no capabilities and no way to gain any.
// Docker over unshare or a seccomp filter: it gives all of these at once, the harness already needs
// it for MCPMark and MCP-Atlas, and a container starts in well under a second.
const PYTHON_IMAGE = "python:3.13.18-slim";
// mcp at the version tooling/ pins, which flong's Python client imports, built for the image's Python.
const PACKAGES = path.resolve(here, "../.work/python-mcp-2.3.0");
const pythonArgs = (container: string, workspace: string) => [
  "run", "--rm", "-i", "--name", container,
  "--network", "none", "--read-only", "--ipc", "none", "--mount", "type=tmpfs,dst=/dev/mqueue,readonly",
  "--pids-limit", "1", "--user", "65534:65534", "--cap-drop", "ALL", "--security-opt", "no-new-privileges",
  "-v", `${path.resolve(workspace)}:/workspace:ro`, "-v", `${PACKAGES}:/packages:ro`, "-v", `${path.join(here, "sandbox-child.py")}:/sandbox-child.py:ro`,
  "-w", "/workspace", PYTHON_IMAGE, "env", "-i", "PATH=/usr/local/bin:/usr/bin:/bin", "LANG=C.UTF-8", "python", "-I", "-B", "/sandbox-child.py",
];

// The image and the packages, fetched once.
let pythonReady: Promise<void> | undefined;
export const pythonRuntime = () => pythonReady ??= (async () => {
  await run("docker", ["image", "inspect", PYTHON_IMAGE]).catch(() => run("docker", ["pull", "-q", PYTHON_IMAGE]));
  if (!fs.existsSync(path.join(PACKAGES, "mcp"))) {
    await run("uv", ["pip", "install", "--quiet", "--compile-bytecode", "--target", PACKAGES, "--python-version", "3.13",
      "--python-platform", `${process.arch === "arm64" ? "aarch64" : "x86_64"}-manylinux_2_28`, "mcp==2.3.0"]);
  }
})();

let containers = 0;
const isObject = (x: unknown) => typeof x === "object" && x !== null && !Array.isArray(x);

export async function runProgram(opts: {
  code: string; arm: "raw" | "flong"; language?: Language; servers: { name: string; client?: string }[];
  workspace: string; relay: Relay; timeoutMs?: number; maxOutput?: number;
}): Promise<ProgramResult> {
  const timeoutMs = opts.timeoutMs ?? 120_000, maxOutput = opts.maxOutput ?? 50_000;
  const python = opts.language === "Python";
  if (python) await pythonRuntime();
  const container = `arms-python-${process.pid}-${++containers}`;
  const child = python
    ? spawn("docker", pythonArgs(container, opts.workspace), { stdio: ["pipe", "pipe", "pipe"] })
    : fork(path.join(here, "sandbox-child.mjs"), [], {
      // No credentials, no proxy: the program reaches servers only through the relay.
      env: { PATH: "/usr/bin:/bin", NODE_ENV: "production" },
      cwd: opts.workspace,
      // Programs may read the workspace (in both code-mode arms) and this package's modules; nothing else.
      execArgv: ["--permission", `--allow-fs-read=${modules}/*`, `--allow-fs-read=${path.resolve(here, "../node_modules")}/*`, `--allow-fs-read=${here}/*`,
        `--allow-fs-read=${fs.realpathSync(opts.workspace)}/*`, `--allow-fs-read=${path.resolve(opts.workspace)}/*`],
      stdio: ["ignore", "ignore", "pipe", "ipc"],
    });
  return new Promise((resolve) => {
    let calls = 0, settled = false, started = false, stderr = "";
    child.stderr?.on("data", (d) => { stderr += d; });
    const done = (r: Omit<ProgramResult, "calls">) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      child.kill("SIGKILL");
      if (python) execFile("docker", ["rm", "-f", container], () => {});  // killing the docker client leaves the container running
      const output = r.output.length > maxOutput ? r.output.slice(0, maxOutput) + `\n[output truncated at ${maxOutput} characters]` : r.output;
      resolve({ ...r, output, calls });
    };
    const timer = setTimeout(() => done({ ok: false, output: `TimeoutError: the program ran longer than ${timeoutMs / 1000} seconds and was stopped`, timedOut: true }), timeoutMs);
    // A tool call can answer after its program has ended (the tool timeout does not cancel the
    // request); its result then has nowhere to go and is dropped.
    const send = python
      ? (message: object) => { if (!settled) child.stdin!.write(JSON.stringify(message) + "\n"); }
      : (message: object) => { if (!settled && child.connected) child.send(message); };
    child.on("error", () => {});
    child.stdin?.on("error", () => {});  // the container has exited
    // Everything a child sends comes from the program's process, so it is checked here.
    const receive = async (m: any) => {
      if (m?.type === "ready" && !started) {
        started = true;
        send({ type: "run", code: opts.code, arm: opts.arm, servers: opts.servers });
      }
      if (m?.type === "call") {
        calls++;
        try {
          if (typeof m.server !== "string" || typeof m.name !== "string" || !isObject(m.arguments)) throw new Error("a tool call needs a server name, a tool name and an arguments object");
          const result = await opts.relay(m.server, m.name, m.arguments);
          send({ type: "result", id: m.id, result });
        } catch (e) {
          send({ type: "result", id: m.id, error: (e as Error).message, errorName: (e as Error).name });
        }
      }
      if (m?.type === "done") done({ ok: m.ok === true, output: String(m.output), timedOut: false });
    };
    if (python) readline.createInterface({ input: child.stdout! }).on("line", (line) => { try { receive(JSON.parse(line)); } catch {} });
    else child.on("message", receive);
    // close, not exit: a Python child exits on its own after its last line, which must be read first.
    child.on("close", (code) => done({ ok: false, output: `Error: the program's process exited (${code})${stderr ? ": " + stderr.slice(-500) : ""}`, timedOut: false }));
  });
}
