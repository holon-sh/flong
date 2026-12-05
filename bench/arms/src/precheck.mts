// Checks a benchmark's tasks before any model runs: setup works, the servers start and list their
// tools, flong generates a client for each server, and the grader FAILS on the untouched initial
// state (a grader that passes a do-nothing run measures nothing).
//
//   node src/precheck.mts --bench mcpmark [--tasks a,b,c]

import { parseArgs } from "node:util";
import { connect, flongClient } from "./servers.mts";

const { values: opt } = parseArgs({ options: { bench: { type: "string" }, tasks: { type: "string", default: "" } } });
const mod = await import(`./bench-${opt.bench}.mts`);
const adapter = mod.default;
const tasks = await adapter.tasks(opt.tasks ? opt.tasks.split(",") : mod.PILOT);
let bad = 0;
for (const task of tasks) {
  const prepared = await adapter.prepare(task, "precheck");
  const line: string[] = [task.id];
  try {
    for (const spec of prepared.servers) {
      const s = await connect(spec);
      const files = flongClient(s.name, s.tools);
      line.push(`${s.name}: ${s.tools.length} tools, tools.json ${JSON.stringify(s.tools).length} chars, flong d.mts ${files["index.d.mts"].length} chars`);
      await s.close();
    }
    const empty = { finalText: "", messages: [] } as any;
    const g = await adapter.grade(task, empty, prepared);
    line.push(g.pass ? "GRADER PASSES A DO-NOTHING RUN" : "grader fails untouched state: ok");
    if (g.pass) bad++;
  } catch (e) {
    bad++;
    line.push(`ERROR ${(e as Error).message.split("\n")[0]}`);
  } finally {
    await prepared.cleanup().catch(() => {});
  }
  console.log(line.join(" | "));
}
console.log(bad ? `${bad} task(s) failed the pre-check` : "all tasks pass the pre-check");
process.exit(bad ? 1 : 0);
