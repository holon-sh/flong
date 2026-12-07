import { type Finding, Refused, check, generate } from "@holon-sh/flong";

const tools = [{ name: "read", inputSchema: { type: "object", properties: { size: { const: "é" } } } }];
const refused = (call: () => void) => {
  try {
    call();
  } catch (error) {
    return error instanceof Refused && error.message !== "";
  }
};

const spec = "https://modelcontextprotocol.io/specification/2025-11-25/schema";
const hints = "readOnlyHint, destructiveHint, idempotentHint or openWorldHint";
const found = check(tools).map((finding: Finding) => [finding.rule, finding.tool, finding.message, finding.spec]);
const expected = [
  ["parameter-description", "read", "read: parameter size has no description", `${spec}#tool-inputschema`],
  ["output-schema", "read", "read: has no outputSchema", `${spec}#tool-outputschema`],
  ["behavior-hints", "read", `read: declares no ${hints}`, `${spec}#toolannotations`],
];
if (JSON.stringify(found) !== JSON.stringify(expected)) throw found;

const files = generate("go", "orders", tools);
if (!files["client.go"].includes("package orders")) throw files;
if (!Object.values(files).join("").includes("é")) throw files;

const repeated = [...tools, { ...tools[0], description: "Read again" }];
if (JSON.stringify(generate("go", "orders", repeated)) !== JSON.stringify(files)) throw files;
if (!refused(() => generate("go", "orders", repeated, { strict: true }))) throw files;

// @ts-expect-error
if (!refused(() => generate("rust", "orders", tools))) throw files;
if (!refused(() => check([{ name: "read" }]))) throw files;
