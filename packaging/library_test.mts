import { type Finding, Refused, check, generate } from "@holon-sh/flong";

const tools = [{ name: "read", inputSchema: { type: "object", properties: { size: { const: "é" } } } }];
const refused = (call: () => void) => {
  try {
    call();
  } catch (error) {
    return error instanceof Refused && error.message !== "";
  }
};

const expected: Finding[] = [
  { rule: "parameter-description", tool: "read", parameter: "size" },
  { rule: "behavior-hints", tool: "read" },
  { rule: "output-schema", tool: "read" },
];
if (JSON.stringify(check(tools)) !== JSON.stringify(expected)) throw check(tools);
// @ts-expect-error
const invalid: Finding = { rule: "parameter-description", tool: "read" };

const files = generate("go", "orders", tools);
if (!files["client.go"].includes("package orders")) throw files;
if (!Object.values(files).join("").includes("é")) throw files;

// @ts-expect-error
if (!refused(() => generate("rust", "orders", tools))) throw files;
if (!refused(() => check([{ name: "read" }]))) throw files;
