// Error-interception study (no model involved). Each task's correct oracle
// program gets one realistic mistake at a time, of the kinds models make
// against an API, and each mutant runs twice: unchecked (as in setups B and C)
// and type-checked (setup D). We record where the mistake surfaces:
//   caught_by_checker   rejected before running; nothing reached the server
//   rejected_by_server  the server refused a call (bad arguments or unknown tool)
//   crashed             the program threw (e.g. reading a field that isn't there)
//   silent_wrong        no error anywhere, but the answer or final state is wrong
//   benign              the mutation made no difference to the outcome
// Two "control" operators (dates, signs) change meaning without breaking any
// type: they show what types cannot catch.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { openSession } from "./server.mts";
import { execute } from "./setups.mts";
import { TASKS, type Task } from "./tasks.mts";
import { HARD_ORACLES } from "./tasks-hard.mts";
import type { Suite } from "./suites.mts";
import { expectations, grade, type Expectation } from "./expect.mts";
import { seed } from "./data.mts";

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));

const TOOL_ALIASES: Record<string, string> = {
  order_get: "get_order", orders_list: "list_orders", customer_get: "get_customer", customers_search: "search_customers",
  products_search: "search_products", inventory_get: "get_inventory", refund_create: "create_refund", shipment_create: "create_shipment",
  discount_create: "create_discount", ticket_create: "create_ticket", tickets_list: "list_tickets", customer_update: "update_customer",
  order_update_status: "update_order_status", inventory_adjust: "adjust_inventory", report_sales: "sales_report",
};
// Natural misreads of the hard suite's API: guessing the conventional name, or
// using a money object as a number.
const HARD_FIELD_ALIASES: Record<string, string> = {
  data: "items", next_page_token: "next_cursor", customer_id: "customerId", sellable: "available", qty: "quantity", history: "events",
  kind: "type", occurred_at: "at", deliver_by: "promisedBy", labels: "tags", plan: "tier", unit_price: "unitPrice", fulfillment: "shipping",
  locations: "levels", speed: "method", email: "emailAddress", sku: "SKU",
};
const FIELD_ALIASES: Record<string, string> = {
  totalCents: "total", nextCursor: "next_cursor", available: "availableUnits", unitPriceCents: "unitPrice", customerId: "customer_id",
  promisedBy: "promised_by", levels: "stock", products: "items", orders: "items", customers: "items", tickets: "items",
  events: "history", lines: "items", email: "emailAddress", tags: "labels", sku: "SKU",
};
const ENUM_KEYS = ["status", "reason", "carrier", "service", "tier", "priority", "category", "warehouse", "kind", "groupBy"];

export type Family = "tool_name" | "arg_name" | "arg_type" | "enum_value" | "result_field" | "money_as_number" | "control_date" | "control_sign";
export const FAMILIES: Record<Family, string> = {
  tool_name: "Hallucinated tool name (order_get → get_order)",
  arg_name: "Argument key in the wrong case (orderId → order_id)",
  arg_type: "Number sent as a string (limit: 50 → \"50\")",
  enum_value: "Enum value in the wrong case (\"paid\" → \"Paid\")",
  result_field: "Misread result field (.totalCents → .total)",
  money_as_number: "Money object used as a number (.total.amount → .total)",
  control_date: "Control: wrong date (2026-04-01 → 2026-03-01)",
  control_sign: "Control: wrong sign or amount (delta: 20 → -20)",
};

interface Mutant { family: Family; site: string; code: string }

function sites(code: string, re: RegExp, replace: (m: RegExpExecArray) => string | undefined, family: Family): Mutant[] {
  const out: Mutant[] = [];
  for (const m of code.matchAll(new RegExp(re.source, "g"))) {
    const rep = replace(m as RegExpExecArray);
    if (rep === undefined || rep === m[0]) continue;
    out.push({ family, site: `${m[0]} → ${rep}`, code: code.slice(0, m.index) + rep + code.slice(m.index! + m[0].length) });
  }
  return out;
}

