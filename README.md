<p align="center"><img src=".github/flong.svg" width="96" alt="The letter f cut out of a block, beside a solid letter l"></p>

<h1 align="center">flong</h1>

<p align="center"><code>flong</code> provides type-safe, <a href="#check-a-server-against-the-mcp-specification">spec-checked</a> MCPs, <em>really fast</em>, and makes <a href="https://blog.cloudflare.com/code-mode/">code-mode</a> MCP agents <a href="https://holonlabs.ai/blog/code-mode-mcp-agents">cheaper and more reliable</a>.</p>

<p align="center">
<a href="https://github.com/holon-sh/flong/actions/workflows/ci.yml"><img src="https://github.com/holon-sh/flong/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
<a href="https://www.npmjs.com/package/@holon-sh/flong"><img src="https://img.shields.io/npm/v/@holon-sh/flong?logo=npm&color=CB3837" alt="npm"></a>
<a href="https://pypi.org/project/flong/"><img src="https://img.shields.io/pypi/v/flong?logo=pypi&logoColor=white&color=3775A9" alt="PyPI"></a>
<a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-green" alt="MIT License"></a>
</p>

<p align="center"><a href="https://flong.holon.tools">Try it in your browser</a> · <a href="https://flong.holon.tools/docs/">Docs</a> · <a href="https://flong.holon.tools/docs/library/">Library</a> · <a href="https://flong.holon.tools/docs/reference/">Reference</a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/benchmark-dark.svg">
    <img src=".github/benchmark-light.svg" width="720" alt="Bar chart of the median time each tool takes to write a client: holon-sh/flong 12 ms, openclaw/mcporter 205 ms, tanstack/ai 266 ms.">
  </picture>
</p>

<p align="center">
  <i>Median time to write a client for one MCP server with 100 tools.</i>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/typecheck-dark.gif">
  <img src=".github/typecheck-light.gif" alt="An editor connecting to Hugging Face's MCP server with the official SDK, in Python, then TypeScript. In each, completion lists the server's tools, then passing one repository ID to hub_repo_details as a string, and calling a misspelled hub_search, are underlined with what mypy and tsc say of them: in TypeScript, Type 'string' is not assignable to type 'string[]', and Property 'hub_search' does not exist.">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/flong-check-dark.gif">
  <img src=".github/flong-check-light.gif" alt="A terminal runs flong check -s huggingface=https://huggingface.co/mcp. While flong lists the server's tools, a spinner turns; then it warns that hub_repo_details has no outputSchema and that hf_fs's parameter operations has no description, each with a link to its section of the MCP specification, and counts 3 tools and 2 findings. Command-clicking the first link opens a browser at outputSchema, an optional JSON Schema object defining the structure of the tool's output returned in the structuredContent field of a CallToolResult, and beside it hub_repo_details as the server lists it: a name, a description and an inputSchema, with outputSchema missing.">
</picture>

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

async with Client("https://huggingface.co/mcp") as client:
    huggingface = Huggingface(client)
    await huggingface.hub_repo_details(repo_ids=["openai/gpt-oss-120b"])

    await huggingface.hub_repo_details(repo_ids="openai/gpt-oss-120b")
    # error: Argument "repo_ids" to "hub_repo_details" of "Huggingface" has incompatible type "str"; expected "list[str]"  [arg-type]
```

### TypeScript

```ts
import { Client, StreamableHTTPClientTransport } from "@modelcontextprotocol/client";
import { client } from "./clients/huggingface/index.mjs";

const mcp = new Client({ name: "app", version: "1.0.0" });
await mcp.connect(new StreamableHTTPClientTransport(new URL("https://huggingface.co/mcp")));

const huggingface = client(mcp);
await huggingface.hub_repo_details({ repo_ids: ["openai/gpt-oss-120b"] });

