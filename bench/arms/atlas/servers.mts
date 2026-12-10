// Starts every MCP-Atlas server once inside a container of the sandbox image and lists its tools.
//
//   node atlas/servers.mts <container> <mcp_server_config.json> <stub-tools.json out>
//
// A server that needs no key is started as the adapter starts it (the config's command and environment): this
// resolves and caches its packages, so the image committed afterwards starts it without installing anything, and it
// shows which servers start on this machine. A server that needs a key (a ${NAME} in its entry) is started with a
// placeholder in place of each key, only to read its tool list: without its key the adapter serves such a server as
// a stub (src/bench-atlas.mts), with the tools written here. A keyed server that will not list its tools without a
// real key is reported, and has no stub (mongodb connects when it starts, and slack checks its token).
// A list the MCP SDK's client turns down (twelvedata's: two output schemas that are not objects) is read as the
// server sends it, and the server is named under "raw": the harness cannot connect to that server as it is.

import { spawn } from "node:child_process";
import fs from "node:fs";
import { BASE_ENV } from "../src/bench-atlas.mts";
import { connect } from "../src/servers.mts";

const [container, configFile, outFile] = process.argv.slice(2);
if (!outFile) { console.error("usage: node atlas/servers.mts <container> <mcp_server_config.json> <stub-tools.json out>"); process.exit(2); }
type Server = { command: string; args: string[]; env?: Record<string, string> };
const config: Record<string, Server> = JSON.parse(fs.readFileSync(configFile, "utf8")).mcpServers;
const keyed = (s: Server) => /\$\{\w+\}/.test(JSON.stringify(s));
// A connection string has to parse; every other key is a word.
const placeholder = (text: string) => text.replace(/\$\{(\w+)\}/g, (_, name) => (name === "MONGODB_CONNECTION_STRING" ? "mongodb://placeholder:placeholder@127.0.0.1:27017/placeholder" : "placeholder"));

const listed = async (name: string, s: Server) => {
  const env = Object.entries({ ...BASE_ENV, ...(s.env ?? {}) }).map(([k, v]) => `${k}=${v}`);
  const opening = connect({ name, command: "docker", args: ["exec", "-i", "-w", "/agent-environment", container, "env", "-i", ...env, s.command, ...s.args] });
  const conn = await Promise.race([opening, new Promise<never>((_, no) => setTimeout(() => no(new Error("no tool list within 180 seconds")), 180_000))]);
  await conn.close().catch(() => {});
  return conn.tools;
};

// The tool list as the server sends it, with no check of its shape.
const listedRaw = (s: Server) => new Promise<unknown[]>((yes, no) => {
  const env = Object.entries({ ...BASE_ENV, ...(s.env ?? {}) }).map(([k, v]) => `${k}=${v}`);
  const child = spawn("docker", ["exec", "-i", "-w", "/agent-environment", container, "env", "-i", ...env, s.command, ...s.args], { stdio: ["pipe", "pipe", "ignore"] });
  const send = (m: object) => child.stdin.write(JSON.stringify({ jsonrpc: "2.0", ...m }) + "\n");
  const tools: unknown[] = [];
  let buffer = "";
  const timer = setTimeout(() => { child.kill(); no(new Error("no tool list within 180 seconds")); }, 180_000);
  child.stdout.on("data", (d) => {
    buffer += d;
    for (let at = buffer.indexOf("\n"); at >= 0; at = buffer.indexOf("\n")) {
      const line = buffer.slice(0, at); buffer = buffer.slice(at + 1);
      let m: any; try { m = JSON.parse(line); } catch { continue; }
      if (m.id === 1) { send({ method: "notifications/initialized" }); send({ id: 2, method: "tools/list" }); }
      if (m.id === 2 && m.result) {
        tools.push(...m.result.tools);
        if (m.result.nextCursor) send({ id: 2, method: "tools/list", params: { cursor: m.result.nextCursor } });
        else { clearTimeout(timer); child.kill(); yes(tools); }
      }
      if (m.id === 2 && m.error) { clearTimeout(timer); child.kill(); no(new Error(m.error.message)); }
    }
  });
  child.on("close", () => { clearTimeout(timer); no(new Error("the server ended without a tool list")); });
  send({ id: 1, method: "initialize", params: { protocolVersion: "2024-11-05", capabilities: {}, clientInfo: { name: "flong-arms-bench", version: "1" } } });
});

const stubs: Record<string, unknown[]> = {}, failed: Record<string, string> = {}, raw: string[] = [];
for (const [name, entry] of Object.entries(config)) {
  const needsKey = keyed(entry);
  const s: Server = needsKey ? JSON.parse(placeholder(JSON.stringify(entry))) : entry;
  try {
    let tools: unknown[];
    try { tools = await listed(name, s); } catch (e) {
      if (!needsKey || !String((e as Error).message).includes("invalid_")) throw e;
      tools = await listedRaw(s); raw.push(name);
    }
    if (needsKey) stubs[name] = tools;
    console.log(`${needsKey ? "keyed  " : "keyless"} ${name}: ${tools.length} tools${raw.includes(name) ? " (read raw: the SDK client turns the list down)" : ""}`);
  } catch (e) {
    const why = String((e as Error).message).split("\n")[0].slice(0, 200);
    if (needsKey) failed[name] = why;
    console.log(`${needsKey ? "keyed  " : "keyless"} ${name}: DOES NOT START (${why})`);
  }
}
// One server a line.
const about = "Tool lists of MCP-Atlas's keyed servers, read from the sandbox image with placeholder keys (atlas/servers.mts). The adapter serves these servers as stubs.";
fs.writeFileSync(outFile, `{\n "about": ${JSON.stringify(about)},\n "servers": {\n${Object.entries(stubs).map(([name, tools]) => `  ${JSON.stringify(name)}: ${JSON.stringify(tools)}`).join(",\n")}\n },\n "raw": ${JSON.stringify(raw)},\n "failed": ${JSON.stringify(failed)}\n}\n`);
console.log(`stubs for ${Object.keys(stubs).length} keyed servers, ${Object.values(stubs).reduce((n, t) => n + t.length, 0)} tools; ${Object.keys(failed).length} keyed servers gave no tool list`);
process.exit(0);
