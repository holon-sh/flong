# flong

<img src=".github/flong.svg" width="100" alt="The letter f cut out of a block, beside a solid letter l">

`flong` generates type-safe clients for [MCP servers](https://modelcontextprotocol.io/docs/learn/server-concepts), in Python, TypeScript and Go. A generated client calls its server through the language's official MCP SDK.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/benchmark-dark.svg">
    <img src=".github/benchmark-light.svg" width="720" alt="Bar chart of the time each tool takes to generate a client: flong 12 ms, mcporter 205 ms, TanStack AI 266 ms, mcp-client-gen 1,688 ms, mcpygen 2,414 ms.">
  </picture>
</p>

<p align="center">
  <i>Generating a client for a 100-tool MCP server on localhost.</i>
</p>

## Install

```sh
npx @holon-sh/flong  # npm
uvx flong            # PyPI
```

Each [release](https://github.com/holon-sh/flong/releases) has the binary and the C library for macOS and Linux, on arm64 and x64.

## Example

### Types

In a project whose `pyproject.toml`, `package.json` or `go.mod` depends on the official MCP SDK, generate the typed clients, then type-check the calls to them. This example uses the public [Hugging Face](https://huggingface.co/docs/hub/en/hf-mcp-server) MCP server.

```sh
flong generate -s huggingface=https://huggingface.co/mcp
flong check
```

Call the server. A wrong tool name or argument is a type error.

<details open>
<summary><h4>Python</h4></summary>

```python
from mcp import Client

from clients.huggingface import Huggingface


async def main(client: Client) -> None:
    huggingface = Huggingface(client)

    await huggingface.hub_repo_search(query="llama")

    await huggingface.hub_repo_search(limit="3")
    # error: Argument "limit" to "hub_repo_search" of "Huggingface" has incompatible type "str"; expected "float"  [arg-type]

    await huggingface.hub_repo_details()
    # error: Missing named argument "repo_ids" for "hub_repo_details" of "Huggingface"  [call-arg]

    await huggingface.hub_search(query="llama")
    # error: "Huggingface" has no attribute "hub_search"; maybe "hub_repo_search"?  [attr-defined]
```

</details>

<details open>
<summary><h4>TypeScript</h4></summary>

```ts
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { client } from "./clients/huggingface/index.mjs";

export async function main(mcp: Client) {
  const huggingface = client(mcp);

  await huggingface.hub_repo_search({ query: "llama" });

  await huggingface.hub_repo_search({ limit: "3" });
  // error TS2322: Type 'string' is not assignable to type 'number'.

  await huggingface.hub_repo_details();
  // error TS2554: Expected 1 arguments, but got 0.

  await huggingface.hub_search({ query: "llama" });
  // error TS2339: Property 'hub_search' does not exist on type 'Client<{ [x: string]: unknown; content: ({ type: "text"; text: string; annotations?: { audience?: ("user" | "assistant")[] | undefined; priority?: number | undefined; lastModified?: string | undefined; } | undefined; _meta?: Record<...> | undefined; } | { ...; } | { ...; } | { ...; } | { ...; })[]; _meta?: { ...; } ...'.
}
```

</details>

<details open>
<summary><h4>Go</h4></summary>

```go
import "example.com/app/clients/huggingface"

func search(ctx context.Context, session *mcp.ClientSession, query string) {
	client := huggingface.Client{Caller: session}

	client.HubRepoSearch(ctx, huggingface.HubRepoSearchInput{Query: &query})

	client.HubRepoSearch(ctx, huggingface.HubRepoSearchInput{Limit: &query})
	// cannot use &query (value of type *string) as *"encoding/json".Number value in struct literal

	client.HubSearch(ctx, huggingface.HubRepoSearchInput{Query: &query})
	// client.HubSearch undefined (type huggingface.Client has no field or method HubSearch)
}
```

</details>

### Development Servers

Let's say you have a server that you're still developing.

```python
# bar/server.py
from mcp.server import MCPServer

server = MCPServer("bar")


@server.tool()
def greet(name: str) -> str:
    return f"hello {name}"


if __name__ == "__main__":
    server.run()
```

Pass the command that starts it with `-s`.

```sh
flong generate -s bar="python bar/server.py"
flong check
```

<details open>
<summary><h4>Python</h4></summary>

```python
from mcp import Client

from clients.bar import Bar


async def main(client: Client) -> None:
    bar = Bar(client)

    greeting = await bar.greet(name="world")
    greeting["result"]

    await bar.greet(name=1)
    # error: Argument "name" to "greet" of "Bar" has incompatible type "int"; expected "str"  [arg-type]

    await bar.hello(name="world")
    # error: "Bar" has no attribute "hello"  [attr-defined]

    greeting["text"]
    # error: TypedDict "OutputGreetOutput" has no key "text"  [typeddict-item]
```

</details>

<details open>
<summary><h4>TypeScript</h4></summary>

```ts
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { client } from "./clients/bar/index.mjs";

export async function main(mcp: Client) {
  const bar = client(mcp);

  const greeting = await bar.greet({ name: "world" });
  greeting.result;

  await bar.greet({ name: 1 });
  // error TS2322: Type 'number' is not assignable to type 'string'.

  await bar.hello({ name: "world" });
  // error TS2339: Property 'hello' does not exist on type 'Client<{ [x: string]: unknown; content: ({ type: "text"; text: string; annotations?: { audience?: ("user" | "assistant")[] | undefined; priority?: number | undefined; lastModified?: string | undefined; } | undefined; _meta?: Record<...> | undefined; } | { ...; } | { ...; } | { ...; } | { ...; })[]; _meta?: { ...; } ...'.

  greeting.text;
  // error TS2339: Property 'text' does not exist on type 'OutputGreetOutput'.
}
```

</details>

<details open>
<summary><h4>Go</h4></summary>

```go
import "example.com/app/clients/bar"

func greet(ctx context.Context, session *mcp.ClientSession) {
	client := bar.Client{Caller: session}

	greeting, _ := client.Greet(ctx, bar.GreetInput{Name: "world"})
	_ = greeting.Result

	client.Greet(ctx, bar.GreetInput{Name: 1})
	// cannot use 1 (untyped int constant) as string value in struct literal

	client.Hello(ctx, bar.GreetInput{Name: "world"})
	// client.Hello undefined (type bar.Client has no field or method Hello)

	_ = greeting.Text
	// greeting.Text undefined (type bar.GreetOutput has no field or method Text)
}
```

</details>

### Tokens

A server that requires a token gets it from the environment, as `NAME_MCP_TOKEN`.

```sh
DOCS_MCP_TOKEN=... flong generate -s docs=https://mcp.example.com/mcp
```

## Reference

```
flong generate [DIR] -s NAME=SERVER [-s NAME=SERVER]...
flong check [DIR]
flong run
```

`generate` writes one client for each `SERVER`, an HTTP URL or a shell command, to `DIR/clients/NAME`, with each `-` in `NAME` as `_`. `check` runs the project's own `mypy`, `tsc` or `go vet`. `run` answers one request from stdin, such as those in [examples/](examples).

```sh
flong run < examples/generate-go.json
```

## Library

A request is the same JSON in every language. Rust calls `flong::run`. A language that calls C links `libflong-<target>.a` and includes `flong.h`. On Linux it links with glibc, which may be static.

```c
#include "flong.h"

flong_outcome outcome = flong_run(request, strlen(request));
if (outcome.status == FLONG_ANSWERED) fwrite(outcome.text, 1, outcome.length, stdout);
flong_free(outcome);
```

| Status | `text` |
|---|---|
| `FLONG_ANSWERED` | the answer |
| `FLONG_REFUSED` | the rule that the language, the name or a tool breaks |
| `FLONG_FAILED` | why flong could not answer, such as a panic |
