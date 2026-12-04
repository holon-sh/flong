// Generates the flong TypeScript client for the shop into generated/clients/shop.
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import path from "node:path";

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const flong = process.env.FLONG ?? path.join(root, "../../cli/target/release/flong");
const server = path.join(root, "src/server-stdio.mts");
execFileSync(flong, ["generate", "generated", "-s", `shop=node ${server}`, "-s", `shop-hard=env SUITE=hard node ${server}`], { cwd: root, stdio: "inherit" });
