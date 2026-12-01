import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { run, type Outcome } from "./flong.js";

const example = (name: string) => readFileSync(new URL(`../examples/${name}`, import.meta.url), "utf8");

for (const [request, outcome] of [
  ["generate-typescript.json", { kind: "answered", answer: example("generate-typescript.answer") }],
  ["malformed.json", { kind: "refused", reason: example("malformed.refusal") }],
] satisfies Array<[string, Outcome]>) test(`${request} is ${outcome.kind}`, () => assert.deepEqual(run(example(request)), outcome));
