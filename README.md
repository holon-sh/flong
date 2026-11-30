# typ

```bash
go get github.com/holon-sh/typ
```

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
