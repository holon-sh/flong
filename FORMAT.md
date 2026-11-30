# Requests and answers

`typ.wasm` is a WASI preview 1 command. It reads one JSON request from stdin, writes one answer to stdout and exits. It needs only stdin, stdout and stderr from its host, and reads no arguments, files or clock.

| Exit | Meaning | Output |
|---|---|---|
| 0 | answered | the answer on stdout |
| 1 | refused | on stdout, the rule the request broke |
| anything else | typ or its host failed | on stderr, what failed |

A request is a JSON object with one member: a function's name, whose value is the function's argument. A request that is not JSON, names more than one function, has a member this page does not list, lacks a required member, or gives a member a type this page does not allow is refused with `malformed request at byte N`, where N is the offset at which reading stopped. An absent member is empty: `""`, `[]`, `{}`, an Identity with empty members, or no schema. `null` is allowed only where a type says so, and is also empty.

Each request in [examples/](examples) is recorded with what typ writes: `NAME.answer` when it answers, `NAME.refusal` when it refuses.

## Functions

| Function | Argument | Answer |
|---|---|---|
| `parse_metadata` | Metadata | nothing, when the document follows the rules below |
| `check_tools` | array of Tool, or null | nothing, when each tool's name and schemas follow the rules below; names need not be unique |
| `same_contract` | array of two Contracts | `true` when the contracts are equal once annotations (`description`, `title`, `$comment`, `examples`) are removed and `required`, `enum` and `type` are sorted; otherwise `false` |
| `changes` | Changes | array of strings, one for each way the published document breaks callers of the expected one |
| `generate` | Generate | object of file names to file contents, when the contracts follow the rules below and every schema can be typed |

| Changes member | Type | |
|---|---|---|
| `expected` | Metadata | required |
| `published` | Metadata, or null | null when nothing is published |

`changes` answers `[]` when nothing breaks. Its strings are `no published contract`, `identity N@V expected, N@V published`, `tool NAME removed`, `tool NAME input changed`, `tool NAME output changed`, `resource URI removed`, `resource URI contents changed`, `event NAME removed`, `event NAME arguments changed` and `event NAME data changed`.

## Objects

Identity names and versions are nonempty. Tool names are MCP names: 1 to 1024 bytes, without NUL, CR or LF. Within a contract, tool names, resource URIs and event names are unique and nonempty. A schema member takes any JSON value, and the value must be a JSON Schema object. The input schemas of tools and events must have `"type": "object"`; for a tool, the last member named `type` in any letter case counts. To be typed, a schema nests at most 128 levels, every subschema is an object or a boolean, and every `$ref` resolves within its own schema.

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

| Target | Files | Runtime the files import |
|---|---|---|
| node | `index.mjs`, `index.d.mts` | npm `holon-sh` |
| browser | `index.mjs`, `index.d.mts` | npm `holon-ui` |
| python | `__init__.py`, and `_own.py` with `own_tools` | PyPI `holon-sh` |
| go | `types.go`, `clients.go`, in package `holon` | Go module `github.com/holon-sh/sdk-go` |

Every file starts with the line `// holon-generated-apps-v1 app=APP`, or `# holon-generated-apps-v1 app=APP` in Python.
