// Deterministic seed data for the benchmark's shop server. Every run of every
// task starts from the same snapshot, so verifiers can compute exact answers.

export type Tier = "free" | "pro" | "enterprise";
export type OrderStatus = "pending" | "paid" | "shipped" | "delivered" | "cancelled" | "refunded";
export type Category = "apparel" | "electronics" | "home" | "outdoor" | "books";
export type Warehouse = "ams" | "nyc" | "sfo";
export type ShippingMethod = "standard" | "express" | "overnight";

export interface Address { line1: string; city: string; postalCode: string; country: string }
export interface Customer {
  id: string; name: string; email: string; tier: Tier; country: string;
  createdAt: string; tags: string[]; address: Address;
}
export interface Product { sku: string; name: string; category: Category; priceCents: number }
export interface StockLevel { sku: string; warehouse: Warehouse; onHand: number; reserved: number }
export interface OrderLine { sku: string; quantity: number; unitPriceCents: number }
export interface OrderEvent { at: string; type: string; note?: string }
export interface Order {
  id: string; customerId: string; status: OrderStatus; currency: "USD" | "EUR";
  placedAt: string; lines: OrderLine[];
  shipping: { method: ShippingMethod; address: Address; promisedBy: string };
  events: OrderEvent[];
}
export interface Refund { id: string; orderId: string; amountCents: number; reason: string; lines: { sku: string; quantity: number }[]; createdAt: string }
export interface Shipment { id: string; orderId: string; carrier: string; service: string; trackingNumber: string; packages: unknown[] }
export interface Ticket { id: string; customerId: string; subject: string; priority: string; body: string; relatedOrderIds: string[]; status: "open" | "closed"; createdAt: string }
export interface Discount { code: string; percentOff?: number; amountOffCents?: number; appliesTo: unknown; expiresAt: string; maxRedemptions?: number }
export interface InventoryAdjustment { sku: string; warehouse: Warehouse; delta: number; reason: string }

export interface Db {
  customers: Customer[]; products: Product[]; stock: StockLevel[]; orders: Order[];
  refunds: Refund[]; shipments: Shipment[]; tickets: Ticket[]; discounts: Discount[];
  adjustments: InventoryAdjustment[];
}

