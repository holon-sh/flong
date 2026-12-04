import flong

tools = [{"name": "read", "inputSchema": {"type": "object", "properties": {"size": {"const": "é"}}}}]
flong.check(tools)
files = flong.generate("go", "orders", tools)
assert sorted(files) == ["client.go", "types.go"]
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
