// Checks MCP-Atlas's claim judge before it grades anything. MCP-Atlas's reference trajectories
// often end on a tool call rather than an answer, so the controls are built from the claims:
//   claims     the task's own claims, written out as the answer        should pass
//   altered    the same with every digit changed (d to d+3 mod 10)     should fail
//   other      the next task's claims                                  should fail
// Two judges run on the same items so their agreement can be reported.
//
//   node src/judge-check.mts [--tasks id,id] [--judges claude-sonnet-5-5,claude-haiku-5-5] [--json out.json]

import fs from "node:fs";
import { parseArgs } from "node:util";
import adapter, { PILOT, judge, judgeCost } from "./bench-atlas.mts";

const { values: opt } = parseArgs({ options: { tasks: { type: "string", default: "" }, judges: { type: "string", default: "claude-sonnet-5-5,claude-haiku-5-5" }, json: { type: "string", default: "" } } });
const tasks: any[] = await adapter.tasks(opt.tasks ? opt.tasks.split(",") : PILOT);
const judges = opt.judges!.split(",");
const prose = (claims: string[]) => claims.join("\n");
const alter = (s: string) => s.replace(/\d/g, (d) => String((Number(d) + 3) % 10));
const rows: any[] = [];
for (const [i, t] of tasks.entries()) {
  const other = tasks[(i + 1) % tasks.length];
  const items: [string, string, boolean][] = [["claims", prose(t.claims), true], ["other", prose(other.claims), false]];
  if (t.claims.some((c: string) => /\d/.test(c))) items.push(["altered", alter(prose(t.claims)), false]);
  for (const [kind, answer, shouldPass] of items) {
    const row: any = { task: t.id, kind, shouldPass, claims: t.claims.length };
    for (const j of judges) row[j] = (await judge(t.claims, answer, j)).coverage;
    rows.push(row);
    console.log([t.id, kind.padEnd(8), ...judges.map((j) => `${j}: ${row[j].toFixed(3)}`)].join("  "));
  }
}
for (const j of judges) {
  const ok = rows.filter((r) => r.shouldPass === r[j] >= 0.75);
  const byKind = ["claims", "altered", "other"].map((k) => `${k} ${ok.filter((r) => r.kind === k).length}/${rows.filter((r) => r.kind === k).length}`);
  console.log(`${j}: ${ok.length}/${rows.length} as expected; by kind: ${byKind.join(", ")}`);
}
if (judges.length === 2) console.log(`pass/fail agreement between judges: ${rows.filter((r) => (r[judges[0]] >= 0.75) === (r[judges[1]] >= 0.75)).length}/${rows.length}`);
console.log(`judge spend: $${judgeCost.usd.toFixed(3)}`);
if (opt.json) fs.writeFileSync(opt.json, JSON.stringify({ judges, rows, spend: judgeCost.usd }, null, 1) + "\n");
