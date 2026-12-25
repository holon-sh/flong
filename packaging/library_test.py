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
reserving = flong.generate("go", "orders", tools, reserved=["Read"])
assert [") Read(" in client["client.go"] for client in (files, reserving)] == [True, False]

try:
    flong.generate("rust", "orders", tools)  # type: ignore[arg-type]
    raise AssertionError
except flong.Refused as refused:
    assert str(refused)
