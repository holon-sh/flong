# Requests and answers

`typ.wasm` is a WASI preview 1 command. It reads one JSON request from stdin, writes one answer to stdout and exits. It reads no arguments, environment variables, files or clock.

| Exit | Meaning | Output |
|---|---|---|
| 0 | answered | the answer on stdout |
| 1 | refused | on stdout, the rule the request broke |
| other | typ or its host failed | on stderr, what failed |

A request is a JSON object with one member: a function's name, whose value is the function's argument. A request that is not JSON, has a member this page does not list, or gives a member a type this page does not allow is refused with `malformed request at byte N`, where N is the offset at which reading stopped. An absent member is empty: `""`, `[]`, `{}`, an Identity with empty members, or no schema. `null` is allowed only where a type says so, and is also empty.

Each request in [examples/](examples) is recorded with what typ writes: `NAME.answer` when it answers, `NAME.refusal` when it refuses.

## Functions

| Function | Argument | Answer |
|---|---|---|
| `parse_metadata` | Metadata | nothing, when the document follows the rules below |
| `check_tools` | array of Tool, or null | nothing, when every tool follows the rules below |
| `same_contract` | array of two Contracts | `true` when the contracts are equal once annotations (`description`, `title`, `$comment`, `examples`) are removed and `required`, `enum` and `type` are sorted; otherwise `false` |
| `changes` | Changes | array of strings, one for each way the published document breaks callers of the expected one |
| `generate` | Generate | object of file names to file contents |

| Changes member | Type | |
|---|---|---|
| `expected` | Metadata | required |
| `published` | Metadata, or null | null when nothing is published |

`changes` answers `[]` when nothing breaks. Its strings are `no published contract`, `identity N@V expected, N@V published`, `tool NAME removed`, `tool NAME input changed`, `tool NAME output changed`, `resource URI removed`, `resource URI contents changed`, `event NAME removed`, `event NAME arguments changed` and `event NAME data changed`.

## Objects

Identity names and versions are nonempty. Tool names are MCP names: 1 to 1024 bytes, without NUL, CR or LF. Within a contract, tool names, resource URIs and event names are unique and nonempty. Schemas are JSON Schema documents: each is an object, and the input schemas of tools and events have `"type": "object"`.

| Identity member | Type |
|---|---|
| `name` | string |
| `version` | string |

| Tool member | Type |
|---|---|
| `name` | string |
| `inputSchema` | schema |
| `outputSchema` | schema, optional |

| Resource member | Type |
|---|---|
| `uri` | string |
| `outputSchema` | schema |

| Event member | Type |
|---|---|
| `name` | string |
| `inputSchema` | schema |
| `payloadSchema` | schema |

| Contract member | Type |
|---|---|
| `tools` | array of Tool, or null |
| `resources` | array of Resource, or null |
| `events` | array of Event, or null |

| Metadata member | Type | |
|---|---|---|
| `identity` | Identity | |
| `schema` | Contract, or null | |
| `requires` | object of strings, or null | dependency alias to `sha256:` and 64 lowercase hex digits |

| Generate member | Type | |
|---|---|---|
| `target` | string | `node`, `browser`, `python` or `go` |
| `identity` | Identity | the app the client belongs to |
| `requires` | object of Identities, or null | dependency alias to that dependency's identity |
| `contracts` | object of Contracts, or null | dependency alias to that dependency's contract; one client each |
| `own` | string | the alias of the app's own client |
| `own_tools` | Contract, or null | the own app's tools, typed for a `node` or `python` client |
| `app` | string | written into the first line of every file |
| `endpoint` | string | what the `browser` client's `connect` opens, when `own` is set |

| Target | Files | Imports |
|---|---|---|
| node | `index.mjs`, `index.d.mts` | `holon-sh/runtime` |
| browser | `index.mjs`, `index.d.mts` | `holon-ui/runtime` |
| python | `__init__.py`, and `_own.py` with `own_tools` | `holon.client` |
| go | `types.go`, `clients.go`, in package `holon` | `github.com/holon-sh/sdk-go` |

Every file starts with the line `// holon-generated-apps-v1 app=APP`, or `# holon-generated-apps-v1 app=APP` in Python.
