"""Moves every message in MCP-Atlas's Slack export forward by a whole number of days.

    python -I slack_shift.py <slack_mcp_eval_export.zip> <days> <out.zip>

Slack's free plan hides messages older than 90 days, and the export's are from early December 2025.
Only message times move: the text, the people, the channels and the order of the messages stay as they are.
"""
import datetime, json, re, sys, zipfile

src, days, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
OFFSET = days * 86400
DAY = re.compile(r"/(\d{4}-\d{2}-\d{2})\.json$")
TIME = re.compile(r'("(?:ts|created|timestamp|updated|update_notification)": ?"?)(\d{10})\b')


def moved(o):
    """The same value with every time under a message moved back, to compare with the original."""
    if isinstance(o, dict):
        return {k: (unshift(v) if k in ("ts", "created", "timestamp", "updated", "update_notification") else moved(v)) for k, v in o.items()}
    return [moved(x) for x in o] if isinstance(o, list) else o


def unshift(v):
    if isinstance(v, str):
        whole, dot, rest = v.partition(".")
        return str(int(whole) - OFFSET) + dot + rest
    return v - OFFSET


messages = 0
with zipfile.ZipFile(src) as zin, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as zout:
    for info in zin.infolist():
        data, name = zin.read(info), info.filename
        day = DAY.search(name)
        if day:
            text = TIME.sub(lambda m: m.group(1) + str(int(m.group(2)) + OFFSET), data.decode("utf-8"))
            before, after = json.loads(data), json.loads(text)
            assert moved(after) == before, name
            assert all(float(m["ts"]) == float(b["ts"]) + OFFSET for m, b in zip(after, before)), name
            messages += len(after)
            to = (datetime.date.fromisoformat(day.group(1)) + datetime.timedelta(days=days)).isoformat()
            name, data = name[: day.start(1)] + to + ".json", text.encode("utf-8")
        zout.writestr(name, data)
print(f"{messages} messages moved forward {days} days, to {out}")
