import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { run } from "./typ.js";

const examples = new URL("./examples/", import.meta.url);

for (const name of readdirSync(examples).filter(name => name.endsWith(".json"))) {
  test(`${name} gets its recorded outcome`, () => {
    const recorded = outcome => new URL(name.replace(/\.json$/, outcome), examples);
    const request = readFileSync(new URL(name, examples), "utf8");
    if (existsSync(recorded(".refusal"))) assert.throws(() => run(request), { message: readFileSync(recorded(".refusal"), "utf8") });
    else assert.equal(run(request), readFileSync(recorded(".answer"), "utf8"));
  });
}
