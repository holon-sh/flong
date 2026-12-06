// Runs one program in a sandbox of its own and relays its tool calls to the MCP servers. A TypeScript
// program runs in sandbox-child.mjs, a Node process under Node's permission model; a Python program
// runs in sandbox-child.py, in a container. Both children take the same messages: once a child is
// ready the harness sends the program, answers each tool call with its result, and stops the child
// when it reports done. startNode and startPython hold what differs.

import { type ChildProcess, execFile, fork, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import type { CallToolResult } from "@modelcontextprotocol/sdk/types.js";
import { runtimeDir } from "./servers.mts";

const here = path.dirname(fileURLToPath(import.meta.url));
const modules = fs.realpathSync(path.resolve(here, "../node_modules"));  // the permission model checks real paths
const run = promisify(execFile);

export type Relay = (server: string, name: string, args: Record<string, unknown>) => Promise<CallToolResult>;
export type Language = "TypeScript" | "Python";
export interface ProgramResult { ok: boolean; output: string; calls: number; timedOut: boolean }

// A started child: how to message it, hear it and stop it, and where it loads a server's client.
interface Sandbox { child: ChildProcess; send(message: object): void; listen(receive: (message: any) => void): void; stop(): void; client(server: string): string }

function startNode(workspace: string): Sandbox {
  const child = fork(path.join(here, "sandbox-child.mjs"), [], {
    // No credentials, no proxy: the program reaches servers only through the relay.
    env: { PATH: "/usr/bin:/bin", NODE_ENV: "production" },
    cwd: workspace,
    // Programs may read the workspace (in both code-mode arms) and this package's modules; nothing else.
    execArgv: ["--permission", `--allow-fs-read=${modules}/*`, `--allow-fs-read=${path.resolve(here, "../node_modules")}/*`, `--allow-fs-read=${here}/*`,
      // The workspace folder itself too, so a program can list it (pilot 10's smoke test: `dir/*` covers only what is inside).
      `--allow-fs-read=${fs.realpathSync(workspace)}`, `--allow-fs-read=${path.resolve(workspace)}`,
      `--allow-fs-read=${fs.realpathSync(workspace)}/*`, `--allow-fs-read=${path.resolve(workspace)}/*`, `--allow-fs-read=${runtimeDir(workspace)}/*`],
    stdio: ["ignore", "ignore", "pipe", "ipc"],
  });
  return {
    child,
    send: (message) => { if (child.connected) child.send(message); },
    listen: (receive) => child.on("message", receive),
    stop: () => child.kill("SIGKILL"),
    // flong's runtime: in the workspace for the flong arms, beside it for raw-names (writeWorkspace in servers.mts).
    client: (server) => [path.join(workspace, "servers", server, "index.mjs"), path.join(runtimeDir(workspace), "servers", server, "index.mjs")].find((f) => fs.existsSync(f))!,
  };
}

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
const TOOLING = path.resolve(here, "../../../tooling");
// mcp, which flong's Python client imports, and what it needs, at the versions tooling/uv.lock pins;
// a new lock gets a new folder.
const PACKAGES = path.resolve(here, "../.work", `python-${createHash("sha256").update(fs.readFileSync(path.join(TOOLING, "uv.lock"))).digest("hex").slice(0, 12)}`);
export const containerPrefix = `arms-python-${process.pid}-`;
let containers = 0;

function startPython(workspace: string): Sandbox {
  const name = containerPrefix + ++containers;
  const child = spawn("docker", [
    "run", "--rm", "-i", "--name", name,
    "--network", "none", "--read-only", "--ipc", "none", "--mount", "type=tmpfs,dst=/dev/mqueue,readonly",
    "--pids-limit", "1", "--user", "65534:65534", "--cap-drop", "ALL", "--security-opt", "no-new-privileges",
    "-v", `${path.resolve(workspace)}:/workspace:ro`, "-v", `${PACKAGES}:/packages:ro`, "-v", `${path.join(here, "sandbox-child.py")}:/sandbox-child.py:ro`,
    "-w", "/workspace", PYTHON_IMAGE, "env", "-i", "PATH=/usr/local/bin:/usr/bin:/bin", "LANG=C.UTF-8", "python", "-I", "-B", "/sandbox-child.py",
  ]);
  child.stdin!.on("error", () => {});  // the container has exited
  return {
    child,
    send: (message) => child.stdin!.write(JSON.stringify(message) + "\n"),
    listen: (receive) => readline.createInterface({ input: child.stdout! }).on("line", (line) => { try { receive(JSON.parse(line)); } catch {} }),
    // Killing the docker client leaves its container running.
    stop: () => { child.kill("SIGKILL"); run("docker", ["rm", "-f", name]).catch(() => {}); },
    client: (server) => `/workspace/servers/${server}/__init__.py`,
  };
}

// The image and the packages, fetched once.
let pythonReady: Promise<void> | undefined;
export const pythonRuntime = () => pythonReady ??= (async () => {
  await run("docker", ["image", "inspect", PYTHON_IMAGE]).catch(() => run("docker", ["pull", "-q", PYTHON_IMAGE]));
  if (!fs.existsSync(path.join(PACKAGES, "mcp"))) {
    const pins = `${PACKAGES}.txt`;
    fs.mkdirSync(path.dirname(pins), { recursive: true });
    fs.writeFileSync(pins, (await run("uv", ["export", "--frozen", "--no-hashes", "--project", TOOLING])).stdout);
    await run("uv", ["pip", "install", "--quiet", "--compile-bytecode", "--target", PACKAGES, "--constraint", pins, "--python-version", "3.13",
      "--python-platform", `${process.arch === "arm64" ? "aarch64" : "x86_64"}-manylinux_2_28`, "mcp"]);
  }
})();

const isObject = (x: unknown) => typeof x === "object" && x !== null && !Array.isArray(x);

export async function runProgram(opts: {
  code: string; arm: "raw" | "raw-names" | "flong"; language: Language; servers: string[];
  workspace: string; relay: Relay; timeoutMs?: number; maxOutput?: number;
}): Promise<ProgramResult> {
  const timeoutMs = opts.timeoutMs ?? 120_000;
  if (opts.language === "Python") await pythonRuntime();
  const sandbox = opts.language === "Python" ? startPython(opts.workspace) : startNode(opts.workspace);
  return new Promise((resolve) => {
    let calls = 0, settled = false, started = false, stderr = "";
    sandbox.child.stderr?.on("data", (d) => { stderr += d; });
    const done = (r: Omit<ProgramResult, "calls">) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      sandbox.stop();
      resolve({ ...r, calls });
    };
    const timer = setTimeout(() => done({ ok: false, output: `TimeoutError: the program ran longer than ${timeoutMs / 1000} seconds and was stopped`, timedOut: true }), timeoutMs);
    // A tool call can answer after its program has ended (the tool timeout does not cancel the
    // request); its result then has nowhere to go and is dropped.
    const send = (message: object) => { if (!settled) sandbox.send(message); };
    sandbox.child.on("error", () => {});
    // Everything a child sends comes from the program's process, so it is checked here.
    sandbox.listen(async (m) => {
      if (m?.type === "ready" && !started) {
        started = true;
        send({ type: "run", code: opts.code, arm: opts.arm, servers: opts.servers.map((name) => ({ name, client: sandbox.client(name) })), maxOutput: opts.maxOutput ?? 50_000 });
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
    });
    // close, not exit: a Python child exits on its own after its last line, which must be read first.
    sandbox.child.on("close", (code) => done({ ok: false, output: `Error: the program's process exited (${code})${stderr ? ": " + stderr.slice(-500) : ""}`, timedOut: false }));
  });
}
