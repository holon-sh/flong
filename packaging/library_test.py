import flong

tools = [{"name": "read", "inputSchema": {"type": "object", "properties": {"size": {"const": "é"}}}}]
spec = "https://modelcontextprotocol.io/specification/2025-11-25/schema"
hints = "readOnlyHint, destructiveHint, idempotentHint or openWorldHint"
found: list[flong.Finding] = flong.check(tools)
assert [(finding.rule, finding.tool, finding.message, finding.spec) for finding in found] == [
    ("parameter-description", "read", "read: parameter size has no description", f"{spec}#tool-inputschema"),
    ("output-schema", "read", "read: has no outputSchema", f"{spec}#tool-outputschema"),
    ("behavior-hints", "read", f"read: declares no {hints}", f"{spec}#toolannotations"),
]

files = flong.generate("go", "orders", tools)
assert "package orders" in files["client.go"]
assert "é" in "".join(files.values())

repeated = [*tools, {**tools[0], "description": "Read again"}]
assert flong.generate("go", "orders", repeated) == files
try:
    flong.generate("go", "orders", repeated, strict=True)
    raise AssertionError
except flong.Refused as refused:
    assert str(refused) == "read: is listed more than once, with different definitions"

try:
    flong.generate("rust", "orders", tools)  # type: ignore[arg-type]
    raise AssertionError
except flong.Refused as refused:
    assert str(refused)

try:
    flong.check([{"name": "read"}])
    raise AssertionError
except flong.Refused as refused:
    assert str(refused)
