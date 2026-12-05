// Starts sandbox-child.mjs for one program and relays its tool calls to the MCP servers.

import { fork } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import type { CallToolResult } from "@modelcontextprotocol/sdk/types.js";

const here = path.dirname(fileURLToPath(import.meta.url));
const modules = fs.realpathSync(path.resolve(here, "../node_modules"));  // the permission model checks real paths

export type Relay = (server: string, name: string, args: Record<string, unknown>) => Promise<CallToolResult>;
export interface ProgramResult { ok: boolean; output: string; calls: number; timedOut: boolean }

export function runProgram(opts: {
  code: string; arm: "raw" | "flong"; servers: { name: string; client?: string }[];
  workspace: string; relay: Relay; timeoutMs?: number; maxOutput?: number;
}): Promise<ProgramResult> {
  const timeoutMs = opts.timeoutMs ?? 120_000;
  return new Promise((resolve) => {
    const child = fork(path.join(here, "sandbox-child.mjs"), [], {
      // No credentials, no proxy: the program reaches servers only through the relay.
      env: { PATH: "/usr/bin:/bin", NODE_ENV: "production" },
      cwd: opts.workspace,
      // Programs may read the workspace (in both code-mode arms) and this package's modules; nothing else.
      execArgv: ["--permission", `--allow-fs-read=${modules}/*`, `--allow-fs-read=${path.resolve(here, "../node_modules")}/*`, `--allow-fs-read=${here}/*`,
        `--allow-fs-read=${fs.realpathSync(opts.workspace)}/*`, `--allow-fs-read=${path.resolve(opts.workspace)}/*`],
      stdio: ["ignore", "ignore", "pipe", "ipc"],
    });
    let calls = 0, settled = false, stderr = "";
    child.stderr?.on("data", (d) => { stderr += d; });
    const done = (r: Omit<ProgramResult, "calls">) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      child.kill("SIGKILL");
      resolve({ ...r, calls });
    };
    const timer = setTimeout(() => done({ ok: false, output: `TimeoutError: the program ran longer than ${timeoutMs / 1000} seconds and was stopped`, timedOut: true }), timeoutMs);
    // A tool call can answer after its program has ended (the tool timeout does not cancel the
    // request); its result then has nowhere to go and is dropped.
    const send = (message: object) => { if (!settled && child.connected) child.send(message); };
    child.on("error", () => {});
    child.on("message", async (m: any) => {
      if (m.type === "ready") send({ type: "run", code: opts.code, arm: opts.arm, servers: opts.servers, maxOutput: opts.maxOutput ?? 50_000 });
      if (m.type === "call") {
        calls++;
        try {
          const result = await opts.relay(m.server, m.name, m.arguments);
          send({ type: "result", id: m.id, result });
        } catch (e) {
          send({ type: "result", id: m.id, error: (e as Error).message, errorName: (e as Error).name });
        }
      }
      if (m.type === "done") done({ ok: m.ok, output: m.output, timedOut: false });
    });
    child.on("exit", (code) => done({ ok: false, output: `Error: the program's process exited (${code})${stderr ? ": " + stderr.slice(-500) : ""}`, timedOut: false }));
  });
}
