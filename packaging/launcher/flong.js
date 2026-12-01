#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";

const platform = `@holon-sh/flong-${process.platform}-${process.arch}`;
let binary;
try {
  binary = createRequire(import.meta.url).resolve(`${platform}/flong`);
} catch {
  console.error(`flong: ${platform} is not installed; flong runs on macOS and Linux, on arm64 and x64`);
  process.exit(2);
}
const child = spawnSync(binary, process.argv.slice(2), { stdio: "inherit" });
if (child.error) throw child.error;
if (child.signal) process.kill(process.pid, child.signal);
process.exitCode = child.status;
