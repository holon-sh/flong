# flong

`flong` checks [MCP](https://modelcontextprotocol.io) tool schemas and generates typed clients from them, for TypeScript, Python and Go.

## Install

```sh
go get github.com/holon-sh/flong/go  # go
npm install @holon-sh/flong          # node
uv add flong                         # python
```

## Example

A request is one JSON object naming a function, and [examples/](examples) has a request for each function beside what it returns. `generate` answers with each generated file's name and contents.

<details open>
<summary><h4>Go</h4></summary>

```go
import flong "github.com/holon-sh/flong/go"

files, err := flong.Generate(flong.GenerateRequest{
	Target:   flong.TargetNode,
	Identity: flong.Identity{Name: "checkout", Version: "1.0.0"},
	App:      "checkout",
})
```

</details>

<details open>
<summary><h4>TypeScript</h4></summary>

```ts
import { run } from "@holon-sh/flong";

const outcome = run(JSON.stringify({ generate: { target: "node", identity: { name: "checkout", version: "1.0.0" }, app: "checkout" } }));
if (outcome.kind === "answered") console.log(JSON.parse(outcome.answer));
```

</details>

<details open>
<summary><h4>Python</h4></summary>

```python
import json
from flong import Answered, run

outcome = run(json.dumps({"generate": {"target": "node", "identity": {"name": "checkout", "version": "1.0.0"}, "app": "checkout"}}))
if isinstance(outcome, Answered):
    print(json.loads(outcome.answer))
```

</details>

<details open>
<summary><h4>Any WASI runtime</h4></summary>

```sh
wasmtime go/flong.wasm < examples/generate.json
```

</details>
