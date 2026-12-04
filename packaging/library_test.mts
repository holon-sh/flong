import { Refused, check, generate } from "@holon-sh/flong";

const tools = [{ name: "read", inputSchema: { type: "object", properties: { size: { const: "é" } } } }];
const refused = (call: () => void) => {
  try {
    call();
  } catch (error) {
    return error instanceof Refused && error.message !== "";
  }
};

check(tools);
const files = generate("go", "orders", tools);
if (Object.keys(files).sort().join() !== "client.go,types.go") throw files;
if (!files["client.go"].includes("package orders")) throw files;
if (!Object.values(files).join("").includes("é")) throw files;

// @ts-expect-error
if (!refused(() => generate("rust", "orders", tools))) throw files;
if (!refused(() => check([{ name: "read" }]))) throw files;
