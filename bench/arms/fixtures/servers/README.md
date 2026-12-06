# Real tool lists

The `tools` array each server returned from `tools/list`, as the benchmark's raw JSON arm wrote it to `servers/<name>/tools.json`: the 19 keyless MCP-Atlas servers and MCPMark's PostgreSQL server (`postgres`); `filesystem` is MCP-Atlas's. Generate a client from one with:

    jq -c '{generate: {target: "python", name: "wikipedia", tools: .}}' wikipedia.json | flong run
