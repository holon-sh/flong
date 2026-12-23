import { type Finding, Refused, check, generate } from "@holon-sh/flong";

const size = { const: "é", description: "The size" };
const tools = [{ name: "read", inputSchema: { type: "object", properties: { size } }, annotations: { readOnlyHint: true } }];
const spec = "https://modelcontextprotocol.io/specification/2025-11-25/schema#tool-outputschema";
const found = check(tools).map((finding: Finding) => [finding.rule, finding.tool, finding.message, finding.spec]);
if (JSON.stringify(found) !== JSON.stringify([["output-schema", "read", "read: has no outputSchema", spec]])) throw found;

const files = generate("go", "orders", tools);
if (!files["client.go"].includes("package orders")) throw files;
if (!Object.values(files).join("").includes("é")) throw files;

let refused: unknown;
try {
  // @ts-expect-error
  generate("rust", "orders", tools);
} catch (error) {
  refused = error;
}
if (!(refused instanceof Refused && refused.message !== "")) throw refused;

try {
  throw generate("go", "orders", [...tools, ...tools], { strict: true });
} catch (error) {
  if (!(error instanceof Refused)) throw error;
}
