// The shop's MCP tools: JSON Schemas (input and output), handlers over the
// in-memory Db, strict argument validation, and a log of every call so the
// harness can count calls that reached the server with bad arguments.

import { Ajv } from "ajv";
import addFormats from "ajv-formats";
import { type Db, type Order, orderTotal, deliveredAt } from "./data.mts";

type Schema = Record<string, unknown>;
export interface ToolDef {
  name: string; description: string; inputSchema: Schema; outputSchema?: Schema;
  annotations?: { readOnlyHint?: boolean };
  handler: (db: Db, args: any) => unknown;
}

export class ToolFailure extends Error {}

const str = { type: "string" };
const int = { type: "integer" };
const tier = { type: "string", enum: ["free", "pro", "enterprise"] };
const orderStatus = { type: "string", enum: ["pending", "paid", "shipped", "delivered", "cancelled", "refunded"] };
const category = { type: "string", enum: ["apparel", "electronics", "home", "outdoor", "books"] };
const warehouse = { type: "string", enum: ["ams", "nyc", "sfo"] };
const dateTime = { type: "string", format: "date-time", description: "ISO 8601 timestamp, e.g. 2026-03-01T00:00:00Z" };
const address = { type: "object", additionalProperties: false, required: ["line1", "city", "postalCode", "country"],
  properties: { line1: str, city: str, postalCode: str, country: { type: "string", description: "ISO 3166-1 alpha-2" } } };
const customerSummary = { type: "object", required: ["id", "name", "email", "tier", "country", "createdAt"],
  properties: { id: str, name: str, email: str, tier, country: str, createdAt: str } };
const orderSummary = { type: "object", required: ["id", "customerId", "status", "totalCents", "currency", "placedAt"],
  properties: { id: str, customerId: str, status: orderStatus, totalCents: int, currency: { type: "string", enum: ["USD", "EUR"] }, placedAt: str } };
const page = { limit: { type: "integer", minimum: 1, maximum: 50, description: "Page size, default 20, at most 50." },
  cursor: { type: "string", description: "Opaque cursor from a previous page's nextCursor." } };
const nextCursor = { anyOf: [{ type: "string" }, { type: "null" }], description: "Pass as cursor to get the next page; null on the last page." };

function paginate<T>(items: T[], args: { limit?: number; cursor?: string }) {
  const start = args.cursor === undefined ? 0 : Number.parseInt(Buffer.from(args.cursor, "base64url").toString(), 10);
  if (!Number.isFinite(start) || start < 0) throw new ToolFailure("invalid cursor");
  const limit = args.limit ?? 20;
  const slice = items.slice(start, start + limit);
  const next = start + limit < items.length ? Buffer.from(String(start + limit)).toString("base64url") : null;
  return { slice, nextCursor: next };
}

const findCustomer = (db: Db, id: string) => { const c = db.customers.find(c => c.id === id); if (!c) throw new ToolFailure(`no customer ${id}`); return c; };
const findOrder = (db: Db, id: string) => { const o = db.orders.find(o => o.id === id); if (!o) throw new ToolFailure(`no order ${id}`); return o; };
const summarize = (o: Order) => ({ id: o.id, customerId: o.customerId, status: o.status, totalCents: orderTotal(o), currency: o.currency, placedAt: o.placedAt });
const NOW = "2026-12-01T00:00:00Z";
const TRANSITIONS: Record<string, string[]> = {
  pending: ["paid", "cancelled"], paid: ["shipped", "cancelled"], shipped: ["delivered"], delivered: ["refunded"], cancelled: [], refunded: [],
};

