// Calls the MCP-Atlas tools that atlas/prepare.py lists as broken in this network, one call each with the arguments
// of a reference trajectory where one uses the tool, and prints whether the call works. Run it before a study to
// see which tasks are runnable in the network the study runs in.
//
//   node src/probe-atlas-tools.mts

import fs from "node:fs";
import { allServers } from "./bench-atlas.mts";
import { connect } from "./servers.mts";

const ARGS: Record<string, Record<string, unknown>> = {
  get_current_weather: { location: "Washington, DC" }, get_weather_forecast: { location: "Washington, DC" },
  get_hourly_forecast: { location: "Washington, DC" }, get_weather_alerts: { location: "DC" },
  find_weather_stations: { location: "Washington, DC" }, get_local_time: { location: "Washington, DC" },
  whois_domain: { domain: "example.com" }, whois_tld: { tld: "com" }, whois_ip: { ip: "8.8.8.8" }, whois_as: { asn: "AS15169" },
  search: { query: "Model Context Protocol" }, search_wikipedia: { query: "Model Context Protocol" },
};
const SERVERS = ["weather", "whois", "ddg-search", "wikipedia"];

const prepared = await allServers.prepare({ id: "probe" } as any, "probe");
try {
  for (const spec of prepared.servers.filter((s: any) => SERVERS.includes(s.name))) {
    let s;
    try { s = await connect(spec as any); } catch (e) { console.log(`${spec.name}: does not start (${(e as Error).message.slice(0, 160)})`); continue; }
    for (const t of s.tools) {
      if (!(t.name in ARGS)) continue;
      const args = { ...ARGS[t.name] };
      // Fill a required argument the table names differently.
      for (const k of (t.inputSchema as any)?.required ?? []) if (!(k in args)) args[k] = Object.values(ARGS[t.name])[0];
      const started = Date.now();
      try {
        const r: any = await Promise.race([s.client.callTool({ name: t.name, arguments: args }), new Promise((_, no) => setTimeout(() => no(new Error("timeout 60s")), 60_000))]);
        const text = (r.content ?? []).filter((p: any) => p.type === "text").map((p: any) => p.text).join(" ").replace(/\s+/g, " ");
        console.log(`${spec.name}_${t.name}: ${r.isError ? "ERROR" : "ok"} in ${Date.now() - started} ms: ${text.slice(0, 160)}`);
      } catch (e) { console.log(`${spec.name}_${t.name}: THROWS in ${Date.now() - started} ms: ${(e as Error).message.slice(0, 160)}`); }
    }
    await s.close();
  }
} finally { await prepared.cleanup(); }
fs.writeSync(1, "");
process.exit(0);
