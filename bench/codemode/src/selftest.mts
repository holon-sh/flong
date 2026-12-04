// Checks the benchmark itself: every oracle type-checks and runs; answer tasks
// leave the shop unchanged; state tasks change it; and a do-nothing run fails
// every state task.
import { expectations, grade } from "./expect.mts";
import { openSession } from "./server.mts";
import { TASKS, normalize, diffKeys } from "./tasks.mts";
import { seed } from "./data.mts";
import { typeCheck } from "./setups.mts";

const exp = await expectations();
let bad = 0;
for (const t of TASKS) {
  const e = exp.get(t.id)!;
  const changed = diffKeys(e.state, normalize(seed(), t));
  const ok = t.kind === "answer" ? changed.length === 0 && e.answer !== undefined : changed.length > 0;
  const s = await openSession();
  const g = grade(t, e, s, t.kind === "answer" ? "ANSWER: 0" : "DONE");
  await s.close();
  if (!ok || g.pass) bad++;
  console.log(`${ok && !g.pass ? "ok  " : "FAIL"} ${t.id.padEnd(28)} ${t.kind === "answer" ? `answer=${JSON.stringify(e.answer)}` : `changes=${changed.join(",")}`}`);
}
// Key order must not matter: the same changes written with keys in another order still pass.
for (const [id, from, to] of [
  ["mut-customer-moved", `line1: "12 Rue Neuve", city: "Lyon", postalCode: "69002", country: "FR"`, `country: "FR", postalCode: "69002", city: "Lyon", line1: "12 Rue Neuve"`],
  ["mut-ship-two-packages", `{ weightGrams: 1200, dimensionsCm: { length: 30, width: 20, height: 10 } }`, `{ dimensionsCm: { height: 10, width: 20, length: 30 }, weightGrams: 1200 }`],
] as const) {
  const t = TASKS.find(x => x.id === id)!;
  const s = await openSession();
  const { execute } = await import("./setups.mts");
  await execute("C", t.oracle.replace(from, to), s.client);
  const g = grade(t, exp.get(id)!, s, "DONE");
  await s.close();
  if (!g.pass || !t.oracle.includes(from)) bad++;
  console.log(`${g.pass ? "ok  " : "FAIL"} ${id} with keys reordered`);
}
// The hard suite: each oracle type-checks against its own client and reaches the same answer or state.
{
  const { HARD_ORACLES } = await import("./tasks-hard.mts");
  const { execute } = await import("./setups.mts");
  for (const t of TASKS) {
    const s = await openSession("hard");
    const r = await execute("D", HARD_ORACLES[t.id], s.client, "hard");
    const answer = r.output.startsWith("=> ") ? r.output.slice(3).trim() : "";
    const g = grade(t, exp.get(t.id)!, s, t.kind === "answer" ? `ANSWER: ${answer}` : "DONE");
    await s.close();
    if (!g.pass) { bad++; console.log(`FAIL hard ${t.id}: ${r.output.slice(0, 300)} ${g.wrongState}`); }
  }
  console.log(`hard suite: ${TASKS.length} oracles checked`);
}
// Every prompt carries the API description its setup promises, and nothing unrendered.
{
  const { systemPrompt, SETUPS } = await import("./setups.mts");
  const shows: Record<string, string[]> = {
    B: ['"inputSchema"'], C: ["export interface Inputs"], D: ["export interface Inputs", "tsc --strict"], E: ["export interface Inputs", '"inputSchema"'],
    F: ["export interface Inputs", "may not opt out"], G: ["export interface Inputs", '"inputSchema"'], H: ["export interface Inputs", "/**"],
    I: ["export interface Inputs", "/**", "may not opt out"], PB: ['"inputSchema"', "async def main"], PC: ["class Inputs", "async def main"],
    PH: ["class Inputs", '"""'], PI: ["class Inputs", '"""', "mypy --strict"],
    PS: ["class Inputs", '"""', "Literal[\"free\", \"pro\", \"enterprise\"]"],
  };
  for (const setup of Object.keys(SETUPS) as (keyof typeof SETUPS)[]) for (const suite of ["standard", "hard"] as const) {
    const prompt = systemPrompt(setup, suite);
    const missing = (shows[setup] ?? []).filter(text => !prompt.includes(text));
    const broken = ["[object Object]", "undefined"].filter(text => prompt.includes(text));
    const before = ["C", "D", "F", "PC"].includes(setup) && (prompt.includes("/**") || prompt.includes('"""'));
    if (missing.length || broken.length || before) { bad++; console.log(`FAIL prompt ${setup} ${suite}: missing ${missing} broken ${broken} docs-in-before ${before}`); }
  }
  console.log("prompts checked");
}
// The TypeScript oracles pass the documented client's gate (setup I), and the Python
// oracles pass mypy --strict (PI) and run on the old client (PC), on both suites.
{
  const { execute, executePython } = await import("./setups.mts");
  const { HARD_ORACLES } = await import("./tasks-hard.mts");
  const { PYTHON_ORACLES } = await import("./tasks-python.mts");
  for (const suite of ["standard", "hard"] as const) for (const [setup, oracle] of [
    ["I", (t: (typeof TASKS)[number]) => suite === "standard" ? t.oracle : HARD_ORACLES[t.id]],
    ["PI", (t: (typeof TASKS)[number]) => PYTHON_ORACLES[suite][t.id]],
    ["PC", (t: (typeof TASKS)[number]) => PYTHON_ORACLES[suite][t.id]],
    ["PS", (t: (typeof TASKS)[number]) => PYTHON_ORACLES[suite][t.id]],
  ] as const) {
    const results = await Promise.all(TASKS.map(async t => {
      const s = await openSession(suite);
      const r = setup === "I" ? await execute(setup, oracle(t), s.client, suite) : await executePython(setup, oracle(t), s.url, suite);
      const answer = r.output.startsWith("=> ") ? r.output.slice(3).trim() : "";
      const g = grade(t, exp.get(t.id)!, s, t.kind === "answer" ? `ANSWER: ${answer}` : "DONE");
      await s.close();
      if (!g.pass) { bad++; console.log(`FAIL ${setup} ${suite} ${t.id}: ${r.output.slice(0, 400)} ${g.wrongState}`); }
      return g.pass;
    }));
    console.log(`${setup} ${suite}: ${results.filter(Boolean).length}/${TASKS.length} oracles pass`);
  }
}
const neg = typeCheck(`await shop.refund_create({ orderId: "x", amountCents: "500", reason: "broken" });\nawait shop.order_fetch({ orderId: "x" });`);
console.log(`checker rejects a bad program with ${neg.length} errors:\n  ${neg.join("\n  ")}`);
if (neg.length < 2) bad++;
if (bad) { console.error(`${bad} self-test failures`); process.exit(1); }
console.log("self-test passed");
