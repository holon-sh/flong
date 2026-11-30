# typ

```bash
go get github.com/holon-sh/typ
```

`typ.wasm` also runs under any WASI preview 1 runtime: one JSON request on stdin, one answer on stdout. [FORMAT.md](FORMAT.md) describes the requests and answers, and [examples/](examples) holds a request for each function.

```bash
wasmtime typ.wasm < examples/same_contract.json
```

Each release attaches `typ.wasm` and `typ.wasm.sha256`.

`typ.wasm` is built from `src/` with the pinned Rust toolchain:

```bash
scripts/build
```

Tests:

```bash
go test ./...
cargo test
```

The type checks in `go test` run when `tooling/` is installed:

```bash
npm ci --prefix tooling
uv sync --project tooling
(cd tooling && go mod download)
```
