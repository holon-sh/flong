// The two API suites: "standard" (conventional names, rich descriptions) and
// "hard" (the same shop published the way many real APIs look).
import { TOOLS, toolkit } from "./shop.mts";
import { HARD_TOOLS } from "./shop-hard.mts";

export type Suite = "standard" | "hard";
export const SUITES = { standard: toolkit(TOOLS), hard: toolkit(HARD_TOOLS) };
export const CLIENT_NAME: Record<Suite, string> = { standard: "shop", hard: "shop_hard" };
