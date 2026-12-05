import flong

tools = [{"name": "read", "inputSchema": {"type": "object", "properties": {"size": {"const": "é"}}}}]
spec = "https://modelcontextprotocol.io/specification/2025-11-25/schema"
found: list[flong.Finding] = flong.check(tools)
assert found == [
    flong.ParameterDescription(tool="read", parameter="size", spec=f"{spec}#tool-inputschema"),
    flong.BehaviorHints(tool="read", spec=f"{spec}#toolannotations"),
    flong.OutputSchema(tool="read", spec=f"{spec}#tool-outputschema"),
]

try:
    flong.ParameterDescription(tool="read", spec=f"{spec}#tool-inputschema")  # type: ignore[call-arg]
    raise AssertionError
except TypeError:
    pass
files = flong.generate("go", "orders", tools)
assert "package orders" in files["client.go"]
assert "é" in "".join(files.values())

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
