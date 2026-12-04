// The task suite. Each task has a prompt, a category, and an oracle: a correct
// solution written as a code-mode program against the generated flong client.
// "answer" tasks are graded on the final ANSWER line and must leave the shop
// unchanged; "state" tasks are graded by comparing the shop's final state
// with the state the oracle leaves, after normalising away ids, timestamps and
// free text.

import type { Db } from "./data.mts";

export type Category = "lookup" | "aggregate" | "mutate" | "workflow";
export interface Task {
  id: string; category: Category; prompt: string; oracle: string;
  kind: "answer" | "state";
  answerType?: "int" | "id" | "text";
  refundLines?: boolean;
}

const pageAll = (tool: string, args: string, key: string) =>
  `const all = []; let cursor: string | undefined;
do { const p = await shop.${tool}({ ${args}${args ? ", " : ""}limit: 50, ...(cursor ? { cursor } : {}) }); all.push(...p.${key}); cursor = p.nextCursor ?? undefined; } while (cursor);`;

export const TASKS: Task[] = [
  // ---- lookup -------------------------------------------------------------------
  {
    id: "lookup-order-email", category: "lookup", kind: "answer", answerType: "text",
    prompt: "What is the email address of the customer who placed order ord_50123?",
    oracle: `const o = await shop.order_get({ orderId: "ord_50123" }); const c = await shop.customer_get({ customerId: o.customerId }); return c.email;`,
  },
  {
    id: "lookup-available-stock", category: "lookup", kind: "answer", answerType: "int",
    prompt: "How many units of the Pour-Over Kettle are available to sell (on hand minus reserved) across all warehouses combined?",
    oracle: `const p = await shop.products_search({ query: "Pour-Over Kettle" }); const inv = await shop.inventory_get({ sku: p.products[0].sku }); return inv.levels.reduce((s, l) => s + l.available, 0);`,
  },
  {
    id: "lookup-latest-order-total", category: "lookup", kind: "answer", answerType: "int",
    prompt: "What is the total, in cents, of the most recently placed order of customer cus_1025?",
    oracle: `${pageAll("orders_list", `customerId: "cus_1025"`, "orders")} return all[all.length - 1].totalCents;`,
  },

  // ---- aggregate (read-only fan-out) ----------------------------------------------
  {
    id: "agg-late-q2", category: "aggregate", kind: "answer", answerType: "int",
    prompt: "Of the orders placed between 2026-04-01 and 2026-07-01 (UTC, end exclusive) whose current status is delivered, how many were delivered after their promised delivery deadline?",
    oracle: `${pageAll("orders_list", `status: "delivered", placedAfter: "2026-04-01T00:00:00Z", placedBefore: "2026-07-01T00:00:00Z"`, "orders")}
let late = 0;
for (const s of all) { const o = await shop.order_get({ orderId: s.id }); const d = o.events.find(e => e.type === "delivered"); if (d && d.at > o.shipping.promisedBy) late++; }
return late;`,
  },
  {
    id: "agg-top-spender-h1", category: "aggregate", kind: "answer", answerType: "id",
    prompt: "Which customer has the largest total over their orders placed in the first half of 2026 (before 2026-07-01 UTC), not counting cancelled orders? Treat EUR and USD as equal. Answer with the customer id.",
    oracle: `${pageAll("orders_list", `placedBefore: "2026-07-01T00:00:00Z"`, "orders")}
const t = new Map<string, number>();
for (const o of all) if (o.status !== "cancelled") t.set(o.customerId, (t.get(o.customerId) ?? 0) + o.totalCents);
return [...t].sort((a, b) => b[1] - a[1])[0][0];`,
  },
  {
    id: "agg-category-revenue-oct", category: "aggregate", kind: "answer", answerType: "text",
    prompt: "Which product category had the most revenue from orders placed in October 2026 (UTC)? Answer with the category name.",
    oracle: `const r = await shop.report_sales({ groupBy: "category", from: "2026-10-01T00:00:00Z", to: "2026-11-01T00:00:00Z" });
const text = (r.content as { type: string; text: string }[])[0].text;
const rows = JSON.parse(text) as { key: string; revenueCents: number }[];
return rows.sort((a, b) => b.revenueCents - a.revenueCents)[0].key;`,
  },
  {
    id: "agg-overnight-march", category: "aggregate", kind: "answer", answerType: "int",
    prompt: "How many orders placed in March 2026 (UTC), whatever their status, were shipped with the overnight shipping method?",
    oracle: `${pageAll("orders_list", `placedAfter: "2026-03-01T00:00:00Z", placedBefore: "2026-04-01T00:00:00Z"`, "orders")}
let n = 0; for (const s of all) { const o = await shop.order_get({ orderId: s.id }); if (o.shipping.method === "overnight") n++; } return n;`,
  },
  {
    id: "agg-vip-open-tickets", category: "aggregate", kind: "answer", answerType: "int",
    prompt: "How many open support tickets belong to customers tagged vip?",
    oracle: `${pageAll("customers_search", `tag: "vip"`, "customers")}
let n = 0; for (const c of all) { const t = await shop.tickets_list({ customerId: c.id, status: "open", limit: 50 }); n += t.tickets.length; } return n;`,
  },
  {
    id: "agg-best-stocked-outdoor", category: "aggregate", kind: "answer", answerType: "id",
    prompt: "Among outdoor products priced under $100, which one has the most units available (on hand minus reserved) in the ams warehouse? Answer with its SKU.",
    oracle: `const p = await shop.products_search({ category: "outdoor", maxPriceCents: 9999, limit: 50 });
let best = "", most = -1;
for (const x of p.products) { const inv = await shop.inventory_get({ sku: x.sku }); const a = inv.levels.find(l => l.warehouse === "ams")!.available; if (a > most) { most = a; best = x.sku; } }
return best;`,
  },

  // ---- mutate (one schema-heavy write) ---------------------------------------------
  {
    id: "mut-partial-refund", category: "mutate", kind: "state", refundLines: true,
    prompt: "Order ord_50268 arrived with one of its Camp Stoves damaged. Refund exactly the price of that one unit, with reason damaged, and record which item and quantity the refund is for.",
    oracle: `const o = await shop.order_get({ orderId: "ord_50268" }); const p = await shop.products_search({ query: "Camp Stove" });
const line = o.lines.find(l => l.sku === p.products[0].sku)!;
await shop.refund_create({ orderId: o.id, amountCents: line.unitPriceCents, reason: "damaged", lines: [{ sku: line.sku, quantity: 1 }] });`,
  },
  {
    id: "mut-ship-two-packages", category: "mutate", kind: "state",
    prompt: "Ship order ord_50314 with FedEx two-day in two packages: one weighs 1.2 kg and measures 30 × 20 × 10 cm (length × width × height); the other weighs 800 g and measures 25 × 15 × 8 cm.",
    oracle: `await shop.shipment_create({ orderId: "ord_50314", carrier: "fedex", service: "two_day", packages: [
  { weightGrams: 1200, dimensionsCm: { length: 30, width: 20, height: 10 } },
  { weightGrams: 800, dimensionsCm: { length: 25, width: 15, height: 8 } } ] });`,
  },
  {
    id: "mut-discount-category", category: "mutate", kind: "state",
    prompt: "Create the discount code OUTDOOR15: 15% off everything in the outdoor category, expiring at 2026-12-31T23:59:59Z, limited to 500 redemptions.",
    oracle: `await shop.discount_create({ code: "OUTDOOR15", percentOff: 15, appliesTo: { kind: "category", category: "outdoor" }, expiresAt: "2026-12-31T23:59:59Z", maxRedemptions: 500 });`,
  },
  {
    id: "mut-discount-skus", category: "mutate", kind: "state",
    prompt: "Create the discount code BOOKS5 for $5 off the books Bread Science and The Long Trail only, expiring at 2027-01-31T23:59:59Z.",
    oracle: `const a = await shop.products_search({ query: "Bread Science" }); const b = await shop.products_search({ query: "The Long Trail" });
await shop.discount_create({ code: "BOOKS5", amountOffCents: 500, appliesTo: { kind: "skus", skus: [a.products[0].sku, b.products[0].sku] }, expiresAt: "2027-01-31T23:59:59Z" });`,
  },
  {
    id: "mut-customer-moved", category: "mutate", kind: "state",
    prompt: "Customer cus_1012 has moved to 12 Rue Neuve, 69002 Lyon, France. Update their address, and tag them moved while keeping their existing tags.",
    oracle: `const c = await shop.customer_get({ customerId: "cus_1012" });
await shop.customer_update({ customerId: c.id, patch: { address: { line1: "12 Rue Neuve", city: "Lyon", postalCode: "69002", country: "FR" }, tags: [...c.tags, "moved"] } });`,
  },
  {
    id: "mut-restock-headlamps", category: "mutate", kind: "state",
    prompt: "We received a delivery of Headlamps: add 25 units to the nyc warehouse and 10 units to the sfo warehouse.",
    oracle: `const p = await shop.products_search({ query: "Headlamp" });
await shop.inventory_adjust({ sku: p.products[0].sku, warehouse: "nyc", delta: 25, reason: "restock" });
await shop.inventory_adjust({ sku: p.products[0].sku, warehouse: "sfo", delta: 10, reason: "restock" });`,
  },
  {
    id: "mut-cancel-with-reason", category: "mutate", kind: "state",
    prompt: "The customer asked us to cancel order ord_50110. Cancel it, giving the reason customer request.",
    oracle: `await shop.order_update_status({ orderId: "ord_50110", status: "cancelled", reason: "customer request" });`,
  },

  // ---- workflow (conditional multi-step writes) -------------------------------------
  {
    id: "wf-refund-late-q3", category: "workflow", kind: "state",
    prompt: "For every order placed in Q3 2026 (2026-07-01 to 2026-10-01 UTC, end exclusive) by a pro or enterprise customer that is currently delivered and was delivered after its promised deadline, refund the order in full with reason late. Don't touch any other order.",
    oracle: `${pageAll("orders_list", `status: "delivered", placedAfter: "2026-07-01T00:00:00Z", placedBefore: "2026-10-01T00:00:00Z"`, "orders")}
for (const s of all) {
  const c = await shop.customer_get({ customerId: s.customerId }); if (c.tier === "free") continue;
  const o = await shop.order_get({ orderId: s.id }); const d = o.events.find(e => e.type === "delivered");
  if (d && d.at > o.shipping.promisedBy) await shop.refund_create({ orderId: o.id, amountCents: o.totalCents, reason: "late" });
}`,
  },
  {
    id: "wf-cancel-stale-pending", category: "workflow", kind: "state",
    prompt: "Cancel every order that is still pending and was placed before 2026-06-01T00:00:00Z, giving the reason stale.",
    oracle: `${pageAll("orders_list", `status: "pending", placedBefore: "2026-06-01T00:00:00Z"`, "orders")}
for (const o of all) await shop.order_update_status({ orderId: o.id, status: "cancelled", reason: "stale" });`,
  },
  {
    id: "wf-churn-tickets", category: "workflow", kind: "state",
    prompt: "For every customer tagged churn-risk who has at least one refunded order, open a high priority ticket with the subject \"Retention check-in\" (exactly), a short body of your choice, and all of that customer's refunded orders as related orders.",
    oracle: `const cs = await shop.customers_search({ tag: "churn-risk", limit: 50 });
for (const c of cs.customers) {
  const os = await shop.orders_list({ customerId: c.id, status: "refunded", limit: 50 });
  if (os.orders.length) await shop.ticket_create({ customerId: c.id, subject: "Retention check-in", priority: "high", body: "Check in.", relatedOrderIds: os.orders.map(o => o.id) });
}`,
  },
  {
    id: "wf-ship-customer-paid", category: "workflow", kind: "state",
    prompt: "Ship every paid order of customer cus_1034 with UPS ground, each as a single package of 1 kg measuring 30 × 20 × 15 cm (length × width × height).",
    oracle: `const os = await shop.orders_list({ customerId: "cus_1034", status: "paid", limit: 50 });
for (const o of os.orders) await shop.shipment_create({ orderId: o.id, carrier: "ups", service: "ground", packages: [{ weightGrams: 1000, dimensionsCm: { length: 30, width: 20, height: 15 } }] });`,
  },
  {
    id: "wf-upgrade-big-spenders", category: "workflow", kind: "state",
    prompt: "Upgrade to the pro tier every free-tier customer whose orders, excluding cancelled ones, add up to at least $3,000 in total over all time. Treat EUR and USD as equal.",
    oracle: `${pageAll("orders_list", "", "orders")}
const t = new Map<string, number>(); for (const o of all) if (o.status !== "cancelled") t.set(o.customerId, (t.get(o.customerId) ?? 0) + o.totalCents);
const free = []; let next: string | undefined;
do { const p = await shop.customers_search({ tier: "free", limit: 50, ...(next ? { cursor: next } : {}) }); free.push(...p.customers); next = p.nextCursor ?? undefined; } while (next);
for (const c of free) if ((t.get(c.id) ?? 0) >= 300000) await shop.customer_update({ customerId: c.id, patch: { tier: "pro" } });`,
  },
  {
    id: "wf-restock-low-home", category: "workflow", kind: "state",
    prompt: "For every home-category product with fewer than 15 units available (on hand minus reserved) in the ams warehouse, restock 20 units there.",
    oracle: `const ps = await shop.products_search({ category: "home", limit: 50 });
for (const p of ps.products) { const inv = await shop.inventory_get({ sku: p.sku }); if (inv.levels.find(l => l.warehouse === "ams")!.available < 15) await shop.inventory_adjust({ sku: p.sku, warehouse: "ams", delta: 20, reason: "restock" }); }`,
  },
];

