// Grades MCP-Atlas records that the runner left ungraded (ATLAS_DEFER_JUDGE=1) with no API: Claude Code sessions
// answer in the judge's place through src/session-relay.mts, one session an answer. A session is given the
// answer's claims one request at a time, each the request src/judge-batch.mts would send for it (judgeParams: the
// prompt and schema are the runner's), and writes the JSON the schema asks for. An empty or failed answer is scored
// 0 with no session, as MCP-Atlas does. A claim is judged alone by the API and after the answer's earlier claims by
// a session; session-run/judge_check_report.py measures what that changes.
//
// A grade counts only if its session kept to the relay's commands, and that is read from the session's transcript
// once it has ended (session-run/judge_apply.py). So a pass has three steps:
//
//   node src/judge-session.mts plan [--lanes k] <runs.jsonl>...
//       prints the answers that need a session, in the order of the files and their lines, one a line:
//       {"plan": {"lane", "answer", "file", "line", "model", "task", "rep", "arm", "claims"}}. Lane i of k takes
//       every k-th of them, numbered from 1: the number its session is started with.
//   node src/session-relay.mts judge <relay folder> [--lane i/k] <runs.jsonl>...
//       sends the lane's claims to its sessions and writes one line to <relay folder>/grades.jsonl per answer
//       whose claims were all graded. An answer a session left part graded is not written: it stays pending.
//       After three answers in a row that no session graded, the pass ends.
//   node src/judge-session.mts write --kept <kept.jsonl> <runs.jsonl>...
//       rewrites in place each record whose grade <kept.jsonl> names ({"relay", "answer", "session"}, one a line),
//       and each pending record with an empty answer: its pass, score and per-claim grades, as src/judge-batch.mts
//       writes them, with the session in place of the batch. The file's lock is held (src/lock.mts), every other
//       line is kept byte for byte, and a grade is written only where the line is still the one that was judged.
//
// --judge names the model the sessions stand in for (claude-sonnet-5-5); a record that names another judge is left
// to that judge's script.

import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";
import Anthropic from "@anthropic-ai/sdk";
import adapter, { JUDGE, coverageOf, emptyResponse, judgeParams } from "./bench-atlas.mts";
import { lockFile } from "./lock.mts";

const [command, ...argv] = process.argv.slice(2);
if (!["plan", "ask", "write"].includes(command)) {
  console.error("usage: judge-session.mts plan [--lanes k] <runs.jsonl>... | write --kept <kept.jsonl> <runs.jsonl>...   (ask is run by session-relay.mts judge)");
  process.exit(2);
}
const { values: opt, positionals } = parseArgs({ args: argv, allowPositionals: true, options: {
  lanes: { type: "string", default: "1" }, lane: { type: "string", default: "" }, into: { type: "string" }, kept: { type: "string" }, judge: { type: "string", default: JUDGE },
} });
if (!positionals.length) throw new Error("name the runs.jsonl files to grade");
const files = positionals.map((f) => fs.realpathSync(f));
const [lane, lanes] = opt.lane ? opt.lane.split("/").map(Number) : [0, Number(opt.lanes)];
if (!Number.isInteger(lanes) || lanes < 1 || !Number.isInteger(lane) || lane < 0 || lane >= lanes) throw new Error("--lanes is a whole number of 1 or more, and --lane is i/k with i from 0 to k-1");

const sha = (line: string) => crypto.createHash("sha256").update(line).digest("hex");
const responseOf = (r: any): string => r.lastText ?? r.finalText ?? "";
const waits = (r: any) => r?.grade?.pending && !r.harnessError && (r.grade.judge ?? JUDGE) === opt.judge;
// The answers waiting for this judge that a session must read, each with its lane and its number there.
const asked = () => files.flatMap((file) => fs.readFileSync(file, "utf8").split("\n").flatMap((line, i) => {
  const r = line ? JSON.parse(line) : undefined;
  return waits(r) && !emptyResponse(responseOf(r)) ? [{ file, line: i, sha: sha(line), record: r }] : [];
})).map((a, n) => ({ ...a, lane: n % lanes, answer: Math.floor(n / lanes) + 1 }));
const claimsOf = async (records: any[]) => new Map((await adapter.tasks([...new Set(records.map((r) => r.task))])).map((t: any) => [t.id, t.claims as string[]]));

if (command === "plan") {
  const all = asked(), claims = await claimsOf(all.map((a) => a.record));
  for (const a of all) console.log(JSON.stringify({ plan: { lane: a.lane, answer: a.answer, file: a.file, line: a.line, model: a.record.model, task: a.record.task, rep: a.record.rep, arm: a.record.arm, claims: claims.get(a.record.task)!.length } }));
}

