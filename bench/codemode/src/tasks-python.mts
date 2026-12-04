// Oracle programs in Python, the body of `async def main(shop)`, typed for mypy
// --strict against the generated client. The self-test runs each one through
// setup PI's gate and checks it reaches the same answer or state as the
// TypeScript oracles.

import type { Suite } from "./suites.mts";

// Every page of a paginated tool, into the list named `out`.
const pages = (tool: string, args: string, key: string, out: string) =>
  `${out}_args: Inputs.${tool} = {${args}${args ? ", " : ""}"limit": 50}
${out}_page = await shop.${tool}(**${out}_args)
${out} = ${out}_page["${key}"]
while ${out}_page["nextCursor"] is not None:
    ${out}_args["cursor"] = ${out}_page["nextCursor"]
    ${out}_page = await shop.${tool}(**${out}_args)
    ${out} += ${out}_page["${key}"]`;

const hardPages = (tool: string, args: string, out: string) =>
  `${out}_args: Inputs.${tool} = {${args}${args ? ", " : ""}"page_size": 50}
${out}_page = await shop.${tool}(**${out}_args)
${out} = ${out}_page["data"]
while ${out}_page["next_page_token"] is not None:
    ${out}_args["page_token"] = ${out}_page["next_page_token"]
    ${out}_page = await shop.${tool}(**${out}_args)
    ${out} += ${out}_page["data"]`;

const report = (key: string, args: string) => `import json
from mcp.types import TextContent
args: Inputs.report_sales = {${args}}
r = await shop.report_sales(**args)
text = "".join(part.text for part in r.content if isinstance(part, TextContent))
rows: list[dict[str, object]] = json.loads(text)
best, most = "", -1
for row in rows:
    revenue, name = row["${key}"], row["key"]
    if isinstance(revenue, int) and isinstance(name, str) and revenue > most:
        best, most = name, revenue
return best`;