await huggingface.hub_search({ query: "llama" });
// error TS2339: Property 'hub_search' does not exist on type 'Client'.
```

## Usage

```
flong generate [DIR] [--strict] -s [NAME=]SERVER [-s [NAME=]SERVER]...
flong check [DIR]
flong check -s [NAME=]SERVER [-s [NAME=]SERVER]...
flong run
```

### Check a server against the MCP specification

`check -s` prints what each tool leaves out that the [MCP specification](https://modelcontextprotocol.io/specification/2025-11-25/schema#tool) asks for, with a link to its section:

```sh
flong check -s huggingface=https://huggingface.co/mcp
```

```
huggingface: hub_repo_details: has no outputSchema; see https://modelcontextprotocol.io/specification/2025-11-25/schema#tool-outputschema
huggingface: hf_fs: parameter operations has no description; see https://modelcontextprotocol.io/specification/2025-11-25/schema#tool-inputschema
```

### A server whose tools are broken

Some servers list a tool twice, or give a schema a `$ref` to a definition it leaves out. `generate` still writes a client: it keeps the last tool of each name, and types a reference to nothing as loosely as the keywords beside it allow, so `{"$ref": "#/$defs/Event"}` is `unknown` and `{"$ref": "#/$defs/Settings", "type": "object"}` is `{ [key: string]: unknown }`. It warns of each one, naming the tool:

```
warning: onesignal: create_custom_events: inputSchema refers to #/$defs/CustomEventInput, which it does not define; see https://modelcontextprotocol.io/specification/2025-11-25/schema#tool-inputschema
```

`check` reports the same findings, by the rules `distinct-name` and `resolved-reference`. In CI, `generate --strict` fails on them instead.

### A server whose tools would share a method

A Python or Go method is named from its tool's name alone: `get-order` is `get_order` in Python and `GetOrder` in Go, whatever else the server lists. Where two tools would get the same method, as `get-order` and `get_order` would, `generate` writes a method for neither, and none for a tool whose method would be `Caller` or `Outputs`, names the client uses itself. So a tool the server adds can take a method away, which the type checker reports, and never changes which tool a method calls. In TypeScript every tool has its key, its exact name. The [library](#library)'s `generate` also takes method names to keep free, as the target language spells them: `generate("python", "orders", tools, reserved=["tasks"])` writes no method for a tool named `tasks`.

A tool without a method keeps its place in `TOOLS` (Go: `Tools`), and has no types named after the method: no `Inputs` or `Outputs` entry in Python, no `Input` or `Output` type in Go. Calling it needs nothing more of the generated client: call it by the server's name for it on the SDK client you gave the generated one, which in Go is also the client's `Caller` field.

```python
result = await client.call_tool("get-order", {"id": "1"})
```

```go
result, err := session.CallTool(ctx, &mcp.CallToolParams{Name: "get-order", Arguments: map[string]any{"id": "1"}})
```

That answers the SDK's result as it is: a failed tool sets `is_error` (Go: `IsError`) on it, where a method raises `ToolError` (Go: returns an `*Error`).

### A field that takes only the strings its schema lists

In TypeScript and Python such a field has a type of those strings. In Go it has a type of its own, which is not a `string`, and a variable for each of them:

```go
if order.Status == orders.GetOrderOutputStatus_open {
```

So a program stops compiling once the server renames the string it looks for. A variable's name ends in its string, with the code of each character that a Go name cannot have: `_in__2d_progress` for `in-progress`. `UnmarshalText` makes a value from text, and refuses a string that the schema does not list, as a call does when a result has one.

### A server you're writing

Give the command that starts it instead of a URL:

```sh
flong generate -s "python bar/server.py"
flong check -s "python bar/server.py"
```

## Library

### Python

```python
from flong import check, generate

files = generate("go", "orders", tools)  # {"client.go": ..., "types.go": ...}
findings = check(tools)  # [Finding(rule="output-schema", tool="get_order", message="get_order: has no outputSchema", spec="https://modelcontextprotocol.io/..."), ...]
```

### TypeScript

```ts
import { check, generate } from "@holon-sh/flong";

const files = generate("go", "orders", tools); // { "client.go": ..., "types.go": ... }
const findings = check(tools); // [{ rule: "output-schema", tool: "get_order", message: "get_order: has no outputSchema", spec: "https://modelcontextprotocol.io/..." }, ...]
```