export const TOOLS: ToolDef[] = [
  {
    name: "customers_search",
    description: "Search customers by name or email substring, optionally filtered by tier, country or tag. Results are sorted by id.",
    annotations: { readOnlyHint: true },
    inputSchema: { type: "object", additionalProperties: false, properties: { query: str, tier, country: { type: "string", description: "ISO 3166-1 alpha-2" }, tag: str, ...page } },
    outputSchema: { type: "object", required: ["customers", "nextCursor"], properties: { customers: { type: "array", items: customerSummary }, nextCursor } },
    handler: (db, a) => {
      const q = a.query?.toLowerCase();
      const hits = db.customers.filter(c => (!q || c.name.toLowerCase().includes(q) || c.email.includes(q)) && (!a.tier || c.tier === a.tier) && (!a.country || c.country === a.country) && (!a.tag || c.tags.includes(a.tag)));
      const { slice, nextCursor } = paginate(hits, a);
      return { customers: slice.map(({ id, name, email, tier, country, createdAt }) => ({ id, name, email, tier, country, createdAt })), nextCursor };
    },
  },
  {
    name: "customer_get",
    description: "Read one customer, including address and tags.",
    annotations: { readOnlyHint: true },
    inputSchema: { type: "object", additionalProperties: false, required: ["customerId"], properties: { customerId: str } },
    outputSchema: { type: "object", required: ["id", "name", "email", "tier", "country", "createdAt", "tags", "address"],
      properties: { ...customerSummary.properties, tags: { type: "array", items: str }, address } },
    handler: (db, a) => structuredClone(findCustomer(db, a.customerId)),
  },
  {
    name: "customer_update",
    description: "Update a customer's tier, tags or address. Only the fields in patch change; tags replaces the whole list.",
    inputSchema: { type: "object", additionalProperties: false, required: ["customerId", "patch"], properties: {
      customerId: str,
      patch: { type: "object", additionalProperties: false, minProperties: 1, properties: { tier, tags: { type: "array", items: str }, address } },
    } },
    outputSchema: { type: "object", required: ["id", "tier", "tags"], properties: { id: str, tier, tags: { type: "array", items: str } } },
    handler: (db, a) => {
      const c = findCustomer(db, a.customerId);
      if (a.patch.tier) c.tier = a.patch.tier;
      if (a.patch.tags) c.tags = [...a.patch.tags];
      if (a.patch.address) c.address = { ...a.patch.address };
      return { id: c.id, tier: c.tier, tags: c.tags };
    },
  },
  {
    name: "orders_list",
    description: "List orders, oldest first, filtered by customer, status and placement time.",
    annotations: { readOnlyHint: true },
    inputSchema: { type: "object", additionalProperties: false, properties: {
      customerId: str, status: orderStatus, placedAfter: dateTime, placedBefore: dateTime, ...page } },
    outputSchema: { type: "object", required: ["orders", "nextCursor"], properties: { orders: { type: "array", items: orderSummary }, nextCursor } },
    handler: (db, a) => {
      const hits = db.orders.filter(o => (!a.customerId || o.customerId === a.customerId) && (!a.status || o.status === a.status)
        && (!a.placedAfter || o.placedAt >= new Date(a.placedAfter).toISOString().replace(/\.\d{3}Z$/, "Z"))
        && (!a.placedBefore || o.placedAt < new Date(a.placedBefore).toISOString().replace(/\.\d{3}Z$/, "Z")));
      const { slice, nextCursor } = paginate(hits, a);
      return { orders: slice.map(summarize), nextCursor };
    },
  },
  {
    name: "order_get",
    description: "Read one order with its lines, shipping details and event history. shipping.promisedBy is the delivery deadline; an order is late if its 'delivered' event is after it.",
    annotations: { readOnlyHint: true },
    inputSchema: { type: "object", additionalProperties: false, required: ["orderId"], properties: { orderId: str } },
    outputSchema: { type: "object", required: ["id", "customerId", "status", "currency", "placedAt", "totalCents", "lines", "shipping", "events"], properties: {
      ...orderSummary.properties,
      lines: { type: "array", items: { type: "object", required: ["sku", "quantity", "unitPriceCents"], properties: { sku: str, quantity: int, unitPriceCents: int } } },
      shipping: { type: "object", required: ["method", "address", "promisedBy"], properties: { method: { type: "string", enum: ["standard", "express", "overnight"] }, address, promisedBy: str } },
      events: { type: "array", items: { type: "object", required: ["at", "type"], properties: { at: str, type: str, note: str } } },
    } },
    handler: (db, a) => { const o = findOrder(db, a.orderId); return { ...structuredClone(o), totalCents: orderTotal(o) }; },
  },
  {
    name: "order_update_status",
    description: "Move an order to a new status. Allowed: pending→paid|cancelled, paid→shipped|cancelled, shipped→delivered. Use refund_create for refunds.",
    inputSchema: { type: "object", additionalProperties: false, required: ["orderId", "status"], properties: {
      orderId: str, status: { type: "string", enum: ["paid", "shipped", "delivered", "cancelled"] }, reason: { type: "string", maxLength: 200 } } },
    outputSchema: { type: "object", required: ["id", "status"], properties: { id: str, status: orderStatus } },
    handler: (db, a) => {
      const o = findOrder(db, a.orderId);
      if (!TRANSITIONS[o.status].includes(a.status)) throw new ToolFailure(`cannot move ${o.id} from ${o.status} to ${a.status}`);
      o.status = a.status; o.events.push({ at: NOW, type: a.status, ...(a.reason ? { note: a.reason } : {}) });
      return { id: o.id, status: o.status };
    },
  },
  {
    name: "refund_create",
    description: "Refund a delivered order, in whole or in part. amountCents may not exceed the order total minus earlier refunds. A refund of the full remaining total sets the order's status to refunded.",
    inputSchema: { type: "object", additionalProperties: false, required: ["orderId", "amountCents", "reason"], properties: {
      orderId: str,
      amountCents: { type: "integer", minimum: 1, description: "Amount in the order's currency, in cents." },
      reason: { type: "string", enum: ["damaged", "late", "wrong_item", "customer_request"] },
      lines: { type: "array", description: "The lines being refunded, if a partial refund is for specific items.",
        items: { type: "object", additionalProperties: false, required: ["sku", "quantity"], properties: { sku: str, quantity: { type: "integer", minimum: 1 } } } },
    } },
    outputSchema: { type: "object", required: ["refundId", "orderId", "amountCents", "remainingCents"], properties: { refundId: str, orderId: str, amountCents: int, remainingCents: int } },
    handler: (db, a) => {
      const o = findOrder(db, a.orderId);
      if (o.status !== "delivered") throw new ToolFailure(`order ${o.id} is ${o.status}; only delivered orders can be refunded`);
      const prior = db.refunds.filter(r => r.orderId === o.id).reduce((s, r) => s + r.amountCents, 0);
      const remaining = orderTotal(o) - prior;
      if (a.amountCents > remaining) throw new ToolFailure(`amountCents ${a.amountCents} exceeds refundable ${remaining}`);
      for (const l of a.lines ?? []) {
        const line = o.lines.find(x => x.sku === l.sku);
        if (!line || l.quantity > line.quantity) throw new ToolFailure(`order ${o.id} has no line ${l.sku} x${l.quantity}`);
      }
      const refund = { id: `ref_${db.refunds.length + 1}`, orderId: o.id, amountCents: a.amountCents, reason: a.reason, lines: a.lines ?? [], createdAt: NOW };
      db.refunds.push(refund);
      if (remaining - a.amountCents === 0) { o.status = "refunded"; o.events.push({ at: NOW, type: "refunded" }); }
      return { refundId: refund.id, orderId: o.id, amountCents: a.amountCents, remainingCents: remaining - a.amountCents };
    },
  },
  {
    name: "products_search",
    description: "Search the catalog by name substring, category and price range (inclusive, in cents).",
    annotations: { readOnlyHint: true },
    inputSchema: { type: "object", additionalProperties: false, properties: { query: str, category, minPriceCents: int, maxPriceCents: int, ...page } },
    outputSchema: { type: "object", required: ["products", "nextCursor"], properties: {
      products: { type: "array", items: { type: "object", required: ["sku", "name", "category", "priceCents"], properties: { sku: str, name: str, category, priceCents: int } } }, nextCursor } },
    handler: (db, a) => {
      const q = a.query?.toLowerCase();
      const hits = db.products.filter(p => (!q || p.name.toLowerCase().includes(q)) && (!a.category || p.category === a.category)
        && (a.minPriceCents === undefined || p.priceCents >= a.minPriceCents) && (a.maxPriceCents === undefined || p.priceCents <= a.maxPriceCents));
      const { slice, nextCursor } = paginate(hits, a);
      return { products: structuredClone(slice), nextCursor };
    },
  },
  {
    name: "inventory_get",
    description: "Stock levels for one SKU in every warehouse. available = onHand - reserved.",
    annotations: { readOnlyHint: true },
    inputSchema: { type: "object", additionalProperties: false, required: ["sku"], properties: { sku: str } },
    outputSchema: { type: "object", required: ["sku", "levels"], properties: { sku: str, levels: { type: "array", items: {
      type: "object", required: ["warehouse", "onHand", "reserved", "available"], properties: { warehouse, onHand: int, reserved: int, available: int } } } } },
    handler: (db, a) => {
      if (!db.products.some(p => p.sku === a.sku)) throw new ToolFailure(`no sku ${a.sku}`);
      return { sku: a.sku, levels: db.stock.filter(s => s.sku === a.sku).map(s => ({ warehouse: s.warehouse, onHand: s.onHand, reserved: s.reserved, available: s.onHand - s.reserved })) };
    },
  },
  {
    name: "inventory_adjust",
    description: "Add (positive delta) or remove (negative delta) units of a SKU in one warehouse. onHand may not go below reserved.",
    inputSchema: { type: "object", additionalProperties: false, required: ["sku", "warehouse", "delta", "reason"], properties: {
      sku: str, warehouse, delta: { type: "integer", not: { const: 0 } }, reason: { type: "string", enum: ["restock", "damaged", "count_correction", "transfer"] } } },
    outputSchema: { type: "object", required: ["sku", "warehouse", "onHand"], properties: { sku: str, warehouse, onHand: int } },
    handler: (db, a) => {
      const s = db.stock.find(s => s.sku === a.sku && s.warehouse === a.warehouse);
      if (!s) throw new ToolFailure(`no sku ${a.sku}`);
      if (s.onHand + a.delta < s.reserved) throw new ToolFailure(`onHand would drop below reserved (${s.reserved})`);
      s.onHand += a.delta; db.adjustments.push({ sku: a.sku, warehouse: a.warehouse, delta: a.delta, reason: a.reason });
      return { sku: s.sku, warehouse: s.warehouse, onHand: s.onHand };
    },
  },
  {
    name: "shipment_create",
    description: "Create a shipment for a paid order and move it to shipped. Every package needs a weight and dimensions.",
    inputSchema: { type: "object", additionalProperties: false, required: ["orderId", "carrier", "service", "packages"], properties: {
      orderId: str,
      carrier: { type: "string", enum: ["ups", "fedex", "dhl", "usps"] },
      service: { type: "string", enum: ["ground", "two_day", "overnight"] },
      packages: { type: "array", minItems: 1, items: { type: "object", additionalProperties: false, required: ["weightGrams", "dimensionsCm"], properties: {
        weightGrams: { type: "integer", minimum: 1 },
        dimensionsCm: { type: "object", additionalProperties: false, required: ["length", "width", "height"], properties: { length: { type: "number" }, width: { type: "number" }, height: { type: "number" } } },
      } } },
    } },
    outputSchema: { type: "object", required: ["shipmentId", "trackingNumber"], properties: { shipmentId: str, trackingNumber: str } },
    handler: (db, a) => {
      const o = findOrder(db, a.orderId);
      if (o.status !== "paid") throw new ToolFailure(`order ${o.id} is ${o.status}; only paid orders can ship`);
      const s = { id: `shp_${db.shipments.length + 1}`, orderId: o.id, carrier: a.carrier, service: a.service, trackingNumber: `${a.carrier.toUpperCase()}${100000 + db.shipments.length}`, packages: structuredClone(a.packages) };
      db.shipments.push(s); o.status = "shipped"; o.events.push({ at: NOW, type: "shipped" });
      return { shipmentId: s.id, trackingNumber: s.trackingNumber };
    },
  },
  {
    name: "tickets_list",
    description: "List support tickets, filtered by customer and status.",
    annotations: { readOnlyHint: true },
    inputSchema: { type: "object", additionalProperties: false, properties: { customerId: str, status: { type: "string", enum: ["open", "closed"] }, ...page } },
    outputSchema: { type: "object", required: ["tickets", "nextCursor"], properties: { tickets: { type: "array", items: { type: "object",
      required: ["id", "customerId", "subject", "priority", "status"], properties: { id: str, customerId: str, subject: str, priority: str, status: str, relatedOrderIds: { type: "array", items: str } } } }, nextCursor } },
    handler: (db, a) => {
      const { slice, nextCursor } = paginate(db.tickets.filter(t => (!a.customerId || t.customerId === a.customerId) && (!a.status || t.status === a.status)), a);
      return { tickets: slice.map(({ id, customerId, subject, priority, status, relatedOrderIds }) => ({ id, customerId, subject, priority, status, relatedOrderIds })), nextCursor };
    },
  },
  {
    name: "ticket_create",
    description: "Open a support ticket for a customer.",
    inputSchema: { type: "object", additionalProperties: false, required: ["customerId", "subject", "priority", "body"], properties: {
      customerId: str, subject: { type: "string", maxLength: 120 }, priority: { type: "string", enum: ["low", "normal", "high", "urgent"] }, body: str,
      relatedOrderIds: { type: "array", items: str } } },
    outputSchema: { type: "object", required: ["ticketId"], properties: { ticketId: str } },
    handler: (db, a) => {
      findCustomer(db, a.customerId);
      for (const id of a.relatedOrderIds ?? []) findOrder(db, id);
      const t = { id: `tkt_${701 + db.tickets.length}`, customerId: a.customerId, subject: a.subject, priority: a.priority, body: a.body, relatedOrderIds: a.relatedOrderIds ?? [], status: "open" as const, createdAt: NOW };
      db.tickets.push(t);
      return { ticketId: t.id };
    },
  },
  {
    name: "discount_create",
    description: "Create a discount code. Give exactly one of percentOff or amountOffCents. appliesTo scopes it to everything, one category, or a list of SKUs.",
    inputSchema: { type: "object", additionalProperties: false, required: ["code", "appliesTo", "expiresAt"], properties: {
      code: { type: "string", pattern: "^[A-Z0-9]{4,16}$" },
      percentOff: { type: "number", exclusiveMinimum: 0, maximum: 100 },
      amountOffCents: { type: "integer", minimum: 1 },
      appliesTo: { oneOf: [
        { type: "object", additionalProperties: false, required: ["kind"], properties: { kind: { const: "all" } } },
        { type: "object", additionalProperties: false, required: ["kind", "category"], properties: { kind: { const: "category" }, category } },
        { type: "object", additionalProperties: false, required: ["kind", "skus"], properties: { kind: { const: "skus" }, skus: { type: "array", minItems: 1, items: str } } },
      ] },
      expiresAt: dateTime,
      maxRedemptions: { type: "integer", minimum: 1 },
    } },
    outputSchema: { type: "object", required: ["code"], properties: { code: str } },
    handler: (db, a) => {
      if ((a.percentOff === undefined) === (a.amountOffCents === undefined)) throw new ToolFailure("give exactly one of percentOff or amountOffCents");
      if (db.discounts.some(d => d.code === a.code)) throw new ToolFailure(`code ${a.code} exists`);
      if (a.appliesTo.kind === "skus") for (const s of a.appliesTo.skus) if (!db.products.some(p => p.sku === s)) throw new ToolFailure(`no sku ${s}`);
      db.discounts.push(structuredClone(a));
      return { code: a.code };
    },
  },
  {
    name: "report_sales",
    description: "Revenue report over orders placed in [from, to), excluding cancelled orders. Returns JSON text: an array of {key, orders, revenueCents} rows. Amounts mix currencies; treat 1 EUR = 1 USD.",
    annotations: { readOnlyHint: true },
    inputSchema: { type: "object", additionalProperties: false, required: ["groupBy", "from", "to"], properties: {
      groupBy: { type: "string", enum: ["month", "country", "category"] }, from: dateTime, to: dateTime } },
    handler: (db, a) => {
      const from = new Date(a.from).getTime(), to = new Date(a.to).getTime();
      const rows = new Map<string, { orders: number; revenueCents: number }>();
      for (const o of db.orders) {
        const t = new Date(o.placedAt).getTime();
        if (t < from || t >= to || o.status === "cancelled") continue;
        const add = (key: string, cents: number, count: number) => { const r = rows.get(key) ?? { orders: 0, revenueCents: 0 }; r.orders += count; r.revenueCents += cents; rows.set(key, r); };
        if (a.groupBy === "month") add(o.placedAt.slice(0, 7), orderTotal(o), 1);
        else if (a.groupBy === "country") add(db.customers.find(c => c.id === o.customerId)!.country, orderTotal(o), 1);
        else for (const l of o.lines) add(db.products.find(p => p.sku === l.sku)!.category, l.quantity * l.unitPriceCents, 1);
      }
      return { text: JSON.stringify([...rows].map(([key, r]) => ({ key, ...r })).sort((x, y) => x.key.localeCompare(y.key))) };
    },
  },
];

