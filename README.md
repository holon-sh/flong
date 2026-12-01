# flong

`flong` checks [MCP](https://modelcontextprotocol.io) tool lists and generates typed clients from them for the official MCP SDKs, in TypeScript, Python and Go.

## Install

```sh
go get github.com/holon-sh/flong/go  # go
npm install @holon-sh/flong          # node
uv add flong                         # python
```

## Requests

A request is one JSON object naming a function, and [examples/](examples) has a request for each function beside what it returns. A tool is written as `tools/list` returns it.

| Request | Answer |
|---|---|
| `{"check_tools": [tool, ...]}` | nothing, or the first rule a tool breaks |
| `{"generate": {"target": "typescript" \| "python" \| "go", "name": "orders", "tools": [tool, ...]}}` | each generated file's name and contents |

<details open>
<summary><h4>Go</h4></summary>

```go
import flong "github.com/holon-sh/flong/go"

files, err := flong.Generate(flong.GenerateRequest{
	Target: flong.TargetGo,
	Name:   "orders",
	Tools:  []json.RawMessage{[]byte(`{"name": "get_order", "inputSchema": {"type": "object"}}`)},
})
```

</details>

<details open>
<summary><h4>TypeScript</h4></summary>

```ts
import { run } from "@holon-sh/flong";

const tools = [{ name: "get_order", inputSchema: { type: "object" } }];
const outcome = run(JSON.stringify({ generate: { target: "typescript", name: "orders", tools } }));
if (outcome.kind === "answered") console.log(JSON.parse(outcome.answer));
```

</details>

<details open>
<summary><h4>Python</h4></summary>

```python
import json
from flong import Answered, run

tools = [{"name": "get_order", "inputSchema": {"type": "object"}}]
outcome = run(json.dumps({"generate": {"target": "python", "name": "orders", "tools": tools}}))
if isinstance(outcome, Answered):
    print(json.loads(outcome.answer))
```

</details>

<details open>
<summary><h4>Any WASI runtime</h4></summary>

```sh
wasmtime go/flong.wasm < examples/generate-go.json
```

</details>
