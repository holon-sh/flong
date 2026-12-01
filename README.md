# typ

```bash
go get github.com/holon-sh/typ
```

```bash
npm install @holon-sh/typ
```

```js
import { readFileSync } from "node:fs";
import { run } from "@holon-sh/typ";

const files = JSON.parse(run(readFileSync("examples/generate.json", "utf8")));
```

`run` takes a request and returns the answer as text; a refusal throws an `Error` with typ's message.

`typ.wasm` also runs under any WASI preview 1 runtime: one JSON request on stdin, one answer on stdout. [FORMAT.md](FORMAT.md) describes the requests and answers, and [examples/](examples) holds a request for each function.

```bash
wasmtime typ.wasm < examples/same_contract.json
```

Each `v0.0.1-dev.N` tag attaches `typ.wasm` and `typ.wasm.sha256` to its release and publishes `@holon-sh/typ` at version `0.0.1-dev.N`.

`typ.wasm` is built from `src/` with the pinned Rust toolchain:

```bash
scripts/build
```

Tests:

```bash
go test ./...
cargo test
node --test typ.test.js
```

The tests that run Node, Python and the type checkers against generated clients need `tooling/` installed and the `toolchains` tag:

```bash
npm ci --prefix tooling
uv sync --project tooling
(cd tooling && go mod download)
go test -tags toolchains ./...
```
