// The shop as a real MCP server (low-level SDK Server), plus an in-process
// client connected over the SDK's in-memory transport. Each benchmark run gets
// its own fresh Db and call log.

import { Server } from "@modelcontextprotocol/sdk/server/index.js";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { InMemoryTransport } from "@modelcontextprotocol/sdk/inMemory.js";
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

export interface Session { db: Db; log: CallRecord[]; client: Client; close(): Promise<void> }

export async function openSession(suite: Suite = "standard"): Promise<Session> {
  const db = seed(), log: CallRecord[] = [];
  const server = makeServer(db, log, suite);
  const [a, b] = InMemoryTransport.createLinkedPair();
  const client = new Client({ name: "bench", version: "1.0.0" });
  await Promise.all([server.connect(a), client.connect(b)]);
  await client.listTools();
  return { db, log, client, close: async () => { await client.close(); await server.close(); } };
}