// ---- grading -------------------------------------------------------------------------

// JSON with object keys sorted, so key order never decides a comparison.
export const canon = (v: unknown): string => JSON.stringify(v, (_k, x) => x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => a.localeCompare(b))) : x);
const sortBy = <T,>(xs: T[]) => xs.map(x => canon(x)).sort();
const ms = (s: unknown) => { const t = new Date(String(s)).getTime(); return Number.isNaN(t) ? String(s) : t; };

export function normalize(db: Db, task?: Task) {
  const net = new Map<string, number>();
  for (const a of db.adjustments) net.set(`${a.sku}/${a.warehouse}/${a.reason}`, (net.get(`${a.sku}/${a.warehouse}/${a.reason}`) ?? 0) + a.delta);
  return {
    customers: db.customers.map(c => canon({ id: c.id, tier: c.tier, tags: [...c.tags].sort(), address: c.address })),
    orders: db.orders.map(o => ({ id: o.id, status: o.status })),
    refunds: sortBy(db.refunds.map(r => ({ orderId: r.orderId, amountCents: r.amountCents, reason: r.reason, ...(task?.refundLines ? { lines: sortBy(r.lines) } : {}) }))),
    shipments: sortBy(db.shipments.map(s => ({ orderId: s.orderId, carrier: s.carrier, service: s.service, packages: sortBy(s.packages) }))),
    tickets: sortBy(db.tickets.map(t => ({ customerId: t.customerId, subject: t.subject, priority: t.priority, status: t.status, related: [...t.relatedOrderIds].sort() }))),
    discounts: sortBy(db.discounts.map((d: any) => ({ code: d.code, percentOff: d.percentOff, amountOffCents: d.amountOffCents, expiresAt: ms(d.expiresAt), maxRedemptions: d.maxRedemptions,
      appliesTo: d.appliesTo?.kind === "skus" ? { ...d.appliesTo, skus: [...d.appliesTo.skus].sort() } : d.appliesTo }))),
    stock: db.stock.map(s => `${s.sku}/${s.warehouse}/${s.onHand}`),
    adjustments: [...net].filter(([, v]) => v !== 0).map(([k, v]) => `${k}:${v}`).sort(),
  };
}

export function extractAnswer(text: string): string | undefined {
  const m = [...text.matchAll(/ANSWER:\s*(.+)/g)];
  return m.length ? m[m.length - 1][1].trim().replace(/^[`*"']+|[`*"'.]+$/g, "") : undefined;
}

export function answersMatch(task: Task, got: string | undefined, want: unknown): boolean {
  if (got === undefined) return false;
  if (task.answerType === "int") return Number(got.replace(/[,$\s]|cents?/gi, "")) === Number(want);
  return got.toLowerCase() === String(want).toLowerCase();
}

export function diffKeys(a: ReturnType<typeof normalize>, b: ReturnType<typeof normalize>) {
  return (Object.keys(a) as (keyof typeof a)[]).filter(k => canon(a[k]) !== canon(b[k]));
}