function rng(seed: number) {
  let s = seed >>> 0;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = s;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const FIRST = ["Ada", "Bram", "Chen", "Dalia", "Emeka", "Freya", "Goran", "Hana", "Ines", "Jonas", "Kofi", "Lena", "Mateo", "Nora", "Omar", "Priya", "Quinn", "Rosa", "Sven", "Tara", "Umar", "Vera", "Wei", "Ximena", "Yusuf", "Zoe"];
const LAST = ["Abara", "Berg", "Costa", "Dubois", "Eriksen", "Fischer", "Garcia", "Haddad", "Ivanova", "Jansen", "Kim", "Lopez", "Moreau", "Novak", "Okafor", "Petrov", "Rossi", "Sato", "Tanaka", "Weber"];
const COUNTRIES: [string, string, string][] = [["US", "Austin", "78701"], ["US", "Denver", "80202"], ["DE", "Berlin", "10115"], ["NL", "Utrecht", "3511"], ["FR", "Lyon", "69001"], ["GB", "Leeds", "LS1"], ["JP", "Osaka", "530-0001"], ["CA", "Calgary", "T2P"]];
const PRODUCTS: [string, Category, number][] = [
  ["Merino Crew Sock", "apparel", 1800], ["Storm Shell Jacket", "apparel", 21900], ["Trail Cap", "apparel", 2900], ["Fleece Pullover", "apparel", 8900], ["Linen Shirt", "apparel", 6400], ["Wool Beanie", "apparel", 2400],
  ["USB-C Hub", "electronics", 4900], ["Noise-Cancel Headphones", "electronics", 27900], ["E-Ink Reader", "electronics", 13900], ["Smart Plug", "electronics", 1900], ["Mechanical Keyboard", "electronics", 15900], ["Webcam 4K", "electronics", 11900],
  ["Cast Iron Skillet", "home", 5900], ["Pour-Over Kettle", "home", 7900], ["Linen Duvet", "home", 18900], ["Ceramic Mug Set", "home", 3400], ["Desk Lamp", "home", 6900],
  ["Two-Person Tent", "outdoor", 32900], ["Trekking Poles", "outdoor", 8900], ["Headlamp", "outdoor", 3900], ["Water Filter", "outdoor", 4500], ["Camp Stove", "outdoor", 7400], ["Sleeping Pad", "outdoor", 11900],
  ["Field Guide to Birds", "books", 2800], ["Systems Design Notes", "books", 4200], ["The Long Trail", "books", 1900], ["Bread Science", "books", 3300],
];
const STATUSES: OrderStatus[] = ["pending", "paid", "paid", "shipped", "shipped", "delivered", "delivered", "delivered", "cancelled", "refunded"];
const METHODS: ShippingMethod[] = ["standard", "standard", "standard", "express", "overnight"];
const WAREHOUSES: Warehouse[] = ["ams", "nyc", "sfo"];
const DAY = 86_400_000;
const EPOCH = Date.UTC(2026, 0, 1);

const iso = (ms: number) => new Date(ms).toISOString().replace(/\.\d{3}Z$/, "Z");

export function seed(): Db {
  const r = rng(20261204);
  const pick = <T,>(xs: T[]) => xs[Math.floor(r() * xs.length)];

  const products: Product[] = PRODUCTS.map(([name, category, priceCents], i) => ({
    sku: `${category.slice(0, 3).toUpperCase()}-${String(100 + i)}`, name, category, priceCents,
  }));

  const stock: StockLevel[] = [];
  for (const p of products) for (const w of WAREHOUSES) {
    const onHand = Math.floor(r() * 60);
    stock.push({ sku: p.sku, warehouse: w, onHand, reserved: Math.min(onHand, Math.floor(r() * 8)) });
  }

  const customers: Customer[] = [];
  for (let i = 0; i < 64; i++) {
    const first = FIRST[i % FIRST.length], last = pick(LAST);
    const [country, city, postalCode] = pick(COUNTRIES);
    const tierRoll = r();
    const tier: Tier = tierRoll < 0.55 ? "free" : tierRoll < 0.85 ? "pro" : "enterprise";
    const tags: string[] = [];
    if (r() < 0.2) tags.push("vip");
    if (r() < 0.15) tags.push("wholesale");
    if (r() < 0.1) tags.push("churn-risk");
    customers.push({
      id: `cus_${String(1001 + i)}`, name: `${first} ${last}`,
      email: `${first}.${last}${i}@example.com`.toLowerCase(), tier, country,
      createdAt: iso(EPOCH - Math.floor(r() * 400) * DAY), tags,
      address: { line1: `${1 + Math.floor(r() * 300)} ${pick(["Elm", "Canal", "Harbor", "Mill", "Station"])} St`, city, postalCode, country },
    });
  }

  const orders: Order[] = [];
  for (let i = 0; i < 320; i++) {
    const c = pick(customers);
    const placed = EPOCH + Math.floor(r() * 330) * DAY + Math.floor(r() * DAY);
    const status = pick(STATUSES);
    const method = pick(METHODS);
    const nLines = 1 + Math.floor(r() * 3);
    const lines: OrderLine[] = [];
    for (let j = 0; j < nLines; j++) {
      const p = pick(products);
      if (lines.some(l => l.sku === p.sku)) continue;
      lines.push({ sku: p.sku, quantity: 1 + Math.floor(r() * 3), unitPriceCents: p.priceCents });
    }
    const promiseDays = method === "overnight" ? 1 : method === "express" ? 3 : 7;
    const events: OrderEvent[] = [{ at: iso(placed), type: "placed" }];
    if (status !== "pending" && status !== "cancelled") events.push({ at: iso(placed + 3_600_000), type: "paid" });
    if (["shipped", "delivered", "refunded"].includes(status)) events.push({ at: iso(placed + Math.floor(1 + r() * 3) * DAY), type: "shipped" });
    if (status === "delivered" || status === "refunded") {
      const late = r() < 0.25;
      events.push({ at: iso(placed + (promiseDays + (late ? 2 + Math.floor(r() * 5) : -Math.floor(r() * promiseDays * 0.5))) * DAY), type: "delivered" });
    }
    if (status === "cancelled") events.push({ at: iso(placed + 7_200_000), type: "cancelled" });
    if (status === "refunded") events.push({ at: iso(placed + (promiseDays + 9) * DAY), type: "refunded" });
    orders.push({
      id: `ord_${String(50001 + i)}`, customerId: c.id, status, currency: ["DE", "NL", "FR"].includes(c.country) ? "EUR" : "USD",
      placedAt: iso(placed), lines, shipping: { method, address: { ...c.address }, promisedBy: iso(placed + promiseDays * DAY) }, events,
    });
  }
  orders.sort((a, b) => a.placedAt.localeCompare(b.placedAt));

  const tickets: Ticket[] = [];
  for (let i = 0; i < 24; i++) {
    const c = pick(customers);
    tickets.push({
      id: `tkt_${String(701 + i)}`, customerId: c.id, subject: pick(["Where is my order?", "Wrong size", "Invoice request", "Damaged item", "Change address"]),
      priority: pick(["low", "normal", "normal", "high"]), body: "Seeded ticket.", relatedOrderIds: [], status: r() < 0.6 ? "open" : "closed",
      createdAt: iso(EPOCH + Math.floor(r() * 330) * DAY),
    });
  }

  return { customers, products, stock, orders, refunds: [], shipments: [], tickets, discounts: [], adjustments: [] };
}

export const orderTotal = (o: Order) => o.lines.reduce((s, l) => s + l.quantity * l.unitPriceCents, 0);
export const deliveredAt = (o: Order) => o.events.find(e => e.type === "delivered")?.at;
export const isLate = (o: Order) => { const d = deliveredAt(o); return d !== undefined && d > o.shipping.promisedBy; };
