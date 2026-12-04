// The shop as a real MCP server (low-level SDK Server), plus an in-process
// client connected over the SDK's in-memory transport. Each benchmark run gets
// its own fresh Db and call log.

import { Server } from "@modelcontextprotocol/sdk/server/index.js";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { InMemoryTransport } from "@modelcontextprotocol/sdk/inMemory.js";
import { StreamableHTTPServerTransport } from "@modelcontextprotocol/sdk/server/streamableHttp.js";
import http from "node:http";
import { CallToolRequestSchema, ListToolsRequestSchema } from "@modelcontextprotocol/sdk/types.js";
import { seed, type Db } from "./data.mts";
import type { CallRecord } from "./shop.mts";
import { SUITES, type Suite } from "./suites.mts";

export function makeServer(db: Db, log: CallRecord[], suite: Suite = "standard") {
  const { published, callTool } = SUITES[suite];
  const server = new Server({ name: "shop", version: "1.0.0" }, { capabilities: { tools: {} } });
  server.setRequestHandler(ListToolsRequestSchema, async () => ({ tools: published }));
  server.setRequestHandler(CallToolRequestSchema, async req => callTool(db, log, req.params.name, req.params.arguments) as any);
  return server;
}

export interface Session { db: Db; log: CallRecord[]; client: Client; url: string; close(): Promise<void> }

// One shop per episode, reachable in-process (client) and, for programs in other
// languages, over stateless Streamable HTTP on localhost (url).
export async function openSession(suite: Suite = "standard"): Promise<Session> {
  const db = seed(), log: CallRecord[] = [];
  const server = makeServer(db, log, suite);
  const [a, b] = InMemoryTransport.createLinkedPair();
  const client = new Client({ name: "bench", version: "1.0.0" });
  await Promise.all([server.connect(a), client.connect(b)]);
  await client.listTools();
  const web = http.createServer(async (req, res) => {
    const perRequest = makeServer(db, log, suite);
    const transport = new StreamableHTTPServerTransport({ sessionIdGenerator: undefined, enableJsonResponse: true });
    res.on("close", () => { void transport.close(); void perRequest.close(); });
    await perRequest.connect(transport);
    await transport.handleRequest(req, res);
  });
  await new Promise<void>(resolve => web.listen(0, "127.0.0.1", resolve));
  const url = `http://127.0.0.1:${(web.address() as { port: number }).port}/mcp`;
  return { db, log, client, url, close: async () => { await client.close(); await server.close(); await new Promise(resolve => web.close(resolve)); } };
}
