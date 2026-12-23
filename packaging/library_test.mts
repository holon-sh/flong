import { type Finding, Refused, check, generate } from "@holon-sh/flong";

const size = { const: "é", description: "The size" };
const tools = [{ name: "read", inputSchema: { type: "object", properties: { size } }, annotations: { readOnlyHint: true } }];
const spec = "https://modelcontextprotocol.io/specification/2025-11-25/schema#tool-outputschema";
const found = check(tools).map((finding: Finding) => [finding.rule, finding.tool, finding.message, finding.spec]);
if (JSON.stringify(found) !== JSON.stringify([["output-schema", "read", "read: has no outputSchema", spec]])) throw found;

const files = generate("go", "orders", tools);
if (!files["client.go"].includes("package orders")) throw files;
if (!Object.values(files).join("").includes("é")) throw files;

const refused = (call: () => unknown): boolean => {
  try {
    call();
  } catch (error) {
    return error instanceof Refused && error.message !== "";
  }
  return false;
};
const repeated = [...tools, { ...tools[0], description: "Read again" }];
if (JSON.stringify(generate("go", "orders", repeated)) !== JSON.stringify(files)) throw files;
if (!refused(() => generate("go", "orders", repeated, { strict: true }))) throw files;
// @ts-expect-error
if (!refused(() => generate("rust", "orders", tools))) throw files;
