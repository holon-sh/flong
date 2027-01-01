// Checks MCP-Atlas's installed tasks before any model runs, and calls none.
//
//   node atlas/check.mts [--tasks a,b,c] [--concurrency 4]        FLONG_NEXT is the flong build of flong-next
//
// For every task the task file marks installed (or the ones named): a fresh container, each of the task's servers
// started in it (a keyed server for real when its key is in the keys file), and every enabled tool listed. The tools of servers the sandbox does not run are left out
// by rule, as MCP-Atlas's own harness leaves them out (the weather server, and four servers its image never had),
// and are counted. Then both clients' workspaces are written from those tool lists (tools.json for code mode,
// flong's generated client for flong-next), and one tool of each stub is called: it must answer with the stub's
// error.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import adapter, { keyedServers, stubError, stubTools } from "../src/bench-atlas.mts";
import { connect, writeWorkspace, type Connected } from "../src/servers.mts";

const here = path.dirname(fileURLToPath(import.meta.url));
const WORK = process.env.ATLAS_WORK ?? path.resolve(here, "../.work/atlas");
const { values: opt } = parseArgs({ options: { tasks: { type: "string", default: "" }, concurrency: { type: "string", default: "4" } } });
const all: { id: string; enabled: string[]; installed: boolean }[] = JSON.parse(fs.readFileSync(path.join(WORK, "tasks.json"), "utf8"));
const ids = opt.tasks ? opt.tasks.split(",") : all.filter((t) => t.installed).map((t) => t.id);
const tasks = await adapter.tasks(ids);
const NOT_RUN = new Set(["weather", "rijksmuseum-server", "balldontlie", "f1-mcp-server", "anili"]);
const stubs = stubTools(), real = keyedServers();
let bad = 0, leftOut = 0, stubCalls = 0;
const queue = tasks.map((t, i) => [t, i] as const);

await Promise.all(Array.from({ length: Number(opt.concurrency) }, async (_, worker) => {
  for (let job = queue.shift(); job; job = queue.shift()) {
    const [task] = job, slot = `check${worker}`, enabled: string[] = (task as any).enabled;
    const line: string[] = [task.id], open: Connected[] = [];
    let prepared: Awaited<ReturnType<typeof adapter.prepare>> | undefined;
    try {
      prepared = await adapter.prepare(task, slot);
      for (const spec of prepared.servers) open.push(await connect(spec));
      const listed = new Set(open.flatMap((s) => s.tools.map((t) => `${s.toolPrefix}_${t.name}`)));
      const missing = enabled.filter((t) => !listed.has(t));
      const byRule = missing.filter((t) => NOT_RUN.has(t.split("_", 1)[0])), unexpected = missing.filter((t) => !NOT_RUN.has(t.split("_", 1)[0]));
      leftOut += byRule.length;
      line.push(`${open.length} servers, ${listed.size} of ${enabled.length} enabled tools listed`);
      if (byRule.length) line.push(`${byRule.length} left out by rule`);
      if (unexpected.length) { bad++; line.push(`NOT LISTED: ${unexpected.join(", ")}`); }
      for (const arm of ["raw", "flong-next"] as const) {
        const dir = path.join(WORK, "check", `${slot}-${arm}`);
        writeWorkspace(dir, arm, open);
        const lacking = open.filter((s) => !fs.existsSync(path.join(dir, "servers", s.name, arm === "raw" ? "tools.json" : "index.d.mts")));
        if (lacking.length) { bad++; line.push(`${arm} WORKSPACE LACKS ${lacking.map((s) => s.name).join(", ")}`); }
      }
      for (const s of open.filter((s) => s.toolPrefix! in stubs && s.tools.length)) {
        const r = (await s.client.callTool({ name: s.tools[0].name, arguments: {} })) as any;
        stubCalls++;
        if (!r.isError || r.content?.[0]?.text !== stubError(s.toolPrefix!)) { bad++; line.push(`STUB ${s.toolPrefix} ANSWERED ${JSON.stringify(r).slice(0, 80)}`); }
      }
      const stubbed = open.filter((s) => s.toolPrefix! in stubs).map((s) => s.toolPrefix);
      if (stubbed.length) line.push(`stubs: ${stubbed.join(", ")}`);
      const keyed = open.filter((s) => real.includes(s.toolPrefix!)).map((s) => s.toolPrefix);
      if (keyed.length) line.push(`real with a key: ${keyed.join(", ")}`);
    } catch (e) {
      bad++;
      line.push(`ERROR ${String((e as Error).message).split("\n")[0].slice(0, 200)}`);
    } finally {
      for (const s of open) await s.close().catch(() => {});
      await prepared?.cleanup().catch(() => {});
    }
    console.log(line.join(" | "));
  }
}));
fs.rmSync(path.join(WORK, "check"), { recursive: true, force: true });
console.log(`${tasks.length} tasks checked; ${leftOut} enabled tools left out by rule; ${stubCalls} stub calls answered with the stub's error`);
console.log(bad ? `${bad} problem(s)` : "all tasks pass the check");
process.exit(bad ? 1 : 0);
