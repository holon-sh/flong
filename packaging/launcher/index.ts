import { readFileSync } from "node:fs";

export type Target = "typescript" | "python" | "go";

export type Finding =
  | { rule: "parameter-description"; tool: string; parameter: string; spec: string }
  | { rule: "behavior-hints"; tool: string; spec: string }
  | { rule: "output-schema"; tool: string; spec: string }
  | { rule: "distinct-description"; tool: string; earlier: string; spec: string };

const musl = process.platform === "linux" && readFileSync("/proc/self/maps").includes("/ld-musl-");
const run: (request: Buffer) => [number, string] = require(
  `@holon-sh/flong-${process.platform}-${process.arch}/${musl ? "musl" : "flong"}.node`,
);

export class Refused extends Error {
  name = "Refused";
}

const answer = (request: object): string => {
  const [status, text] = run(Buffer.from(JSON.stringify(request)));
  if (status === 0) return text;
  throw status === 1 ? new Refused(text) : new Error(`flong: ${text}`);
};

export function check(tools: readonly object[]): Finding[] {
  return JSON.parse(answer({ check: tools }));
}

export function generate(target: Target, name: string, tools: readonly object[]): Record<string, string> {
  return JSON.parse(answer({ generate: { target, name, tools } }));
}