if (command === "ask") {
  // The relay's stand-in and nothing else: with a real key this would send every claim to the API and be billed.
  if (process.env.ANTHROPIC_API_KEY !== "dry-run" || !opt.into) throw new Error("ask is run by `node src/session-relay.mts judge <relay folder> ...`, not by hand");
  const mine = asked().filter((a) => a.lane === lane), claims = await claimsOf(mine.map((a) => a.record));
  const anthropic = new Anthropic({ maxRetries: 8, timeout: 600_000 });
  console.log(`judge: ${mine.length} answers for ${opt.judge}, lane ${lane} of ${lanes}`);
  let unanswered = 0;
  for (const a of mine) {
    const perClaim: { claim: string; outcome: string; reason: string }[] = [], of = claims.get(a.record.task)!;
    let lost = "";
    for (const [j, claim] of of.entries()) {
      try {
        const res = await anthropic.messages.create(judgeParams(claim, responseOf(a.record).slice(0, 500_000), opt.judge!), { headers: { "x-judge-answer": String(a.answer), "x-judge-claim": String(j + 1) } });
        const o = JSON.parse(res.content.filter((b): b is Anthropic.TextBlock => b.type === "text").map((b) => b.text).join(""));
        perClaim.push({ claim, outcome: o.coverage_outcome, reason: String(o.justification).slice(0, 400) });
      } catch (e) { lost = (e as Error).message.slice(0, 200); break; }
    }
    const name = `${a.record.model} ${a.record.task} #${a.record.rep} ${a.record.arm}`;
    if (lost) {
      console.log(`[${a.answer}] ${name}: left pending after ${perClaim.length} of ${of.length} claims: ${lost}`);
      if (++unanswered === 3) { console.log("STOPPED: three answers in a row were not graded; the rest stay pending for the next pass"); process.exitCode = 2; break; }
      continue;
    }
    unanswered = 0;
    const coverage = coverageOf(perClaim);
    fs.appendFileSync(path.join(opt.into, "grades.jsonl"), JSON.stringify({ answer: a.answer, file: a.file, line: a.line, sha: a.sha, judge: opt.judge, coverage, perClaim }) + "\n");
    console.log(`[${a.answer}] ${name}: ${coverage >= 0.75 ? "PASS" : "FAIL"} ${coverage}`);
  }
}

if (command === "write") {
  const load = (f: string) => fs.readFileSync(f, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
  const kept = new Map<string, any>();
  for (const k of opt.kept ? load(opt.kept) : []) {
    const g = load(path.join(k.relay, "grades.jsonl")).find((g) => g.answer === k.answer);
    if (!g || !k.session) throw new Error(`${opt.kept}: ${k.relay} answer ${k.answer} has ${g ? "no session named" : "no grade in grades.jsonl"}`);
    kept.set(`${g.file}|${g.line}|${g.sha}`, { ...g, session: k.session });
  }
  for (const file of files) {
    let release: () => void;
    try { release = lockFile(file, "judge-session.mts"); } catch (e) { console.log(`${file}: skipped: ${(e as Error).message}`); process.exitCode = 1; continue; }
    try {
      const lines = fs.readFileSync(file, "utf8").split("\n"), records = lines.map((l) => (l ? JSON.parse(l) : undefined));
      const claims = await claimsOf(records.filter(waits));
      let graded = 0, empty = 0;
      for (const [i, r] of records.entries()) {
        if (!waits(r)) continue;
        const g = kept.get(`${file}|${i}|${sha(lines[i])}`);
        if (emptyResponse(responseOf(r))) { lines[i] = JSON.stringify({ ...r, pass: false, score: 0, grade: { judge: opt.judge, judgeUsd: 0, perClaim: claims.get(r.task)!.map((claim) => ({ claim, outcome: "not_fulfilled", reason: "empty response" })) } }); empty++; }
        else if (g) { lines[i] = JSON.stringify({ ...r, pass: g.coverage >= 0.75, score: g.coverage, grade: { judge: opt.judge, judgeUsd: 0, perClaim: g.perClaim, session: g.session } }); graded++; }
      }
      fs.writeFileSync(file + ".tmp", lines.join("\n"));
      fs.renameSync(file + ".tmp", file);
      console.log(`${file}: ${graded} answers graded by sessions, ${empty} empty answers scored 0, ${records.filter(waits).length - graded - empty} still pending`);
    } finally { release(); }
  }
}
