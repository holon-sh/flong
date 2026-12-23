from collections import deque
from types import MappingProxyType

import flong

size = {"const": "é", "description": "The size"}
tools = [{"name": "read", "inputSchema": {"type": "object", "properties": {"size": size}}, "annotations": {"readOnlyHint": True}}]
spec = "https://modelcontextprotocol.io/specification/2025-11-25/schema#tool-outputschema"
found: list[flong.Finding] = flong.check(tools)
assert found == [flong.Finding("output-schema", "read", "read: has no outputSchema", spec)]
assert flong.check(deque([MappingProxyType(tools[0])])) == found

files = flong.generate("go", "orders", tools)
assert "package orders" in files["client.go"]
assert "é" in "".join(files.values())

repeated = [*tools, {**tools[0], "description": "Read again"}]
assert flong.generate("go", "orders", repeated) == files
try:
    flong.generate("go", "orders", repeated, strict=True)
    raise AssertionError
except flong.Refused as refused:
    assert str(refused)

try:
    flong.generate("rust", "orders", tools)  # type: ignore[arg-type]
    raise AssertionError
except flong.Refused as refused:
    assert str(refused)
