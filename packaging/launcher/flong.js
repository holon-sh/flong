#!/usr/bin/env node
const { spawnSync } = require("node:child_process");

const platform = `@holon-sh/flong-${process.platform}-${process.arch}`;
let binary;
try {
  binary = require.resolve(`${platform}/flong`);
} catch {
  console.error(`flong: ${platform} is not installed; flong runs on macOS and Linux, on arm64 and x64`);
  process.exit(2);
}
const child = spawnSync(binary, process.argv.slice(2), { stdio: "inherit" });
if (child.error) {
  console.error(`flong: ${child.error.message}`);
  process.exit(2);
}
if (child.signal) process.kill(process.pid, child.signal);
process.exitCode = child.status;
