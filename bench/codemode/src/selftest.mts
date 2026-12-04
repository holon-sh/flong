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
const neg = typeCheck(`await shop.refund_create({ orderId: "x", amountCents: "500", reason: "broken" });\nawait shop.order_fetch({ orderId: "x" });`);
console.log(`checker rejects a bad program with ${neg.length} errors:\n  ${neg.join("\n  ")}`);
if (neg.length < 2) bad++;
if (bad) { console.error(`${bad} self-test failures`); process.exit(1); }
console.log("self-test passed");
