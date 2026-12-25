import { type Finding, Refused, check, generate } from "@holon-sh/flong";

const size = { const: "é", description: "The size" };
const tools = [{ name: "read", inputSchema: { type: "object", properties: { size } }, annotations: { readOnlyHint: true } }];
const spec = "https://modelcontextprotocol.io/specification/2025-11-25/schema#tool-outputschema";
const found = check(tools).map((finding: Finding) => [finding.rule, finding.tool, finding.message, finding.spec]);
if (JSON.stringify(found) !== JSON.stringify([["output-schema", "read", "read: has no outputSchema", spec]])) throw found;

const files = generate("go", "orders", tools);
if (!files["client.go"].includes("package orders")) throw files;
if (!Object.values(files).join("").includes("é")) throw files;
const reserving = generate("go", "orders", tools, ["Read"]);
const written = [files, reserving].map((client) => client["client.go"].includes(") Read("));
if (JSON.stringify(written) !== "[true,false]") throw written;

const thrown = (call: () => unknown): unknown => {
  try {
    return call();
  } catch (error) {
    return error;
  }
};
// @ts-expect-error
const refused = thrown(() => generate("rust", "orders", tools));
if (!(refused instanceof Refused && refused.message !== "")) throw refused;

const properties = Object.fromEntries(Array.from({ length: 250_000 }, (_, i) => [i, {}]));
const failed = thrown(() => check([{ name: "x".repeat(1024), inputSchema: { type: "object", properties } }]));
if (!(failed instanceof Error && failed.message.includes("too large"))) throw failed;