const STANDARD: Record<string, string> = {
  "lookup-order-email": `o = await shop.order_get(orderId="ord_50123")
c = await shop.customer_get(customerId=o["customerId"])
return c["email"]`,
  "lookup-available-stock": `p = await shop.products_search(query="Pour-Over Kettle")
inv = await shop.inventory_get(sku=p["products"][0]["sku"])
return sum(level["available"] for level in inv["levels"])`,
  "lookup-latest-order-total": `${pages("orders_list", `"customerId": "cus_1025"`, "orders", "orders")}
return orders[-1]["totalCents"]`,
  "agg-late-q2": `${pages("orders_list", `"status": "delivered", "placedAfter": "2026-04-01T00:00:00Z", "placedBefore": "2026-07-01T00:00:00Z"`, "orders", "orders")}
late = 0
for s in orders:
    o = await shop.order_get(orderId=s["id"])
    d = next((e for e in o["events"] if e["type"] == "delivered"), None)
    if d is not None and d["at"] > o["shipping"]["promisedBy"]:
        late += 1
return late`,
  "agg-top-spender-h1": `${pages("orders_list", `"placedBefore": "2026-07-01T00:00:00Z"`, "orders", "orders")}
totals: dict[str, int] = {}
for o in orders:
    if o["status"] != "cancelled":
        totals[o["customerId"]] = totals.get(o["customerId"], 0) + o["totalCents"]
return max(totals.items(), key=lambda item: item[1])[0]`,
  "agg-category-revenue-oct": report("revenueCents", `"groupBy": "category", "from": "2026-10-01T00:00:00Z", "to": "2026-11-01T00:00:00Z"`),
  "agg-overnight-march": `${pages("orders_list", `"placedAfter": "2026-03-01T00:00:00Z", "placedBefore": "2026-04-01T00:00:00Z"`, "orders", "orders")}
n = 0
for s in orders:
    o = await shop.order_get(orderId=s["id"])
    if o["shipping"]["method"] == "overnight":
        n += 1
return n`,
  "agg-vip-open-tickets": `${pages("customers_search", `"tag": "vip"`, "customers", "customers")}
n = 0
for c in customers:
    t = await shop.tickets_list(customerId=c["id"], status="open", limit=50)
    n += len(t["tickets"])
return n`,
  "agg-best-stocked-outdoor": `p = await shop.products_search(category="outdoor", maxPriceCents=9999, limit=50)
best, most = "", -1
for x in p["products"]:
    inv = await shop.inventory_get(sku=x["sku"])
    available = next(level["available"] for level in inv["levels"] if level["warehouse"] == "ams")
    if available > most:
        best, most = x["sku"], available
return best`,
  "mut-partial-refund": `o = await shop.order_get(orderId="ord_50268")
p = await shop.products_search(query="Camp Stove")
line = next(line for line in o["lines"] if line["sku"] == p["products"][0]["sku"])
await shop.refund_create(orderId=o["id"], amountCents=line["unitPriceCents"], reason="damaged", lines=[{"sku": line["sku"], "quantity": 1}])`,
  "mut-ship-two-packages": `await shop.shipment_create(orderId="ord_50314", carrier="fedex", service="two_day", packages=[
    {"weightGrams": 1200, "dimensionsCm": {"length": 30, "width": 20, "height": 10}},
    {"weightGrams": 800, "dimensionsCm": {"length": 25, "width": 15, "height": 8}},
])`,
  "mut-discount-category": `await shop.discount_create(code="OUTDOOR15", percentOff=15, appliesTo={"kind": "category", "category": "outdoor"}, expiresAt="2026-12-31T23:59:59Z", maxRedemptions=500)`,
  "mut-discount-skus": `a = await shop.products_search(query="Bread Science")
b = await shop.products_search(query="The Long Trail")
await shop.discount_create(code="BOOKS5", amountOffCents=500, appliesTo={"kind": "skus", "skus": [a["products"][0]["sku"], b["products"][0]["sku"]]}, expiresAt="2027-01-31T23:59:59Z")`,
  "mut-customer-moved": `c = await shop.customer_get(customerId="cus_1012")
await shop.customer_update(customerId=c["id"], patch={"address": {"line1": "12 Rue Neuve", "city": "Lyon", "postalCode": "69002", "country": "FR"}, "tags": [*c["tags"], "moved"]})`,
  "mut-restock-headlamps": `p = await shop.products_search(query="Headlamp")
await shop.inventory_adjust(sku=p["products"][0]["sku"], warehouse="nyc", delta=25, reason="restock")
await shop.inventory_adjust(sku=p["products"][0]["sku"], warehouse="sfo", delta=10, reason="restock")`,
  "mut-cancel-with-reason": `await shop.order_update_status(orderId="ord_50110", status="cancelled", reason="customer request")`,
  "wf-refund-late-q3": `${pages("orders_list", `"status": "delivered", "placedAfter": "2026-07-01T00:00:00Z", "placedBefore": "2026-10-01T00:00:00Z"`, "orders", "orders")}
for s in orders:
    c = await shop.customer_get(customerId=s["customerId"])
    if c["tier"] == "free":
        continue
    o = await shop.order_get(orderId=s["id"])
    d = next((e for e in o["events"] if e["type"] == "delivered"), None)
    if d is not None and d["at"] > o["shipping"]["promisedBy"]:
        await shop.refund_create(orderId=o["id"], amountCents=o["totalCents"], reason="late")`,
  "wf-cancel-stale-pending": `${pages("orders_list", `"status": "pending", "placedBefore": "2026-06-01T00:00:00Z"`, "orders", "orders")}
for o in orders:
    await shop.order_update_status(orderId=o["id"], status="cancelled", reason="stale")`,
  "wf-churn-tickets": `cs = await shop.customers_search(tag="churn-risk", limit=50)
for c in cs["customers"]:
    os = await shop.orders_list(customerId=c["id"], status="refunded", limit=50)
    if os["orders"]:
        await shop.ticket_create(customerId=c["id"], subject="Retention check-in", priority="high", body="Check in.", relatedOrderIds=[o["id"] for o in os["orders"]])`,
  "wf-ship-customer-paid": `os = await shop.orders_list(customerId="cus_1034", status="paid", limit=50)
for o in os["orders"]:
    await shop.shipment_create(orderId=o["id"], carrier="ups", service="ground", packages=[{"weightGrams": 1000, "dimensionsCm": {"length": 30, "width": 20, "height": 15}}])`,
  "wf-upgrade-big-spenders": `${pages("orders_list", "", "orders", "orders")}
totals: dict[str, int] = {}
for o in orders:
    if o["status"] != "cancelled":
        totals[o["customerId"]] = totals.get(o["customerId"], 0) + o["totalCents"]
${pages("customers_search", `"tier": "free"`, "customers", "free")}
for c in free:
    if totals.get(c["id"], 0) >= 300000:
        await shop.customer_update(customerId=c["id"], patch={"tier": "pro"})`,
  "wf-restock-low-home": `ps = await shop.products_search(category="home", limit=50)
for p in ps["products"]:
    inv = await shop.inventory_get(sku=p["sku"])
    if next(level["available"] for level in inv["levels"] if level["warehouse"] == "ams") < 15:
        await shop.inventory_adjust(sku=p["sku"], warehouse="ams", delta=20, reason="restock")`,
};

