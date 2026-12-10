// Grades MCP-Atlas records that the runner left ungraded (ATLAS_DEFER_JUDGE=1), in batches at half the price, each
// with the judge its record names: a Claude model through the Message Batches API, or MCP-Atlas's own judge model
// through the Gemini API's batch mode (src/judge-gemini.mts). The prompt and schema are the runner's. Each graded
// record is rewritten in place with its pass, score and per-claim grades; every other line of the file is kept byte
// for byte. A record whose claims could not all be graded stays pending, for a later run of this script.
//
// The script holds the file's lock (src/lock.mts) from before it reads the file until it has rewritten it: a runner
// or a second judge run started meanwhile is refused, so no record is dropped and no batch is sent twice. With
// BUDGET_USD set, a file is not graded when its folder's cost plus this grading would pass the cap (src/spend.mts).
// --resume-batch collects batches an interrupted run already sent for the same file, instead of sending them again:
// one Anthropic batch id, or the Gemini batch names in the order the earlier run logged them.
//
//   node src/judge-batch.mts results/tier1/atlas-all/runs.jsonl [more runs.jsonl] [--resume-batch <id>[,<id>...]]

import fs from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";
import adapter, { JUDGE, batchJudge, judgeCost } from "./bench-atlas.mts";
import { batchGeminiJudge, geminiCost } from "./judge-gemini.mts";
import { lockFile } from "./lock.mts";
import { guard, judgeUsd } from "./spend.mts";

const { values: opt, positionals: files } = parseArgs({ allowPositionals: true, options: { "resume-batch": { type: "string", default: "" } } });
if (opt["resume-batch"] && files.length !== 1) throw new Error("--resume-batch collects one earlier run's batches: name the one runs.jsonl it was grading");

for (const file of files) {
  let release: () => void;
  try { release = lockFile(file, "judge-batch.mts"); } catch (e) { console.log(`${file}: skipped: ${(e as Error).message}`); process.exitCode = 1; continue; }
  try {
    const lines = fs.readFileSync(file, "utf8").split("\n");
    const records = lines.map((l) => (l ? JSON.parse(l) : undefined));
    const pending = records.map((r, i) => [r, i] as const).filter(([r]) => r?.grade?.pending && !r.harnessError);
    if (!pending.length) { console.log(`${file}: nothing pending`); continue; }
    const judgeOf = (r: any): string => r.grade.judge ?? JUDGE;
    const judges = [...new Set(pending.map(([r]) => judgeOf(r)))];
    if (judges.some((j) => j.startsWith("gemini")) && !process.env.GEMINI_API_KEY) throw new Error(`GEMINI_API_KEY is not set, and ${file} has answers for ${judges.find((j) => j.startsWith("gemini"))} to grade`);
    if (opt["resume-batch"] && judges.length !== 1) throw new Error(`--resume-batch: ${file} has answers pending for ${judges.join(" and ")}; their batches cannot be told apart`);
    // What one answer costs a judge, batched: the mean over the records it has graded in this file, or pilot 11's.
    const perAnswer = (judge: string) => {
      const paid = records.filter((r) => r?.grade?.judge === judge).map((r) => r.grade.judgeUsd).filter((n) => typeof n === "number" && n > 0);
      return paid.length ? paid.reduce((a, b) => a + b, 0) / paid.length : judgeUsd(judge);
    };
    guard(path.resolve(path.dirname(file), ".."), pending.reduce((n, [r]) => n + perAnswer(judgeOf(r)), 0), `grading ${pending.length} answers of ${file}`, pending.reduce((n, [r]) => n + judgeUsd(judgeOf(r)), 0));
    const tasks = new Map((await adapter.tasks([...new Set(pending.map(([r]) => r.task))])).map((t: any) => [t.id, t]));
    const rewritten = new Map<number, string>();
    for (const judge of judges) {
      const mine = pending.filter(([r]) => judgeOf(r) === judge);
      const items = mine.map(([r]) => ({ claims: (tasks.get(r.task) as any).claims, response: r.lastText ?? r.finalText ?? "" }));
      const results = judge.startsWith("gemini")
        ? await batchGeminiJudge(items, { model: judge, resume: opt["resume-batch"] ? opt["resume-batch"].split(",") : [] })
        : await batchJudge(items, judge, console.log, opt["resume-batch"] || undefined);
      for (const [k, [r, i]] of mine.entries()) {
        const g = results[k];
        if (g) rewritten.set(i, JSON.stringify({ ...r, pass: g.coverage >= 0.75, score: g.coverage, grade: { judge, judgeUsd: g.usd, perClaim: g.perClaim, batch: true } }));
      }
    }
    // The file is read again, and a line is replaced only where it still holds the record that was graded.
    const now = fs.readFileSync(file, "utf8").split("\n");
    let graded = 0;
    for (const [i, line] of rewritten) if (now[i] === lines[i]) { now[i] = line; graded++; }
    fs.writeFileSync(file + ".tmp", now.join("\n"));
    fs.renameSync(file + ".tmp", file);
    console.log(`${file}: graded ${graded} of ${pending.length} pending records${graded < rewritten.size ? ` (${rewritten.size - graded} grades not written: their lines changed while the batch was out)` : ""}; judge spend $${(judgeCost.usd + geminiCost.usd).toFixed(2)}`);
  } finally { release(); }
}
