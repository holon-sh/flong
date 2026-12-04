// The "unfamiliar API" suite: the same shop, data and handlers, published the
// way many real APIs look rather than the way a model would guess. snake_case
// fields, money as {amount, currency} objects in minor units,
// {data, has_more, next_page_token} pages, stock keyed by location, renamed
// concepts (tier → plan, tags → labels, lines → items, quantity → qty), and
// one-line descriptions. Each tool maps its arguments to the standard tool's
// and the standard tool's result back, so tasks, oracles' expected states and
// answers carry over unchanged.

import { TOOLS, type ToolDef } from "./shop.mts";
import type { Db } from "./data.mts";

type Schema = Record<string, unknown>;
const str = { type: "string" };
const int = { type: "integer" };
const plan = { type: "string", enum: ["free", "pro", "enterprise"], description: "The customer's tier." };
const orderStatus = { type: "string", enum: ["pending", "paid", "shipped", "delivered", "cancelled", "refunded"] };
const category = { type: "string", enum: ["apparel", "electronics", "home", "outdoor", "books"] };
const location = { type: "string", enum: ["ams", "nyc", "sfo"], description: "Warehouse." };
const ts = { type: "string", format: "date-time" };
const money = { type: "object", required: ["amount", "currency"], properties: { amount: { type: "integer", description: "Minor units (cents)." }, currency: { type: "string", enum: ["usd", "eur"] } } };
const address = { type: "object", additionalProperties: false, required: ["line1", "city", "postal_code", "country"], properties: { line1: str, city: str, postal_code: str, country: { type: "string", description: "ISO 3166-1 alpha-2." } } };
const paging = { page_size: { type: "integer", minimum: 1, maximum: 50, description: "Default 20." }, page_token: str };
const list = (item: Schema) => ({ type: "object", required: ["data", "has_more", "next_page_token"], properties: { data: { type: "array", items: item }, has_more: { type: "boolean" }, next_page_token: { anyOf: [str, { type: "null" }] } } });

const base = (name: string) => TOOLS.find(t => t.name === name)!;
const money$ = (cents: number, cur = "USD") => ({ amount: cents, currency: cur.toLowerCase() });
const addrIn = (a: any) => a && { line1: a.line1, city: a.city, postalCode: a.postal_code, country: a.country };
const addrOut = (a: any) => ({ line1: a.line1, city: a.city, postal_code: a.postalCode, country: a.country });
const pageIn = (a: any) => ({ ...(a.page_size !== undefined ? { limit: a.page_size } : {}), ...(a.page_token !== undefined ? { cursor: a.page_token } : {}) });
const pageOut = <T,>(data: T[], next: string | null) => ({ data, has_more: next !== null, next_page_token: next });
const drop = (o: Record<string, unknown>) => Object.fromEntries(Object.entries(o).filter(([, v]) => v !== undefined));
const customerOut = (c: any) => ({ id: c.id, display_name: c.name, email: c.email, plan: c.tier, country: c.country, created_at: c.createdAt });

interface HardTool { def: Omit<ToolDef, "handler">; mapIn: (a: any) => any; mapOut: (o: any, db: Db) => any; base: string }

