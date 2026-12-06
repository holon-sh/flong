// Grades MCP-Atlas records that the runner left ungraded (ATLAS_DEFER_JUDGE=1), through the Message Batches API:
// the same judge, prompt and schema as the runner's, at half the price. Each graded record is rewritten in place
// with its pass, score and per-claim grades; every other line of the file is kept byte for byte. A record whose
// claims could not all be graded stays pending, for a later run of this script.
//
//   node src/judge-batch.mts results/pilot-v9/atlas-all/runs.jsonl [more runs.jsonl]

import fs from "node:fs";
import adapter, { JUDGE, batchJudge, judgeCost } from "./bench-atlas.mts";

for (const file of process.argv.slice(2)) {
  const lock = file + ".lock";
  if (fs.existsSync(lock)) {
    const pid = Number(fs.readFileSync(lock, "utf8"));
    let alive = true;
    try { process.kill(pid, 0); } catch { alive = false; }
    if (alive) { console.log(`${file}: a runner (pid ${pid}) is still writing it; skipped`); continue; }
  }
  const lines = fs.readFileSync(file, "utf8").split("\n");
  const pending = lines.map((l, i) => [l, i] as const).filter(([l]) => l).map(([l, i]) => [JSON.parse(l), i] as const).filter(([r]) => r.grade?.pending && !r.harnessError);
  if (!pending.length) { console.log(`${file}: nothing pending`); continue; }
  const tasks = new Map((await adapter.tasks([...new Set(pending.map(([r]) => r.task))])).map((t: any) => [t.id, t]));
  const results = await batchJudge(pending.map(([r]) => ({ claims: (tasks.get(r.task) as any).claims, response: r.lastText ?? r.finalText ?? "" })), JUDGE);
  let graded = 0;
  for (const [k, [r, i]] of pending.entries()) {
    const g = results[k];
    if (!g) continue;
    lines[i] = JSON.stringify({ ...r, pass: g.coverage >= 0.75, score: g.coverage, grade: { judge: JUDGE, judgeUsd: g.usd, perClaim: g.perClaim, batch: true } });
    graded++;
  }
  fs.writeFileSync(file + ".tmp", lines.join("\n"));
  fs.renameSync(file + ".tmp", file);
  console.log(`${file}: graded ${graded} of ${pending.length} pending records; judge spend $${judgeCost.usd.toFixed(2)}`);
}