export function mutants(code: string, suite: Suite = "standard"): Mutant[] {
  if (suite === "hard") return [
    ...sites(code, /shop\.(\w+)\(/, m => TOOL_ALIASES[m[1]] && `shop.${TOOL_ALIASES[m[1]]}(`, "tool_name"),
    ...sites(code, /\b([a-z]+_[a-z_]+)(\s*:)/, m => `${m[1].replace(/_([a-z])/g, (_, c) => c.toUpperCase())}${m[2]}`, "arg_name"),
    ...sites(code, /\b(\w+)(\s*:\s*)(-?\d+)\b/, m => `${m[1]}${m[2]}"${m[3]}"`, "arg_type"),
    ...sites(code, /\b(\w+)(\s*:\s*)"([a-z_]+)"/, m => ENUM_KEYS.includes(m[1]) || ["state", "location", "service_level", "type", "group_by", "plan"].includes(m[1]) ? `${m[1]}${m[2]}"${m[3][0].toUpperCase()}${m[3].slice(1)}"` : undefined, "enum_value"),
    ...sites(code, /(\w|\]|\))\.(\w+)\b(?!\s*\()/, m => m[0].startsWith("shop") ? undefined : HARD_FIELD_ALIASES[m[2]] && `${m[1]}.${HARD_FIELD_ALIASES[m[2]]}`, "result_field"),
    ...sites(code, /\.(total|unit_price)\.amount\b/, m => `.${m[1]}`, "money_as_number"),
    ...sites(code, /"2026-(\d\d)-01T/, m => `"2026-${String(Math.max(1, Number(m[1]) - 1)).padStart(2, "0")}-01T`, "control_date"),
    ...sites(code, /\b(delta|amount|percent_off|amount_off)(\s*:\s*)(\d+)\b/, m => m[1] === "delta" ? `${m[1]}${m[2]}-${m[3]}` : `${m[1]}${m[2]}${Math.max(1, Math.round(Number(m[3]) / 10))}`, "control_sign"),
  ];
  return [
    ...sites(code, /shop\.(\w+)\(/, m => TOOL_ALIASES[m[1]] && `shop.${TOOL_ALIASES[m[1]]}(`, "tool_name"),
    ...sites(code, /\b([a-z]+[A-Z]\w*)(\s*:)/, m => `${m[1].replace(/[A-Z]/g, c => `_${c.toLowerCase()}`)}${m[2]}`, "arg_name"),
    ...sites(code, /\b(\w+)(\s*:\s*)(-?\d+)\b/, m => `${m[1]}${m[2]}"${m[3]}"`, "arg_type"),
    ...sites(code, /\b(\w+)(\s*:\s*)"([a-z_]+)"/, m => ENUM_KEYS.includes(m[1]) ? `${m[1]}${m[2]}"${m[3][0].toUpperCase()}${m[3].slice(1)}"` : undefined, "enum_value"),
    ...sites(code, /(\w|\]|\))\.(\w+)\b(?!\s*\()/, m => m[0].startsWith("shop") ? undefined : FIELD_ALIASES[m[2]] && `${m[1]}.${FIELD_ALIASES[m[2]]}`, "result_field"),
    ...sites(code, /"2026-(\d\d)-01T/, m => `"2026-${String(Math.max(1, Number(m[1]) - 1)).padStart(2, "0")}-01T`, "control_date"),
    ...sites(code, /\b(delta|amountCents|percentOff)(\s*:\s*)(\d+)\b/, m => m[1] === "delta" ? `${m[1]}${m[2]}-${m[3]}` : `${m[1]}${m[2]}${Math.max(1, Math.round(Number(m[3]) / 10))}`, "control_sign"),
  ];
}

type Outcome = "caught_by_checker" | "rejected_by_server" | "crashed" | "silent_wrong" | "benign";
export interface MutantResult { task: string; category: string; family: Family; site: string; checked: boolean; outcome: Outcome; serverCalls: number; writesBeforeFailure: number; message: string }

const SUITE: Suite = process.argv.includes("--hard") ? "hard" : "standard";

async function run(task: Task, exp: Expectation, m: Mutant, checked: boolean): Promise<MutantResult> {
  const s = await openSession(SUITE);
  const r = await execute(checked ? "D" : "C", m.code, s.client, SUITE);
  const final = task.kind === "answer" ? (r.kind === "ok" && r.output.startsWith("=> ") ? `ANSWER: ${r.output.slice(3)}` : "") : "DONE";
  const g = grade(task, exp, s, final);
  const loud = s.log.some(c => c.outcome === "invalid_args" || c.outcome === "unknown_tool");
  const outcome: Outcome = r.kind === "type_error" ? "caught_by_checker" : g.pass ? "benign" : loud ? "rejected_by_server" : r.isError ? "crashed" : "silent_wrong";
  const writes = s.log.filter(c => c.mutating && c.outcome === "ok").length;
  await s.close();
  return { task: task.id, category: task.category, family: m.family, site: m.site, checked, outcome, serverCalls: s.log.length,
    writesBeforeFailure: outcome === "benign" ? 0 : writes, message: r.output.split("\n").slice(0, 2).join(" ").slice(0, 200) };
}

const exp = await expectations();
const results: MutantResult[] = [];
for (const task of TASKS) {
  const seen = new Map<string, number>();
  for (const m of mutants(SUITE === "hard" ? HARD_ORACLES[task.id] : task.oracle, SUITE)) {
    const n = (seen.get(m.site) ?? 0) + 1; seen.set(m.site, n);
    if (n > 1) m.site = `${m.site} (occurrence ${n})`;
    for (const checked of [false, true]) results.push(await run(task, exp.get(task.id)!, m, checked));
  }
}
fs.mkdirSync(path.join(root, "results"), { recursive: true });
fs.writeFileSync(path.join(root, SUITE === "hard" ? "results/mutants-hard.json" : "results/mutants.json"), JSON.stringify(results, null, 1));

const fams = Object.keys(FAMILIES) as Family[];
const outcomes: Outcome[] = ["caught_by_checker", "rejected_by_server", "crashed", "silent_wrong", "benign"];
console.log(`${results.length / 2} mutants over ${TASKS.length} tasks (seed checksum ${seed().orders.length})\n`);
for (const checked of [false, true]) {
  console.log(checked ? "TYPE-CHECKED (setup D)" : "UNCHECKED (setups B/C)");
  console.log(`${"family".padEnd(14)} ${outcomes.map(o => o.padStart(19)).join("")}`);
  for (const f of fams) {
    const rs = results.filter(r => r.family === f && r.checked === checked);
    console.log(`${f.padEnd(14)} ${outcomes.map(o => String(rs.filter(r => r.outcome === o).length).padStart(19)).join("")}  (n=${rs.length})`);
  }
  console.log();
}
