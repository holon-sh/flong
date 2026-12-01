# typr

`typr` checks [MCP](https://modelcontextprotocol.io) tool schemas and generates typed clients from them, for TypeScript, Python and Go.

## Install

```sh
go get github.com/holon-sh/typr/go  # go
npm install @holon-sh/typr          # node
uv add typr                         # python
```

## Example

A request is one JSON object naming a function, and [examples/](examples) has a request for each function beside what it returns. `generate` answers with each generated file's name and contents.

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
import { run } from "@holon-sh/typr";

const outcome = run(JSON.stringify({ generate: { target: "node", identity: { name: "checkout", version: "1.0.0" }, app: "checkout" } }));
if (outcome.kind === "answered") console.log(JSON.parse(outcome.answer));
```

</details>

<details open>
<summary><h4>Python</h4></summary>

```python
import json
from typr import Answered, run

outcome = run(json.dumps({"generate": {"target": "node", "identity": {"name": "checkout", "version": "1.0.0"}, "app": "checkout"}}))
if isinstance(outcome, Answered):
    print(json.loads(outcome.answer))
```

</details>

<details open>
<summary><h4>Any WASI runtime</h4></summary>

```sh
wasmtime go/typ.wasm < examples/generate.json
```

</details>