const HARD: Record<string, string> = {
  "lookup-order-email": `o = await shop.order_get(order_id="ord_50123")
c = await shop.customer_get(customer_id=o["customer_id"])
return c["email"]`,
  "lookup-available-stock": `p = await shop.products_search(q="Pour-Over Kettle")
inv = await shop.inventory_get(sku=p["data"][0]["sku"])
return sum(level["sellable"] for level in inv["locations"].values())`,
  "lookup-latest-order-total": `${hardPages("orders_list", `"customer_id": "cus_1025"`, "orders")}
return orders[-1]["total"]["amount"]`,
  "agg-late-q2": `${hardPages("orders_list", `"status": "delivered", "created_gte": "2026-04-01T00:00:00Z", "created_lt": "2026-07-01T00:00:00Z"`, "orders")}
late = 0
for s in orders:
    o = await shop.order_get(order_id=s["id"])
    d = next((e for e in o["history"] if e["kind"] == "delivered"), None)
    if d is not None and d["occurred_at"] > o["fulfillment"]["deliver_by"]:
        late += 1
return late`,
  "agg-top-spender-h1": `${hardPages("orders_list", `"created_lt": "2026-07-01T00:00:00Z"`, "orders")}
totals: dict[str, int] = {}
for o in orders:
    if o["status"] != "cancelled":
        totals[o["customer_id"]] = totals.get(o["customer_id"], 0) + o["total"]["amount"]
return max(totals.items(), key=lambda item: item[1])[0]`,
  "agg-category-revenue-oct": report("revenue", `"group_by": "category", "start": "2026-10-01T00:00:00Z", "end": "2026-11-01T00:00:00Z"`),
  "agg-overnight-march": `${hardPages("orders_list", `"created_gte": "2026-03-01T00:00:00Z", "created_lt": "2026-04-01T00:00:00Z"`, "orders")}
n = 0
for s in orders:
    o = await shop.order_get(order_id=s["id"])
    if o["fulfillment"]["speed"] == "overnight":
        n += 1
return n`,
  "agg-vip-open-tickets": `${hardPages("customers_search", `"label": "vip"`, "customers")}
n = 0
for c in customers:
    t = await shop.tickets_list(customer_id=c["id"], state="open", page_size=50)
    n += len(t["data"])
return n`,
  "agg-best-stocked-outdoor": `p = await shop.products_search(category="outdoor", price_lte=9999, page_size=50)
best, most = "", -1
for x in p["data"]:
    inv = await shop.inventory_get(sku=x["sku"])
    if inv["locations"]["ams"]["sellable"] > most:
        best, most = x["sku"], inv["locations"]["ams"]["sellable"]
return best`,
  "mut-partial-refund": `o = await shop.order_get(order_id="ord_50268")
p = await shop.products_search(q="Camp Stove")
item = next(item for item in o["items"] if item["sku"] == p["data"][0]["sku"])
await shop.refund_create(order_id=o["id"], amount=item["unit_price"]["amount"], reason="damaged", items=[{"sku": item["sku"], "qty": 1}])`,
  "mut-ship-two-packages": `await shop.shipment_create(order_id="ord_50314", carrier="fedex", service_level="two_day", parcels=[
    {"weight_g": 1200, "dims_cm": {"l": 30, "w": 20, "h": 10}},
    {"weight_g": 800, "dims_cm": {"l": 25, "w": 15, "h": 8}},
])`,
  "mut-discount-category": `await shop.discount_create(code="OUTDOOR15", percent_off=15, applies_to={"type": "category", "category": "outdoor"}, expires_at="2026-12-31T23:59:59Z", max_redemptions=500)`,
  "mut-discount-skus": `a = await shop.products_search(q="Bread Science")
b = await shop.products_search(q="The Long Trail")
await shop.discount_create(code="BOOKS5", amount_off=500, applies_to={"type": "products", "skus": [a["data"][0]["sku"], b["data"][0]["sku"]]}, expires_at="2027-01-31T23:59:59Z")`,
  "mut-customer-moved": `c = await shop.customer_get(customer_id="cus_1012")
await shop.customer_update(customer_id=c["id"], changes={"address": {"line1": "12 Rue Neuve", "city": "Lyon", "postal_code": "69002", "country": "FR"}, "labels": [*c["labels"], "moved"]})`,
  "mut-restock-headlamps": `p = await shop.products_search(q="Headlamp")
await shop.inventory_adjust(sku=p["data"][0]["sku"], location="nyc", delta=25, reason="restock")
await shop.inventory_adjust(sku=p["data"][0]["sku"], location="sfo", delta=10, reason="restock")`,
  "mut-cancel-with-reason": `await shop.order_update_status(order_id="ord_50110", status="cancelled", reason="customer request")`,
  "wf-refund-late-q3": `${hardPages("orders_list", `"status": "delivered", "created_gte": "2026-07-01T00:00:00Z", "created_lt": "2026-10-01T00:00:00Z"`, "orders")}
for s in orders:
    c = await shop.customer_get(customer_id=s["customer_id"])
    if c["plan"] == "free":
        continue
    o = await shop.order_get(order_id=s["id"])
    d = next((e for e in o["history"] if e["kind"] == "delivered"), None)
    if d is not None and d["occurred_at"] > o["fulfillment"]["deliver_by"]:
        await shop.refund_create(order_id=o["id"], amount=o["total"]["amount"], reason="late")`,
  "wf-cancel-stale-pending": `${hardPages("orders_list", `"status": "pending", "created_lt": "2026-06-01T00:00:00Z"`, "orders")}
for o in orders:
    await shop.order_update_status(order_id=o["id"], status="cancelled", reason="stale")`,
  "wf-churn-tickets": `cs = await shop.customers_search(label="churn-risk", page_size=50)
for c in cs["data"]:
    os = await shop.orders_list(customer_id=c["id"], status="refunded", page_size=50)
    if os["data"]:
        await shop.ticket_create(customer_id=c["id"], subject="Retention check-in", priority="high", body="Check in.", order_ids=[o["id"] for o in os["data"]])`,
  "wf-ship-customer-paid": `os = await shop.orders_list(customer_id="cus_1034", status="paid", page_size=50)
for o in os["data"]:
    await shop.shipment_create(order_id=o["id"], carrier="ups", service_level="ground", parcels=[{"weight_g": 1000, "dims_cm": {"l": 30, "w": 20, "h": 15}}])`,
  "wf-upgrade-big-spenders": `${hardPages("orders_list", "", "orders")}
totals: dict[str, int] = {}
for o in orders:
    if o["status"] != "cancelled":
        totals[o["customer_id"]] = totals.get(o["customer_id"], 0) + o["total"]["amount"]
${hardPages("customers_search", `"plan": "free"`, "free")}
for c in free:
    if totals.get(c["id"], 0) >= 300000:
        await shop.customer_update(customer_id=c["id"], changes={"plan": "pro"})`,
  "wf-restock-low-home": `ps = await shop.products_search(category="home", page_size=50)
for p in ps["data"]:
    inv = await shop.inventory_get(sku=p["sku"])
    if inv["locations"]["ams"]["sellable"] < 15:
        await shop.inventory_adjust(sku=p["sku"], location="ams", delta=20, reason="restock")`,
};

export const PYTHON_ORACLES: Record<Suite, Record<string, string>> = { standard: STANDARD, hard: HARD };
