<p align="center"><img src=".github/flong.svg" width="96" alt="The letter f cut out of a block, beside a solid letter l"></p>

<h1 align="center">flong</h1>

<p align="center"><code>flong</code> generates type-safe clients for <a href="https://modelcontextprotocol.io/docs/learn/server-concepts">MCP servers</a>, in Python, TypeScript and Go.</p>

<p align="center">
<a href="https://github.com/holon-sh/flong/actions/workflows/ci.yml"><img src="https://github.com/holon-sh/flong/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
<a href="https://www.npmjs.com/package/@holon-sh/flong"><img src="https://img.shields.io/npm/v/@holon-sh/flong?logo=npm" alt="npm"></a>
<a href="https://pypi.org/project/flong/"><img src="https://img.shields.io/pypi/v/flong?logo=pypi&logoColor=white" alt="PyPI"></a>
<a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-green" alt="MIT License"></a>
</p>

<p align="center"><a href="https://flong.holon.tools">Try it in your browser</a> · <a href="https://flong.holon.tools/docs/">Docs</a> · <a href="https://flong.holon.tools/docs/library/">Library</a></p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/typecheck-dark.gif">
  <img src=".github/typecheck-light.gif" alt="An editor writing calls on the Hugging Face client in Python, then TypeScript, then Go. In each, completion lists the server's tools, and a string limit and a misspelled tool are underlined with what mypy, tsc and go vet say of them: in TypeScript, Type 'string' is not assignable to type 'number', and Property 'hub_search' does not exist.">
</picture>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/benchmark-dark.svg">
    <img src=".github/benchmark-light.svg" width="720" alt="Bar chart of the median time each tool takes to write a client: holon-sh/flong 12 ms, openclaw/mcporter 205 ms, tanstack/ai 266 ms.">
  </picture>
</p>

<p align="center">
  <i>Median time to write a client for one MCP server with 100 tools.</i>
</p>

## Install

On macOS or Linux:

```sh
curl -LsSf https://flong.holon.tools/install.sh | sh
```

With npm or PyPI:

```sh
npx @holon-sh/flong
uvx flong
```

## Quickstart

In a project whose `pyproject.toml`, `package.json` or `go.mod` depends on the official MCP SDK, generate a client for the public [Hugging Face](https://huggingface.co/docs/hub/en/hf-mcp-server) MCP server, then type-check the project:

```sh
flong generate -s huggingface=https://huggingface.co/mcp
flong check
```

A generated client calls its server through the language's official MCP SDK, and a wrong tool name or argument is a type error.

### Python

```python
from mcp import Client

from clients.huggingface import Huggingface


async def main() -> None:
    async with Client("https://huggingface.co/mcp") as client:
        huggingface = Huggingface(client)
        await huggingface.hub_repo_search(query="llama")

        await huggingface.hub_repo_details()
        # error: Missing named argument "repo_ids" for "hub_repo_details" of "Huggingface"  [call-arg]
```

### TypeScript

```ts
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { client } from "./clients/huggingface/index.mjs";

const mcp = new Client({ name: "app", version: "1.0.0" });
await mcp.connect(new StreamableHTTPClientTransport(new URL("https://huggingface.co/mcp")));

const huggingface = client(mcp);
await huggingface.hub_repo_search({ query: "llama" });

await huggingface.hub_repo_search({ limit: "3" });
// error TS2322: Type 'string' is not assignable to type 'number'.
```

### Go

```go
import (
	"github.com/modelcontextprotocol/go-sdk/mcp"

	"example.com/app/clients/huggingface"
)

func search(ctx context.Context, query string) error {
	transport := &mcp.StreamableClientTransport{Endpoint: "https://huggingface.co/mcp"}
	session, err := mcp.NewClient(&mcp.Implementation{Name: "app"}, nil).Connect(ctx, transport, nil)
	if err != nil {
		return err
	}
	defer session.Close()

	client := huggingface.Client{Caller: session}
	client.HubRepoSearch(ctx, huggingface.HubRepoSearchInput{Query: &query})

	client.HubSearch(ctx, huggingface.HubRepoSearchInput{Query: &query})
	// client.HubSearch undefined (type huggingface.Client has no field or method HubSearch)
	return nil
}
```

## Usage

```
flong generate [DIR] -s NAME=SERVER [-s NAME=SERVER]...
flong check [DIR]
flong run
```

`generate` writes a client for each `SERVER` to `DIR/clients/NAME`, in each language whose manifest depends on the official MCP SDK. `check` type-checks `DIR` with `tsc`, `mypy` and `go vet`. `run` answers one request from stdin, such as those in [examples/](examples). A server at a URL gets the token in `NAME_MCP_TOKEN`, if it's set.

### A server you're writing

Give the command that starts it instead of a URL:

```sh
flong generate -s bar="python bar/server.py"
```

## Library

```python
from flong import generate

files = generate("go", "orders", tools)  # {"client.go": ..., "types.go": ...}
```

TypeScript imports the same `generate` from `@holon-sh/flong`. Go and C link `libflong` from each [release](https://github.com/holon-sh/flong/releases), and Rust calls `flong::run`.

## Docs

[Quickstart](https://flong.holon.tools/docs/) · [Library](https://flong.holon.tools/docs/library/) · [Reference](https://flong.holon.tools/docs/reference/)

## License

[MIT](LICENSE).
