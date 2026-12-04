from __future__ import annotations
from clients.shop import Shop, Inputs, Outputs, ToolError

async def main(shop: Shop) -> object:
    args: Inputs.orders_list = {"status": "delivered", "limit": 50}
    page = await shop.orders_list(**args)
    orders = page["orders"]
    while page["nextCursor"] is not None:
        args["cursor"] = page["nextCursor"]
        page = await shop.orders_list(**args)
        orders += page["orders"]
    try:
        await shop.orders_list(limit=100)
    except TypeError as error:
        print("refused:", error)
    return len(orders)
