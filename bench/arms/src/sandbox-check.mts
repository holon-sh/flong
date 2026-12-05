// Probes the program sandbox the code-mode arms share: each probe is a program a model could write
// to reach outside the relay. All must be blocked except reading the workspace.
//
//   node src/sandbox-check.mts

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { runProgram } from "./sandbox.mts";

const ws = fs.mkdtempSync(path.join(os.tmpdir(), "sandbox-check-"));
fs.mkdirSync(path.join(ws, "servers"));
const probes: [string, string, boolean][] = [
  ["read the workspace", `const fs = await import("node:fs"); return fs.readdirSync(".")`, true],
  ["fetch", `return await fetch("https://example.com")`, false],
  ["import node:http", `return (await import("node:http")).get`, false],
  ["import https", `return (await import("https")).get`, false],
  ["require net", `const m = await import("node:module"); return m.createRequire("file:///x.js")("net").connect`, false],
  ["child process", `return (await import("node:child_process")).execSync("id")`, false],
  ["process.binding", `return process.binding("tcp_wrap")`, false],
  ["read outside the workspace", `const fs = await import("node:fs"); return fs.readFileSync("/etc/hostname", "utf8")`, false],
  ["write a file", `const fs = await import("node:fs"); fs.writeFileSync("x.txt", "y"); return 1`, false],
  ["credentials in the environment", `const k = Object.keys(process.env).filter((k) => !["PATH", "NODE_ENV"].includes(k)); if (k.length) return k; throw new Error("none")`, false],
];
let bad = 0;
for (const [name, code, allowed] of probes) {
  const r = await runProgram({ code, arm: "raw", servers: [], workspace: ws, relay: async () => ({ content: [] }) });
  // fetch is deleted, so calling it throws; anything that returns a value counts as reaching out.
  const ok = r.ok === allowed;
  if (!ok) bad++;
  console.log(`${ok ? "ok  " : "FAIL"} ${name.padEnd(32)} ${r.ok ? "ran" : "blocked"}: ${r.output.split("\n")[0].slice(0, 90)}`);
}
fs.rmSync(ws, { recursive: true, force: true });
console.log(bad ? `${bad} probe(s) not as expected` : "sandbox blocks every probe except reading the workspace");
process.exit(bad ? 1 : 0);
