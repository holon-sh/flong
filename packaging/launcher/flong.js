#!/usr/bin/env node
const { spawn } = require("node:child_process");

const platform = `@holon-sh/flong-${process.platform}-${process.arch}`;
let binary;
try {
  binary = require.resolve(`${platform}/flong`);
} catch {
  console.error(`flong: ${platform} is not installed; flong runs on macOS and Linux, on arm64 and x64`);
  process.exit(2);
}
const child = spawn(binary, process.argv.slice(2), { stdio: "inherit" });
for (const signal of ["SIGHUP", "SIGINT", "SIGTERM"]) process.on(signal, () => child.kill(signal));
child.on("error", (error) => {
  console.error(`flong: ${error.message}`);
  process.exit(2);
});
child.on("exit", (status, signal) => {
  process.exitCode = status;
  if (signal) {
    process.removeAllListeners(signal);
    process.kill(process.pid, signal);
  }
});
