# typr

`typr` checks [MCP](https://modelcontextprotocol.io) tool schemas and generates typed clients from them, for TypeScript, Python and Go.

## Install

```sh
go get github.com/holon-sh/typr/go  # go
npm install @holon-sh/typr          # node
uv add typr                         # python
```

## Example

A request names one function: `generate`, `check_tools`, `parse_metadata`, `same_contract` or `changes`. [examples/](examples) has a request for each, beside what it returns.

```json
{"generate": {
  "target": "node",
  "identity": {"name": "checkout", "version": "1.0.0"},
  "requires": {"orders": {"name": "orders", "version": "1.0.0"}},
  "contracts": {
    "orders": {
      "tools": [{
        "name": "get_order",
        "inputSchema": {"type": "object", "properties": {"orderId": {"type": "string"}}, "required": ["orderId"]},
        "outputSchema": {"type": "object", "properties": {"total": {"type": "number"}}, "required": ["total"]}
      }]
    }
  },
  "app": "checkout"
}}
```

`target` is `node`, `browser`, `python` or `go`. The answer maps each generated file's name to its contents.

<details open>
<summary><h4>Go</h4></summary>

```go
import typ "github.com/holon-sh/typr/go"

files, err := typ.Generate(typ.GenerateRequest{
	Target:   typ.TargetNode,
	Identity: typ.Identity{Name: "checkout", Version: "1.0.0"},
	App:      "checkout",
})
```

</details>

<details open>
<summary><h4>TypeScript</h4></summary>

```ts
import { readFileSync } from "node:fs";
import { run } from "@holon-sh/typr";

const outcome = run(readFileSync("examples/generate.json", "utf8"));
if (outcome.kind === "answered") console.log(JSON.parse(outcome.answer));
```

</details>

<details open>
<summary><h4>Python</h4></summary>

```python
from pathlib import Path
from typr import Answered, run

outcome = run(Path("examples/generate.json").read_text())
if isinstance(outcome, Answered):
    print(outcome.answer)
```

</details>

<details open>
<summary><h4>Any WASI runtime</h4></summary>

```sh
wasmtime go/typ.wasm < examples/generate.json
```

</details>
