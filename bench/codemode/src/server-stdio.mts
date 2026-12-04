// Serves the shop over stdio, so `flong generate -s shop="node src/server-stdio.mts"` can read it.
import { StdioServerTransport } from "@modelcontextprotocol/sdk/server/stdio.js";
import { seed } from "./data.mts";
import { makeServer } from "./server.mts";

await makeServer(seed(), [], process.env.SUITE === "hard" ? "hard" : "standard").connect(new StdioServerTransport());
