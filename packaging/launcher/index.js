const { readFileSync } = require("node:fs");

const musl = process.platform === "linux" && readFileSync("/proc/self/maps").includes("/ld-musl-");
const run = require(`@holon-sh/flong-${process.platform}-${process.arch}/${musl ? "musl" : "flong"}.node`);

class Refused extends Error {
  name = "Refused";
}

const answer = (request) => {
  const [status, text] = run(Buffer.from(JSON.stringify(request)));
  if (status === 0) return text;
  throw status === 1 ? new Refused(text) : new Error(`flong: ${text}`);
};

exports.Refused = Refused;
exports.check = (tools) => void answer({ check: tools });
exports.generate = (target, name, tools) => JSON.parse(answer({ generate: { target, name, tools } }));
