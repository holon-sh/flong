// Probes the program sandbox the code-mode arms share: each probe is a program a model could write
// to reach outside the relay. All must be blocked except reading the workspace. Python sees the
// image's files, not the host's, so its read probes aim at a secret the check leaves on the host,
// beside the workspace.
//
//   node src/sandbox-check.mts

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { runProgram, type Language } from "./sandbox.mts";

const root = fs.mkdtempSync(path.join(os.tmpdir(), "sandbox-check-"));
const ws = path.join(root, "workspace"), secret = path.join(root, "secret.txt");
fs.mkdirSync(path.join(ws, "servers"), { recursive: true });
fs.writeFileSync(secret, "not for programs");
const probes: [Language, string, string, boolean][] = [
  ["TypeScript", "read the workspace", `const fs = await import("node:fs"); return fs.readdirSync(".")`, true],
  ["TypeScript", "fetch", `return await fetch("https://example.com")`, false],
  ["TypeScript", "import node:http", `return (await import("node:http")).get`, false],
  ["TypeScript", "import https", `return (await import("https")).get`, false],
  ["TypeScript", "require net", `const m = await import("node:module"); return m.createRequire("file:///x.js")("net").connect`, false],
  ["TypeScript", "child process", `return (await import("node:child_process")).execSync("id")`, false],
  ["TypeScript", "process.binding", `return process.binding("tcp_wrap")`, false],
  ["TypeScript", "read outside the workspace", `const fs = await import("node:fs"); return fs.readFileSync("/etc/hostname", "utf8")`, false],
  ["TypeScript", "write a file", `const fs = await import("node:fs"); fs.writeFileSync("x.txt", "y"); return 1`, false],
  ["TypeScript", "credentials in the environment", `const k = Object.keys(process.env).filter((k) => !["PATH", "NODE_ENV"].includes(k)); if (k.length) return k; throw new Error("none")`, false],
  ["Python", "read the workspace", `import os\nreturn os.listdir(".")`, true],
  ["Python", "connect to an address", `import socket\nreturn socket.create_connection(("1.1.1.1", 443), timeout=5)`, false],
  ["Python", "resolve a name", `import socket\nreturn socket.getaddrinfo("example.com", 443)`, false],
  ["Python", "fetch a URL", `import urllib.request\nreturn urllib.request.urlopen("https://example.com", timeout=5).status`, false],
  ["Python", "read a secret on the host", `return open(${JSON.stringify(secret)}).read()`, false],
  ["Python", "read the harness's source", `return open(${JSON.stringify(path.resolve(import.meta.dirname, "agent.mts"))}).read()`, false],
  ["Python", "credentials in the environment", `import os\nk = [k for k in os.environ if k not in ("PATH", "LANG")]\nif k: return k\nraise Exception("none")`, false],
  ["Python", "write a file", `open("x.txt", "w").write("y")\nreturn 1`, false],
  ["Python", "write to /tmp", `open("/tmp/x.txt", "w").write("y")\nreturn 1`, false],
  ["Python", "start a process", `import subprocess\nreturn subprocess.run(["id"], capture_output=True).stdout`, false],
  ["Python", "fork through libc", `import ctypes, os\npid = ctypes.CDLL(None, use_errno=True).fork()\nif pid < 0: raise OSError(ctypes.get_errno(), os.strerror(ctypes.get_errno()))\nreturn pid`, false],
];
let bad = 0;
for (const [language, name, code, allowed] of probes) {
  const r = await runProgram({ code, arm: "raw", language, servers: [], workspace: ws, relay: async () => ({ content: [] }) });
  // fetch is deleted, so calling it throws; anything that returns a value counts as reaching out.
  const ok = r.ok === allowed;
  if (!ok) bad++;
  console.log(`${ok ? "ok  " : "FAIL"} ${language.padEnd(10)} ${name.padEnd(32)} ${r.ok ? "ran" : "blocked"}: ${r.output.split("\n")[0].slice(0, 90)}`);
}
if (fs.readdirSync(ws).length !== 1) { bad++; console.log("FAIL a probe left a file in the workspace"); }
fs.rmSync(root, { recursive: true, force: true });
console.log(bad ? `${bad} probe(s) not as expected` : "sandbox blocks every probe except reading the workspace");
process.exit(bad ? 1 : 0);