const HARD: HardTool[] = [
  { base: "customers_search", def: { name: "customers_search", description: "Search customers.", annotations: { readOnlyHint: true },
      inputSchema: { type: "object", additionalProperties: false, properties: { q: { type: "string", description: "Matches name or email." }, plan, country: str, label: str, ...paging } },
      outputSchema: list({ type: "object", required: ["id", "display_name", "email", "plan", "country", "created_at"], properties: { id: str, display_name: str, email: str, plan, country: str, created_at: str } }) },
    mapIn: a => drop({ query: a.q, tier: a.plan, country: a.country, tag: a.label, ...pageIn(a) }),
    mapOut: o => pageOut(o.customers.map(customerOut), o.nextCursor) },
  { base: "customer_get", def: { name: "customer_get", description: "Get a customer.", annotations: { readOnlyHint: true },
      inputSchema: { type: "object", additionalProperties: false, required: ["customer_id"], properties: { customer_id: str } },
      outputSchema: { type: "object", required: ["id", "display_name", "email", "plan", "country", "created_at", "labels", "address"], properties: { id: str, display_name: str, email: str, plan, country: str, created_at: str, labels: { type: "array", items: str }, address } } },
    mapIn: a => ({ customerId: a.customer_id }),
    mapOut: c => ({ ...customerOut(c), labels: c.tags, address: addrOut(c.address) }) },
  { base: "customer_update", def: { name: "customer_update", description: "Update a customer. labels replaces the whole list.",
      inputSchema: { type: "object", additionalProperties: false, required: ["customer_id", "changes"], properties: { customer_id: str,
        changes: { type: "object", additionalProperties: false, minProperties: 1, properties: { plan, labels: { type: "array", items: str }, address } } } },
      outputSchema: { type: "object", required: ["id", "plan", "labels"], properties: { id: str, plan, labels: { type: "array", items: str } } } },
    mapIn: a => ({ customerId: a.customer_id, patch: drop({ tier: a.changes.plan, tags: a.changes.labels, address: addrIn(a.changes.address) }) }),
    mapOut: o => ({ id: o.id, plan: o.tier, labels: o.tags }) },
  { base: "orders_list", def: { name: "orders_list", description: "List orders, oldest first.", annotations: { readOnlyHint: true },
      inputSchema: { type: "object", additionalProperties: false, properties: { customer_id: str, status: orderStatus, created_gte: ts, created_lt: ts, ...paging } },
      outputSchema: list({ type: "object", required: ["id", "customer_id", "status", "total", "created_at"], properties: { id: str, customer_id: str, status: orderStatus, total: money, created_at: str } }) },
    mapIn: a => drop({ customerId: a.customer_id, status: a.status, placedAfter: a.created_gte, placedBefore: a.created_lt, ...pageIn(a) }),
    mapOut: o => pageOut(o.orders.map((x: any) => ({ id: x.id, customer_id: x.customerId, status: x.status, total: money$(x.totalCents, x.currency), created_at: x.placedAt })), o.nextCursor) },
  { base: "order_get", def: { name: "order_get", description: "Get an order.", annotations: { readOnlyHint: true },
      inputSchema: { type: "object", additionalProperties: false, required: ["order_id"], properties: { order_id: str } },
      outputSchema: { type: "object", required: ["id", "customer_id", "status", "total", "created_at", "items", "fulfillment", "history"], properties: {
        id: str, customer_id: str, status: orderStatus, total: money, created_at: str,
        items: { type: "array", items: { type: "object", required: ["sku", "qty", "unit_price"], properties: { sku: str, qty: int, unit_price: money } } },
        fulfillment: { type: "object", required: ["speed", "ship_to", "deliver_by"], properties: { speed: { type: "string", enum: ["standard", "express", "overnight"], description: "Shipping method." }, ship_to: address, deliver_by: { type: "string", description: "Promised delivery deadline." } } },
        history: { type: "array", items: { type: "object", required: ["kind", "occurred_at"], properties: { kind: str, occurred_at: str, note: str } } },
      } } },
    mapIn: a => ({ orderId: a.order_id }),
    mapOut: o => ({ id: o.id, customer_id: o.customerId, status: o.status, total: money$(o.totalCents, o.currency), created_at: o.placedAt,
      items: o.lines.map((l: any) => ({ sku: l.sku, qty: l.quantity, unit_price: money$(l.unitPriceCents, o.currency) })),
      fulfillment: { speed: o.shipping.method, ship_to: addrOut(o.shipping.address), deliver_by: o.shipping.promisedBy },
      history: o.events.map((e: any) => drop({ kind: e.type, occurred_at: e.at, note: e.note })) }) },
  { base: "order_update_status", def: { name: "order_update_status", description: "Change an order's status (pending→paid|cancelled, paid→shipped|cancelled, shipped→delivered).",
      inputSchema: { type: "object", additionalProperties: false, required: ["order_id", "status"], properties: { order_id: str, status: { type: "string", enum: ["paid", "shipped", "delivered", "cancelled"] }, reason: { type: "string", maxLength: 200 } } },
      outputSchema: { type: "object", required: ["id", "status"], properties: { id: str, status: orderStatus } } },
    mapIn: a => drop({ orderId: a.order_id, status: a.status, reason: a.reason }),
    mapOut: o => o },
  { base: "refund_create", def: { name: "refund_create", description: "Refund a delivered order, fully or partly.",
      inputSchema: { type: "object", additionalProperties: false, required: ["order_id", "amount", "reason"], properties: { order_id: str,
        amount: { type: "integer", minimum: 1, description: "Minor units (cents)." }, reason: { type: "string", enum: ["damaged", "late", "wrong_item", "customer_request"] },
        items: { type: "array", items: { type: "object", additionalProperties: false, required: ["sku", "qty"], properties: { sku: str, qty: { type: "integer", minimum: 1 } } } } } },
      outputSchema: { type: "object", required: ["id", "order_id", "amount", "remaining"], properties: { id: str, order_id: str, amount: int, remaining: int } } },
    mapIn: a => drop({ orderId: a.order_id, amountCents: a.amount, reason: a.reason, lines: a.items?.map((i: any) => ({ sku: i.sku, quantity: i.qty })) }),
    mapOut: o => ({ id: o.refundId, order_id: o.orderId, amount: o.amountCents, remaining: o.remainingCents }) },
  { base: "products_search", def: { name: "products_search", description: "Search the catalog.", annotations: { readOnlyHint: true },
      inputSchema: { type: "object", additionalProperties: false, properties: { q: str, category, price_gte: { type: "integer", description: "Minor units." }, price_lte: { type: "integer", description: "Minor units." }, ...paging } },
      outputSchema: list({ type: "object", required: ["sku", "title", "category", "price"], properties: { sku: str, title: str, category, price: money } }) },
    mapIn: a => drop({ query: a.q, category: a.category, minPriceCents: a.price_gte, maxPriceCents: a.price_lte, ...pageIn(a) }),
    mapOut: o => pageOut(o.products.map((p: any) => ({ sku: p.sku, title: p.name, category: p.category, price: money$(p.priceCents) })), o.nextCursor) },
  { base: "inventory_get", def: { name: "inventory_get", description: "Stock for one SKU by location.", annotations: { readOnlyHint: true },
      inputSchema: { type: "object", additionalProperties: false, required: ["sku"], properties: { sku: str } },
      outputSchema: { type: "object", required: ["sku", "locations"], properties: { sku: str, locations: { type: "object", additionalProperties: { type: "object",
        required: ["on_hand", "allocated", "sellable"], properties: { on_hand: int, allocated: { type: "integer", description: "Reserved for open orders." }, sellable: { type: "integer", description: "on_hand - allocated." } } } } } } },
    mapIn: a => ({ sku: a.sku }),
    mapOut: o => ({ sku: o.sku, locations: Object.fromEntries(o.levels.map((l: any) => [l.warehouse, { on_hand: l.onHand, allocated: l.reserved, sellable: l.available }])) }) },
  { base: "inventory_adjust", def: { name: "inventory_adjust", description: "Change on-hand stock at one location.",
      inputSchema: { type: "object", additionalProperties: false, required: ["sku", "location", "delta", "reason"], properties: { sku: str, location, delta: { type: "integer", not: { const: 0 } }, reason: { type: "string", enum: ["restock", "damaged", "count_correction", "transfer"] } } },
      outputSchema: { type: "object", required: ["sku", "location", "on_hand"], properties: { sku: str, location, on_hand: int } } },
    mapIn: a => ({ sku: a.sku, warehouse: a.location, delta: a.delta, reason: a.reason }),
    mapOut: o => ({ sku: o.sku, location: o.warehouse, on_hand: o.onHand }) },
  { base: "shipment_create", def: { name: "shipment_create", description: "Ship a paid order.",
      inputSchema: { type: "object", additionalProperties: false, required: ["order_id", "carrier", "service_level", "parcels"], properties: { order_id: str,
        carrier: { type: "string", enum: ["ups", "fedex", "dhl", "usps"] }, service_level: { type: "string", enum: ["ground", "two_day", "overnight"] },
        parcels: { type: "array", minItems: 1, items: { type: "object", additionalProperties: false, required: ["weight_g", "dims_cm"], properties: { weight_g: { type: "integer", minimum: 1 },
          dims_cm: { type: "object", additionalProperties: false, required: ["l", "w", "h"], properties: { l: { type: "number" }, w: { type: "number" }, h: { type: "number" } } } } } } } },
      outputSchema: { type: "object", required: ["id", "tracking_number"], properties: { id: str, tracking_number: str } } },
    mapIn: a => ({ orderId: a.order_id, carrier: a.carrier, service: a.service_level, packages: a.parcels.map((p: any) => ({ weightGrams: p.weight_g, dimensionsCm: { length: p.dims_cm.l, width: p.dims_cm.w, height: p.dims_cm.h } })) }),
    mapOut: o => ({ id: o.shipmentId, tracking_number: o.trackingNumber }) },
  { base: "tickets_list", def: { name: "tickets_list", description: "List support tickets.", annotations: { readOnlyHint: true },
      inputSchema: { type: "object", additionalProperties: false, properties: { customer_id: str, state: { type: "string", enum: ["open", "closed"] }, ...paging } },
      outputSchema: list({ type: "object", required: ["id", "customer_id", "subject", "priority", "state"], properties: { id: str, customer_id: str, subject: str, priority: str, state: str, order_ids: { type: "array", items: str } } }) },
    mapIn: a => drop({ customerId: a.customer_id, status: a.state, ...pageIn(a) }),
    mapOut: o => pageOut(o.tickets.map((t: any) => ({ id: t.id, customer_id: t.customerId, subject: t.subject, priority: t.priority, state: t.status, order_ids: t.relatedOrderIds })), o.nextCursor) },
  { base: "ticket_create", def: { name: "ticket_create", description: "Open a support ticket.",
      inputSchema: { type: "object", additionalProperties: false, required: ["customer_id", "subject", "priority", "body"], properties: { customer_id: str, subject: { type: "string", maxLength: 120 },
        priority: { type: "string", enum: ["low", "normal", "high", "urgent"] }, body: str, order_ids: { type: "array", items: str } } },
      outputSchema: { type: "object", required: ["id"], properties: { id: str } } },
    mapIn: a => drop({ customerId: a.customer_id, subject: a.subject, priority: a.priority, body: a.body, relatedOrderIds: a.order_ids }),
    mapOut: o => ({ id: o.ticketId }) },
  { base: "discount_create", def: { name: "discount_create", description: "Create a discount code. Exactly one of percent_off or amount_off.",
      inputSchema: { type: "object", additionalProperties: false, required: ["code", "applies_to", "expires_at"], properties: {
        code: { type: "string", pattern: "^[A-Z0-9]{4,16}$" }, percent_off: { type: "number", exclusiveMinimum: 0, maximum: 100 }, amount_off: { type: "integer", minimum: 1, description: "Minor units." },
        applies_to: { oneOf: [
          { type: "object", additionalProperties: false, required: ["type"], properties: { type: { const: "all" } } },
          { type: "object", additionalProperties: false, required: ["type", "category"], properties: { type: { const: "category" }, category } },
          { type: "object", additionalProperties: false, required: ["type", "skus"], properties: { type: { const: "products" }, skus: { type: "array", minItems: 1, items: str } } },
        ] },
        expires_at: ts, max_redemptions: { type: "integer", minimum: 1 } } },
      outputSchema: { type: "object", required: ["code"], properties: { code: str } } },
    mapIn: a => drop({ code: a.code, percentOff: a.percent_off, amountOffCents: a.amount_off, expiresAt: a.expires_at, maxRedemptions: a.max_redemptions,
      appliesTo: a.applies_to.type === "all" ? { kind: "all" } : a.applies_to.type === "category" ? { kind: "category", category: a.applies_to.category } : { kind: "skus", skus: a.applies_to.skus } }),
    mapOut: o => o },
  { base: "report_sales", def: { name: "report_sales", description: "Revenue over orders created in [start, end), excluding cancelled. Returns JSON text rows {key, orders, revenue}; revenue in minor units, EUR counted as USD.", annotations: { readOnlyHint: true },
      inputSchema: { type: "object", additionalProperties: false, required: ["group_by", "start", "end"], properties: { group_by: { type: "string", enum: ["month", "country", "category"] }, start: ts, end: ts } } },
    mapIn: a => ({ groupBy: a.group_by, from: a.start, to: a.end }),
    mapOut: o => ({ text: JSON.stringify(JSON.parse(o.text).map((r: any) => ({ key: r.key, orders: r.orders, revenue: r.revenueCents }))) }) },
];

export const HARD_TOOLS: ToolDef[] = HARD.map(h => ({
  ...h.def,
  handler: (db: Db, args: any) => h.mapOut(base(h.base).handler(db, h.mapIn(args)), db),
}));
