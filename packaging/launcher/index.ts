import { readFileSync } from "node:fs";

export type Target = "typescript" | "python" | "go";

export interface Finding {
  readonly rule: string;
  readonly tool: string;
  readonly message: string;
  readonly spec: string;
}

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

/** No tool gets a Python or Go method whose name is in `reserved`. With `structured`, a tool whose output is a single string field answers its structured content too, not its whole result. */
export function generate(
  target: Target,
  name: string,
  tools: readonly object[],
  reserved: readonly string[] = [],
  structured = false,
): Record<string, string> {
  return JSON.parse(answer({ generate: { target, name, tools, reserved, structured } }));
}
