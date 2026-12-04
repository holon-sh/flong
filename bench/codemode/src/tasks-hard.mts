// Oracle programs for the "hard" suite's API. They must reach the same answer
// or final state as the standard oracles (checked by selftest), which shows the
// adapter keeps each task's meaning.

const pageAll = (tool: string, args: string) =>
  `const all = []; let token: string | undefined;
do { const p = await shop.${tool}({ ${args}${args ? ", " : ""}page_size: 50, ...(token ? { page_token: token } : {}) }); all.push(...p.data); token = p.next_page_token ?? undefined; } while (token);`;

export const HARD_ORACLES: Record<string, string> = {
  "lookup-order-email": `const o = await shop.order_get({ order_id: "ord_50123" }); const c = await shop.customer_get({ customer_id: o.customer_id }); return c.email;`,
  "lookup-available-stock": `const p = await shop.products_search({ q: "Pour-Over Kettle" }); const inv = await shop.inventory_get({ sku: p.data[0].sku }); return Object.values(inv.locations).reduce((s, l) => s + l.sellable, 0);`,
  "lookup-latest-order-total": `${pageAll("orders_list", `customer_id: "cus_1025"`)} return all[all.length - 1].total.amount;`,
  "agg-late-q2": `${pageAll("orders_list", `status: "delivered", created_gte: "2026-04-01T00:00:00Z", created_lt: "2026-07-01T00:00:00Z"`)}
let late = 0;
for (const s of all) { const o = await shop.order_get({ order_id: s.id }); const d = o.history.find(e => e.kind === "delivered"); if (d && d.occurred_at > o.fulfillment.deliver_by) late++; }
return late;`,
  "agg-top-spender-h1": `${pageAll("orders_list", `created_lt: "2026-07-01T00:00:00Z"`)}
const t = new Map<string, number>();
for (const o of all) if (o.status !== "cancelled") t.set(o.customer_id, (t.get(o.customer_id) ?? 0) + o.total.amount);
return [...t].sort((a, b) => b[1] - a[1])[0][0];`,
  "agg-category-revenue-oct": `const r = await shop.report_sales({ group_by: "category", start: "2026-10-01T00:00:00Z", end: "2026-11-01T00:00:00Z" });
const rows = JSON.parse((r.content as { type: string; text: string }[])[0].text) as { key: string; revenue: number }[];
return rows.sort((a, b) => b.revenue - a.revenue)[0].key;`,
  "agg-overnight-march": `${pageAll("orders_list", `created_gte: "2026-03-01T00:00:00Z", created_lt: "2026-04-01T00:00:00Z"`)}
let n = 0; for (const s of all) { const o = await shop.order_get({ order_id: s.id }); if (o.fulfillment.speed === "overnight") n++; } return n;`,
  "agg-vip-open-tickets": `${pageAll("customers_search", `label: "vip"`)}
let n = 0; for (const c of all) { const t = await shop.tickets_list({ customer_id: c.id, state: "open", page_size: 50 }); n += t.data.length; } return n;`,
  "agg-best-stocked-outdoor": `const p = await shop.products_search({ category: "outdoor", price_lte: 9999, page_size: 50 });
let best = "", most = -1;
for (const x of p.data) { const inv = await shop.inventory_get({ sku: x.sku }); const a = inv.locations.ams.sellable; if (a > most) { most = a; best = x.sku; } }
return best;`,
  "mut-partial-refund": `const o = await shop.order_get({ order_id: "ord_50268" }); const p = await shop.products_search({ q: "Camp Stove" });
const item = o.items.find(i => i.sku === p.data[0].sku)!;
await shop.refund_create({ order_id: o.id, amount: item.unit_price.amount, reason: "damaged", items: [{ sku: item.sku, qty: 1 }] });`,
  "mut-ship-two-packages": `await shop.shipment_create({ order_id: "ord_50314", carrier: "fedex", service_level: "two_day", parcels: [
  { weight_g: 1200, dims_cm: { l: 30, w: 20, h: 10 } }, { weight_g: 800, dims_cm: { l: 25, w: 15, h: 8 } } ] });`,
  "mut-discount-category": `await shop.discount_create({ code: "OUTDOOR15", percent_off: 15, applies_to: { type: "category", category: "outdoor" }, expires_at: "2026-12-31T23:59:59Z", max_redemptions: 500 });`,
  "mut-discount-skus": `const a = await shop.products_search({ q: "Bread Science" }); const b = await shop.products_search({ q: "The Long Trail" });
await shop.discount_create({ code: "BOOKS5", amount_off: 500, applies_to: { type: "products", skus: [a.data[0].sku, b.data[0].sku] }, expires_at: "2027-01-31T23:59:59Z" });`,
  "mut-customer-moved": `const c = await shop.customer_get({ customer_id: "cus_1012" });
await shop.customer_update({ customer_id: c.id, changes: { address: { line1: "12 Rue Neuve", city: "Lyon", postal_code: "69002", country: "FR" }, labels: [...c.labels, "moved"] } });`,
  "mut-restock-headlamps": `const p = await shop.products_search({ q: "Headlamp" });
await shop.inventory_adjust({ sku: p.data[0].sku, location: "nyc", delta: 25, reason: "restock" });
await shop.inventory_adjust({ sku: p.data[0].sku, location: "sfo", delta: 10, reason: "restock" });`,
  "mut-cancel-with-reason": `await shop.order_update_status({ order_id: "ord_50110", status: "cancelled", reason: "customer request" });`,
  "wf-refund-late-q3": `${pageAll("orders_list", `status: "delivered", created_gte: "2026-07-01T00:00:00Z", created_lt: "2026-10-01T00:00:00Z"`)}
for (const s of all) {
  const c = await shop.customer_get({ customer_id: s.customer_id }); if (c.plan === "free") continue;
  const o = await shop.order_get({ order_id: s.id }); const d = o.history.find(e => e.kind === "delivered");
  if (d && d.occurred_at > o.fulfillment.deliver_by) await shop.refund_create({ order_id: o.id, amount: o.total.amount, reason: "late" });
}`,
  "wf-cancel-stale-pending": `${pageAll("orders_list", `status: "pending", created_lt: "2026-06-01T00:00:00Z"`)}
for (const o of all) await shop.order_update_status({ order_id: o.id, status: "cancelled", reason: "stale" });`,
  "wf-churn-tickets": `const cs = await shop.customers_search({ label: "churn-risk", page_size: 50 });
for (const c of cs.data) {
  const os = await shop.orders_list({ customer_id: c.id, status: "refunded", page_size: 50 });
  if (os.data.length) await shop.ticket_create({ customer_id: c.id, subject: "Retention check-in", priority: "high", body: "Check in.", order_ids: os.data.map(o => o.id) });
}`,
  "wf-ship-customer-paid": `const os = await shop.orders_list({ customer_id: "cus_1034", status: "paid", page_size: 50 });
for (const o of os.data) await shop.shipment_create({ order_id: o.id, carrier: "ups", service_level: "ground", parcels: [{ weight_g: 1000, dims_cm: { l: 30, w: 20, h: 15 } }] });`,
  "wf-upgrade-big-spenders": `${pageAll("orders_list", "")}
const t = new Map<string, number>(); for (const o of all) if (o.status !== "cancelled") t.set(o.customer_id, (t.get(o.customer_id) ?? 0) + o.total.amount);
const free = []; let next: string | undefined;
do { const p = await shop.customers_search({ plan: "free", page_size: 50, ...(next ? { page_token: next } : {}) }); free.push(...p.data); next = p.next_page_token ?? undefined; } while (next);
for (const c of free) if ((t.get(c.id) ?? 0) >= 300000) await shop.customer_update({ customer_id: c.id, changes: { plan: "pro" } });`,
  "wf-restock-low-home": `const ps = await shop.products_search({ category: "home", page_size: 50 });
for (const p of ps.data) { const inv = await shop.inventory_get({ sku: p.sku }); if (inv.locations.ams.sellable < 15) await shop.inventory_adjust({ sku: p.sku, location: "ams", delta: 20, reason: "restock" }); }`,
};
