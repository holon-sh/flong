// The MCP-Atlas servers that run for real with the keys in the keys file, checked against the dataset. It calls no model.
//
//   node atlas/keyed.mts <MCP-Atlas.jsonl> <keyed.json out> [--servers a,b]
//
// For each server whose key is in the keys file (src/bench-atlas.mts), or the ones named: it is started in a fresh
// container as an episode starts it, every tool the dataset enables on it must be listed, and every call the
// dataset's reference solutions make to it is made again with the dataset's arguments. The same call made by
// several tasks is made once. A call fails when it throws, is an error, takes over 60 seconds, or answers
// "Error...". The reference solutions only read from these servers; an aggregate that would write is not made.
// GitHub's search calls are spaced to stay under its 30 a minute.
//
// The file written names the servers that started and listed every enabled tool: atlas/prepare.py installs a task
// whose reference solution calls a keyed server only if the server is there. It also holds each call that failed,
// with the tasks whose reference solution makes it, and how many answers are word for word the dataset's.

import fs from "node:fs";
import { parseArgs } from "node:util";
import adapter, { keyedServers, withoutKeys } from "../src/bench-atlas.mts";
import { connect, type Connected } from "../src/servers.mts";

const { values: opt, positionals: [jsonl, out] } = parseArgs({ options: { servers: { type: "string", default: "" } }, allowPositionals: true });
if (!out) { console.error("usage: node atlas/keyed.mts <MCP-Atlas.jsonl> <keyed.json out> [--servers a,b]"); process.exit(2); }
const servers = opt.servers ? opt.servers.split(",") : keyedServers();

type Call = { tool: string; args: Record<string, unknown>; tasks: string[]; recorded: string };
const enabled: Record<string, Set<string>> = {}, calls: Record<string, Map<string, Call>> = {}, made: Record<string, number> = {};
const text = (content: unknown) => (typeof content === "string" ? content : ((content as any[]) ?? []).map((p) => p?.text ?? "").join("\n"));
for (const line of fs.readFileSync(jsonl, "utf8").split("\n").filter(Boolean)) {
  const row = JSON.parse(line), trajectory: any[] = JSON.parse(row.TRAJECTORY);
  for (const t of JSON.parse(row.ENABLED_TOOLS)) {
    const name: string = typeof t === "string" ? t : t.name, server = servers.find((s) => name.startsWith(s + "_"));
    if (server) (enabled[server] ??= new Set()).add(name);
  }
  const answers = new Map(trajectory.filter((m) => m?.role === "tool").map((m) => [m.tool_call_id, text(m.content)]));
  for (const c of trajectory.flatMap((m) => m?.tool_calls ?? [])) {
    const server = servers.find((s) => c.function.name.startsWith(s + "_"));
    if (!server) continue;
    made[server] = (made[server] ?? 0) + 1;
    const tool = c.function.name.slice(server.length + 1), args = JSON.parse(c.function.arguments || "{}"), key = `${tool} ${JSON.stringify(args)}`;
    const known = (calls[server] ??= new Map()).get(key);
    if (known) { if (!known.tasks.includes(row.TASK)) known.tasks.push(row.TASK); } else calls[server].set(key, { tool, args, tasks: [row.TASK], recorded: answers.get(c.id) ?? "" });
  }
}

const result: Record<string, unknown> = {}, notStarted: Record<string, string> = {};
for (const server of servers) {
  const wanted = [...(enabled[server] ?? [])].sort();
  const prepared = await adapter.prepare({ id: "keyed", prompt: "", enabled: wanted } as any, `keyed-${server}`);
  let conn: Connected | undefined;
  try {
    const spec = prepared.servers.find((s) => s.name === server);
    if (!spec) throw new Error("the adapter does not serve it: its key is not in the keys file");
    conn = await connect(spec);
    const notListed = wanted.filter((name) => !conn!.tools.some((t) => `${server}_${t.name}` === name));
    if (notListed.length) throw new Error(`it does not list ${notListed.join(", ")}`);
    const failed: { tool: string; arguments: unknown; error: string; tasks: string[]; recorded: string }[] = [], notMade: Call[] = [];
    let ok = 0, same = 0, lastSearch = 0;
    for (const call of calls[server]?.values() ?? []) {
      if (/"\$(out|merge)"/.test(JSON.stringify(call.args))) { notMade.push(call); continue; }
      if (server === "github" && call.tool.startsWith("search_")) {
        await new Promise((r) => setTimeout(r, Math.max(0, lastSearch + 2_200 - Date.now())));
        lastSearch = Date.now();
      }
      let answer = "", error = "";
      try {
        const r = await Promise.race([conn.client.callTool({ name: call.tool, arguments: call.args }) as Promise<any>, new Promise<never>((_, no) => setTimeout(() => no(new Error("no answer within 60 seconds")), 60_000))]);
        answer = text(r.content);
        if (r.isError || answer.startsWith("Error")) error = answer || "an error with no text";
      } catch (e) {
        error = `threw: ${(e as Error).message}`;
      }
      if (error) failed.push({ tool: call.tool, arguments: call.args, error: withoutKeys(error).replace(/\s+/g, " ").slice(0, 300), tasks: call.tasks, recorded: call.recorded.replace(/\s+/g, " ").slice(0, 160) });
      else { ok++; if (answer === call.recorded) same++; }
    }
    result[server] = { enabledTools: wanted.length, calls: made[server] ?? 0, distinct: calls[server]?.size ?? 0, ok, sameAsDataset: same, notMade: notMade.map((c) => ({ tool: c.tool, tasks: c.tasks })), failed };
    console.log(`${server}: all ${wanted.length} enabled tools listed; ${made[server] ?? 0} reference calls, ${calls[server]?.size ?? 0} distinct: ${ok} ok (${same} word for word the dataset's answer), ${failed.length} failed, ${notMade.length} not made`);
    for (const f of failed) console.log(`  FAILED ${server}_${f.tool} ${JSON.stringify(f.arguments).slice(0, 160)} (${f.tasks.length} task${f.tasks.length > 1 ? "s" : ""}): ${f.error.slice(0, 200)}`);
  } catch (e) {
    notStarted[server] = withoutKeys(String((e as Error).message)).split("\n")[0].slice(0, 300);
    console.log(`${server}: NOT SERVED (${notStarted[server]}) ${withoutKeys(conn?.stderrTail?.() ?? "").replace(/\s+/g, " ").slice(-300)}`);
  } finally {
    await conn?.close().catch(() => {});
    await prepared.cleanup();
  }
}
const about = "MCP-Atlas's keyed servers that run for real on this machine with the keys in the keys file, and the dataset's reference calls to them made again (atlas/keyed.mts).";
fs.writeFileSync(out, JSON.stringify({ about, servers: result, notStarted }, null, 1) + "\n");
process.exit(Object.keys(notStarted).length ? 1 : 0);
