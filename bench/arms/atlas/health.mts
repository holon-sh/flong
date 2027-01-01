// Which keyless MCP-Atlas tools do not work from this machine: real calls, one tool per server, and no model.
//
//   node atlas/health.mts <broken.json out>
//
// The calls are MCP-Atlas's own health check (services/mcp_eval/test_servers.py, TEST_CALLS), one per keyless
// server, judged by its rule: a call fails when it throws, is an error, takes over 60 seconds, or comes back empty
// ("[]", "{}", no results). A call that fails is made again, up to three times in all and five seconds apart, and
// the tool is broken when all three fail: one whois lookup in ten timed out here and the next went through.
// Three more calls cover the rest of whois, whose tools the pilot machine could not reach (port 43). The weather
// server does not start in the sandbox image, so its tools are always on the list.
// atlas/prepare.py leaves out a task whose reference solution calls a tool listed here.

import fs from "node:fs";
import { allServers } from "../src/bench-atlas.mts";
import { connect, type Connected } from "../src/servers.mts";

const out = process.argv[2];
if (!out) { console.error("usage: node atlas/health.mts <broken.json out>"); process.exit(2); }
const CALLS: [string, string, Record<string, unknown>][] = [
  ["arxiv", "search_papers", { query: "machine learning", max_results: 1 }],
  ["calculator", "calculate", { expression: "2 + 2" }],
  ["cli-mcp-server", "run_command", { command: "ls /data" }],
  ["clinicaltrialsgov-mcp-server", "clinicaltrials_list_studies", { query: { term: "diabetes" }, pageSize: 1 }],
  ["context7", "resolve-library-id", { libraryName: "react" }],
  ["ddg-search", "search", { query: "python programming" }],
  ["desktop-commander", "list_directory", { path: "/data" }],
  ["fetch", "fetch", { url: "https://httpbin.org/get" }],
  ["filesystem", "directory_tree", { path: "/data" }],
  ["git", "git_status", { repo_path: "/data/repos/mcp-server-calculator" }],
  ["memory", "search_nodes", { query: "test" }],
  ["met-museum", "get-museum-object", { objectId: 32907 }],
  ["mcp-code-executor", "execute_code", { code: "print(1 + 1)" }],
  ["mcp-server-code-runner", "run-code", { languageId: "python", code: "print(1 + 1)" }],
  ["open-library", "get_book_by_title", { title: "Dune" }],
  ["osm-mcp-server", "geocode_address", { address: "New York City" }],
  ["pubmed", "search_pubmed_key_words", { key_words: "diabetes" }],
  ["whois", "whois_domain", { domain: "example.com" }],
  ["wikipedia", "search_wikipedia", { query: "python", limit: 1 }],
  // not in MCP-Atlas's check
  ["whois", "whois_tld", { tld: "com" }],
  ["whois", "whois_ip", { ip: "8.8.8.8" }],
  ["whois", "whois_as", { asn: "AS15169" }],
];
const WEATHER = ["find_weather_stations", "get_current_weather", "get_hourly_forecast", "get_local_time", "get_weather_alerts", "get_weather_forecast"].map((t) => `weather_${t}`);

const prepared = await allServers.prepare({ id: "health", prompt: "" } as any, "health");
const open = new Map<string, Connected>();
const results: Record<string, { ok: boolean; attempts: number; ms: number; preview: string }> = {};
// One call, judged by MCP-Atlas's rule.
const attempt = async (server: string, tool: string, args: Record<string, unknown>) => {
  try {
    if (!open.has(server)) open.set(server, await connect(prepared.servers.find((s) => s.name === server)!));
    const call = open.get(server)!.client.callTool({ name: tool, arguments: args }) as Promise<any>;
    const r = await Promise.race([call, new Promise<never>((_, no) => setTimeout(() => no(new Error("no answer within 60 seconds")), 60_000))]);
    const text = (r.content ?? []).map((p: any) => (p.type === "text" ? p.text : "")).join("\n"), compact = text.replace(/\s+/g, "").replace(/\\"/g, '"');
    const empty = server !== "memory" && (["[]", "{}", ""].includes(compact) || compact.includes('"results":[]') || compact.includes("Noresultswerefound"));
    return { ok: !r.isError && !text.startsWith("Error:") && !empty, preview: text.replace(/\s+/g, " ").trim().slice(0, 140) };
  } catch (e) {
    return { ok: false, preview: `threw: ${String((e as Error).message).split("\n")[0].slice(0, 140)}` };
  }
};
try {
  for (const [server, tool, args] of CALLS) {
    const name = `${server}_${tool}`;
    let last = { ok: false, preview: "" }, attempts = 0, began = 0;
    while (!last.ok && attempts < 3) {
      if (attempts++) await new Promise((r) => setTimeout(r, 5_000));
      began = Date.now();
      last = await attempt(server, tool, args);
    }
    results[name] = { ok: last.ok, attempts, ms: Date.now() - began, preview: last.preview };
    console.log(`${last.ok ? "ok    " : "BROKEN"} ${name} (${attempts > 1 ? `${attempts} attempts, ` : ""}${results[name].ms} ms): ${last.preview}`);
  }
} finally {
  for (const c of open.values()) await c.close().catch(() => {});
  await prepared.cleanup();
}
const broken = [...WEATHER, ...Object.entries(results).filter(([, r]) => !r.ok).map(([name]) => name)];
fs.writeFileSync(out, JSON.stringify({ about: "Keyless MCP-Atlas tools that do not work from this machine (atlas/health.mts). The weather server does not start in the sandbox image.", broken, results }, null, 1) + "\n");
console.log(`${broken.length} tools broken here: ${broken.join(", ")}`);
process.exit(0);
