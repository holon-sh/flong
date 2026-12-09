// The models the harness may run, read from ../models.json: who serves each, what a token costs, and the settings
// fixed for the study. A model that is not listed, or whose prices are incomplete, is an error before any request:
// a missing price once meant a cost of $0, which also blinded the spend guard (BUDGET_USD in run.mts).

import fs from "node:fs";

export interface Rates { in: number; write: number; read: number; out: number }
export type Provider = "anthropic" | "gemini" | "openai" | "zai" | "together";
export interface Model {
  name: string; provider: Provider;
  apiModel: string;                         // the vendor's own id for the model, when it differs from the harness's name
  usd: Rates;                               // $ per million tokens
  long?: { above: number; usd: Rates };     // the whole request's price once its prompt passes `above` tokens
  episodeCapUsd: number;                    // an episode ends once its billed cost reaches this
  request?: Record<string, unknown>;        // merged into every request (src/openai-agent.mts); replaces --effort
}

const file = JSON.parse(fs.readFileSync(new URL("../models.json", import.meta.url), "utf8"));
// The date of the price file, kept in every record, so a later price change re-prices records and does not rewrite them.
export const pricedAsOf: string = file.asOf;

const PROVIDERS = new Set<Provider>(["anthropic", "gemini", "openai", "zai", "together"]);
const rates = (name: string, where: string, r: any): Rates => {
  for (const k of ["in", "write", "read", "out"]) if (!(typeof r?.[k] === "number" && r[k] > 0)) throw new Error(`models.json: ${name} has no ${where}.${k} price`);
  return r;
};

export function modelOf(name: string): Model {
  const m = file.models[name];
  if (!m) throw new Error(`${name} is not in models.json (it lists ${Object.keys(file.models).join(", ")}); add its provider and prices before running it`);
  if (!PROVIDERS.has(m.provider)) throw new Error(`models.json: ${name} has provider ${JSON.stringify(m.provider)}, which no client serves`);
  if (!(m.episodeCapUsd > 0)) throw new Error(`models.json: ${name} has no episodeCapUsd`);
  if (m.long && !(m.long.above > 0)) throw new Error(`models.json: ${name}.long has no \`above\``);
  if (m.provider !== "anthropic" && m.provider !== "gemini" && typeof m.request !== "object") throw new Error(`models.json: ${name} has no \`request\` (its fixed reasoning setting; {} for none)`);
  return { ...m, name, apiModel: m.apiModel ?? name, usd: rates(name, "usd", m.usd), ...(m.long ? { long: { above: m.long.above, usd: rates(name, "long.usd", m.long.usd) } } : {}) };
}

// What one request costs. A turn is [uncached input, cache read, cache write, output] tokens, as Episode.perTurn
// holds it. `billed` prices a request whose prompt passes the model's long-prompt threshold at the higher price,
// as the vendor does; without it every request takes the base price (costUsd, the measure of pilots before 9).
export function turnCost(m: Model, [i, r, w, o]: number[], billed = true): number {
  const u = billed && m.long && i + r + w > m.long.above ? m.long.usd : m.usd;
  return (i * u.in + w * u.write + r * u.read + o * u.out) / 1e6;
}
