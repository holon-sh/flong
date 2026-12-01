# flong

<img src=".github/flong.svg" width="100" alt="The letter f cut out of a block, beside a solid letter l">

`flong` checks [MCP](https://modelcontextprotocol.io) tool lists and generates typed clients from them for the official MCP SDKs, in TypeScript, Python and Go.

## Install

```sh
npx @holon-sh/flong                  # npm
uvx flong                            # PyPI
go get github.com/holon-sh/flong/go  # Go library
```

Each [release](https://github.com/holon-sh/flong/releases) has the binary for macOS and Linux, on arm64 and x64.

## Usage

```
flong generate <language> <directory> url <url> [<name>: <value>]...
flong generate <language> <directory> command <program> [<argument>]...
flong generate <language> <directory> stdin
flong run
```

The last part of `<directory>` is the server's name in the generated code. `stdin` is a saved `tools/list` result. `flong run` reads one request on stdin and writes its answer on stdout.

| Exit code | |
|---|---|
| 0 | generated, or answered |
| 1 | refused: the language, the name or a tool breaks a rule |
| 2 | the arguments are wrong, or the server, stdin or a file failed |

| Language | Files |
|---|---|
| `typescript` | `index.mjs`, `index.d.mts` |
| `python` | `__init__.py` |
| `go` | `client.go`, `types.go` |

## Examples

```sh
npx @holon-sh/flong generate typescript src/deepwiki url https://mcp.deepwiki.com/mcp
uvx flong generate python clients/orders url https://example.com/mcp "Authorization: Bearer $TOKEN"
flong generate go internal/orders command node server.js --port=8931
flong generate go internal/orders stdin < tools.json
flong run < examples/generate-go.json
```

```go
import flong "github.com/holon-sh/flong/go"

files, err := flong.Generate(flong.GenerateRequest{
	Target: flong.TargetGo,
	Name:   "orders",
	Tools:  []json.RawMessage{[]byte(`{"name": "get_order", "inputSchema": {"type": "object"}}`)},
})
```

## Requests

A request is one JSON object naming a function, and [examples/](examples) has requests beside what they return. A tool is written as `tools/list` returns it.

| Request | Answer |
|---|---|
| `{"check": [tool, ...]}` | nothing, or the first rule a tool breaks |
| `{"generate": {"target": "typescript" \| "python" \| "go", "name": "orders", "tools": [tool, ...]}}` | each generated file's name and contents |
