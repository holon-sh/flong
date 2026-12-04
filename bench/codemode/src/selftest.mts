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
const neg = typeCheck(`await shop.refund_create({ orderId: "x", amountCents: "500", reason: "broken" });\nawait shop.order_fetch({ orderId: "x" });`);
console.log(`checker rejects a bad program with ${neg.length} errors:\n  ${neg.join("\n  ")}`);
if (neg.length < 2) bad++;
if (bad) { console.error(`${bad} self-test failures`); process.exit(1); }
console.log("self-test passed");
