// Connects to a task's MCP servers and writes what each arm may read into its workspace.
//
//   raw:   servers/<name>/tools.json      the tools/list result, exactly as served (compact JSON)
//   flong: servers/<name>/index.d.mts     flong's declarations, with each tool's documentation
//          servers/<name>/index.mjs       flong's client, which the program runs against

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import type { Tool } from "@modelcontextprotocol/sdk/types.js";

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

// The flong build each flong arm uses.
export const flongBinary = (arm: string) => {
  if (arm !== "flong-next") return FLONG;
  if (!process.env.FLONG_NEXT) throw new Error("the flong-next arm needs FLONG_NEXT, the path of the flong build to compare");
  return process.env.FLONG_NEXT;
};

// flong's generated TypeScript client for one server, from its tool list.
export function flongClient(name: string, tools: Tool[], binary = FLONG): Record<string, string> {
  const request = JSON.stringify({ generate: { target: "typescript", name, tools } });
  return JSON.parse(execFileSync(binary, ["run"], { input: request, maxBuffer: 64 << 20 }).toString());
}

export function writeWorkspace(dir: string, arm: string, servers: Connected[]) {
  fs.rmSync(dir, { recursive: true, force: true });
  fs.mkdirSync(dir, { recursive: true });
  for (const s of servers) {
    const d = path.join(dir, "servers", s.name);
    fs.mkdirSync(d, { recursive: true });
    if (arm === "raw") fs.writeFileSync(path.join(d, "tools.json"), JSON.stringify(s.tools));
    if (arm.startsWith("flong")) for (const [file, text] of Object.entries(flongClient(s.name, s.tools, flongBinary(arm)))) {
      fs.mkdirSync(path.dirname(path.join(d, file)), { recursive: true });
      fs.writeFileSync(path.join(d, file), text);
    }
  }
}