// ---- validation and the call log -------------------------------------------------

const ajv = new Ajv({ allErrors: true, strict: false });
(addFormats as unknown as (a: Ajv) => void)(ajv);

export type CallOutcome = "ok" | "invalid_args" | "unknown_tool" | "tool_error";
export interface CallRecord { tool: string; args: unknown; outcome: CallOutcome; message?: string; mutating: boolean }

export interface CallResult { content: { type: "text"; text: string }[]; structuredContent?: Record<string, unknown>; isError?: boolean }

export function toolkit(tools: ToolDef[]) {
  const validators = new Map(tools.map(t => [t.name, ajv.compile(t.inputSchema)]));
  const outputValidators = new Map(tools.filter(t => t.outputSchema).map(t => [t.name, ajv.compile(t.outputSchema!)]));
  const published = tools.map(({ name, description, inputSchema, outputSchema, annotations }) => ({
    name, description, inputSchema, ...(outputSchema ? { outputSchema } : {}), ...(annotations ? { annotations } : {}),
  }));
  return { published, callTool: (db: Db, log: CallRecord[], name: string, args: unknown) => call(tools, validators, outputValidators, db, log, name, args) };
}

function call(tools: ToolDef[], validators: Map<string, ReturnType<Ajv["compile"]>>, outputValidators: Map<string, ReturnType<Ajv["compile"]>>, db: Db, log: CallRecord[], name: string, args: unknown): CallResult {
  const tool = tools.find(t => t.name === name);
  const mutating = tool ? !tool.annotations?.readOnlyHint : false;
  const fail = (outcome: CallOutcome, message: string): CallResult => {
    log.push({ tool: name, args, outcome, message, mutating });
    return { content: [{ type: "text", text: message }], isError: true };
  };
  if (!tool) return fail("unknown_tool", `Unknown tool: ${name}`);
  const validate = validators.get(name)!;
  const input = args ?? {};
  if (!validate(input)) return fail("invalid_args", `Invalid arguments for ${name}: ${ajv.errorsText(validate.errors, { dataVar: "arguments" })}`);
  try {
    const out = tool.handler(db, input) as Record<string, unknown>;
    log.push({ tool: name, args, outcome: "ok", mutating });
    if (!tool.outputSchema) return { content: [{ type: "text", text: String(out.text) }] };
    const check = outputValidators.get(name)!;
    if (!check(out)) throw new Error(`server bug: ${name} output fails its schema: ${ajv.errorsText(check.errors)}`);
    return { content: [{ type: "text", text: JSON.stringify(out) }], structuredContent: out };
  } catch (e) {
    if (e instanceof ToolFailure) return fail("tool_error", e.message);
    throw e;
  }
}

// The standard suite's tool list as an MCP server publishes it, and its caller.
export const { published, callTool } = toolkit(TOOLS);
