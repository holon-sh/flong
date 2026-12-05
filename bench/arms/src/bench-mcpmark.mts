// MCPMark (eval-sys/mcpmark, verified = "standard" suite), Filesystem and PostgreSQL tasks.
// Task text, system prompt, prompt suffixes, turn limit, server versions and verifiers are
// MCPMark's own (src/agents/mcpmark_agent.py, src/agents/base_agent.py at commit cd45b7f).

import { execFile } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { promisify } from "node:util";
import { fileURLToPath } from "node:url";
import type { Adapter, BenchTask, Prepared } from "./run.mts";

const run = promisify(execFile);
const here = path.dirname(fileURLToPath(import.meta.url));
const ROOT = process.env.MCPMARK_ROOT ?? "/home/user/eval-sys/mcpmark";
const PYTHON = path.resolve(here, "../.venv/bin/python");
const OPS = path.resolve(here, "../mcpmark/ops.py");

const ops = async (...args: string[]) => JSON.parse((await run(PYTHON, [OPS, ...args], { maxBuffer: 16 << 20, timeout: 600_000 })).stdout);

// The servers MCPMark launches. postgres-mcp 0.3.0 no longer installs from PyPI (it pins a
// pglast release that was removed), so it runs from its published image.
const FILESYSTEM_SERVER = "@modelcontextprotocol/server-filesystem@2025.12.18";
const POSTGRES_IMAGE = "mirror.gcr.io/crystaldba/postgres-mcp:0.3.0";

const SUFFIX: Record<string, string> = {
  filesystem: "\n\nNote: Based on your understanding, solve the task all at once by yourself, don't ask for my opinions on anything.",
  postgres: "\n\nNote: Use PostgreSQL MCP tools to complete this task. The database connection is already configured.",
};

const adapter: Adapter = {
  name: "mcpmark",
  system: "You are a helpful agent that uses tools iteratively to complete the user's task, and when finished, provides the final answer or simply states \"Task completed\" without further tool calls.",
  maxTurns: 100,
  maxTokens: 32768,  // MCPMark's own (src/agents/mcpmark_agent.py)
  toolTimeoutMs: 60_000,  // MCPMark's own: asyncio.wait_for(call_tool, 60), which does not notify the server
  async tasks(ids) {
    return ids.map((id) => {
      const [service, ...rest] = id.split("/");
      const description = fs.readFileSync(path.join(ROOT, "tasks", service, "standard", ...rest, "description.md"), "utf8");
      return { id, service, prompt: description + SUFFIX[service] };
    });
  },
  async prepare(task, slot): Promise<Prepared & { state: any }> {
    const state = await ops("setup", task.id, slot);
    // Closing the client kills the docker CLI, not the container, so each container is named and
    // removed at cleanup.
    const container = `arms-pgmcp-${process.pid}-${slot}-${Date.now()}`;
    const servers = state.service === "filesystem"
      ? [{ name: "filesystem", command: "npx", args: ["-y", FILESYSTEM_SERVER, state.workdir] }]
      : [{ name: "postgres", command: "docker", args: ["run", "-i", "--rm", "--name", container, "--network", "host", "-e", `DATABASE_URI=${state.uri}`, POSTGRES_IMAGE, "--access-mode=unrestricted"] }];
    return {
      servers, state,
      cleanup: async () => {
        if (state.service === "postgres") await run("docker", ["rm", "-f", container]).catch(() => {});
        await ops("cleanup", JSON.stringify(state));
      },
    };
  },
  async grade(task, _episode, prepared) {
    const r = await ops("verify", task.id, JSON.stringify((prepared as any).state));
    return { pass: r.pass, details: { stdout: r.stdout.slice(-1500), stderr: r.stderr.slice(-800) } };
  },
};
export default adapter;
export const PILOT = [
  "filesystem/file_property/size_classification",
  "filesystem/papers/find_math_paper",
  "filesystem/file_context/file_merging",
  "filesystem/student_database/english_talent",
  "filesystem/papers/organize_legacy_papers",
  "postgres/dvdrental/customer_analytics_optimization",
  "postgres/chinook/sales_and_music_charts",
  "postgres/employees/employee_demographics_report",
  "postgres/lego/transactional_inventory_transfer",
  "postgres/security/rls_business_access",
];
export type { BenchTask };
