// Generates the flong clients for the shop, in TypeScript and Python:
//   generated/       by flong before tool docs and argument checks (set FLONG_BEFORE to its binary)
//   generated-docs/  by the current flong (FLONG, or cli/target/release/flong)
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import path from "node:path";

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const server = path.join(root, "src/server-stdio.mts");
const generate = (flong: string, dir: string) =>
  execFileSync(flong, ["generate", dir, "-s", `shop=node ${server}`, "-s", `shop-hard=env SUITE=hard node ${server}`], { cwd: root, stdio: "inherit" });

if (process.env.FLONG_BEFORE) generate(process.env.FLONG_BEFORE, "generated");
generate(process.env.FLONG ?? path.join(root, "../../cli/target/release/flong"), "generated-docs");
