// The models the harness may run, read from ../models.json: who serves each, what a token costs, and the settings
// fixed for the study. A model that is not listed, or whose prices are incomplete, is an error before any request:
// a missing price once meant a cost of $0, which also blinded the spend guard (BUDGET_USD in run.mts).

import { createHash } from "node:crypto";
import fs from "node:fs";

export interface Rates { in: number; write: number; read: number; out: number }
export type Provider = "anthropic" | "gemini" | "openai" | "zai" | "together";
export interface Model {
  name: string; provider: Provider;
  apiModel: string;                         // the vendor's own id for the model, when it differs from the harness's name
  usd: Rates;                               // $ per million tokens
  long?: { above: number; usd: Rates };     // the whole request's price once its prompt passes `above` tokens
  episodeCapUsd: number;                    // an episode ends once its billed cost reaches this
  request?: Record<string, unknown>;        // merged into every request (src/openai-agent.mts)
  efforts?: string[];                       // the reasoning-effort levels the model accepts; any level if not given
  effortField?: string;                     // where the level goes in the request body, for a model src/openai-agent.mts serves
  sharedCache?: boolean;                    // the vendor takes no cache key: an episode may read a prefix another wrote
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
  if (m.provider !== "anthropic" && m.provider !== "gemini") {
    if (typeof m.request !== "object") throw new Error(`models.json: ${name} has no \`request\` (what else goes in every request; {} for nothing)`);
    if (!m.effortField || !m.efforts?.length) throw new Error(`models.json: ${name} has no \`efforts\` or \`effortField\` (the reasoning-effort levels it accepts, and where one goes in a request)`);
  }
  return { ...m, name, apiModel: m.apiModel ?? name, usd: rates(name, "usd", m.usd), ...(m.long ? { long: { above: m.long.above, usd: rates(name, "long.usd", m.long.usd) } } : {}) };
}

// What one request costs. A turn is [uncached input, cache read, cache write, output] tokens, as Episode.perTurn
// holds it. `billed` prices a request whose prompt passes the model's long-prompt threshold at the higher price,
// as the vendor does; without it every request takes the base price (costUsd, the measure of pilots before 9).
export function turnCost(m: Model, [i, r, w, o]: number[], billed = true): number {
  const u = billed && m.long && i + r + w > m.long.above ? m.long.usd : m.usd;
  return (i * u.in + w * u.write + r * u.read + o * u.out) / 1e6;
}

// The reasoning setting of one request, as each record keeps it. Claude and Gemini take the level as
// output_config.effort (src/agent.mts, src/gemini-agent.mts); for the others it is the model's `request` with the
// level at `effortField`. A level the model does not list is an error here, before a request is sent.
export function reasoning(m: Model, effort: string): Record<string, unknown> {
  if (m.efforts && !m.efforts.includes(effort)) throw new Error(`${m.name} takes reasoning effort ${m.efforts.join(", ")}, not ${JSON.stringify(effort)}`);
  if (!m.effortField) return { effort };
  const body = structuredClone(m.request ?? {}), path = m.effortField.split(".");
  let at: any = body;
  for (const k of path.slice(0, -1)) at = at[k] ??= {};
  at[path.at(-1)!] = effort;
  return body;
}

// The reasoning effort of one (model, task, run), from the levels --effort lists. It depends on nothing else, so a
// resumed run gives every job the level it had. A task's runs take the levels in turn from a start that the model
// and task names fix: with as many runs as levels (or a multiple), every task runs at every level equally often;
// with one run, the names split the tasks among the levels, differently for each model.
export function effortOf(levels: string[], model: string, task: string, rep: number): string {
  return levels[(createHash("sha256").update(`${model}|${task}`).digest().readUInt32BE(0) + rep) % levels.length];
}
// The level a stored record ran at: `effort` from this version on, the reasoning setting before it.
export const recordedEffort = (r: any): string | undefined => r.effort ?? r.request?.effort ?? r.request?.reasoning_effort ?? r.request?.reasoning?.effort;

// What an episode would have been billed had no other episode run before it: what its first request read from the
// cache, which only another episode can have written, is priced as written by this one. Equal to the billed cost when the first
// request reads nothing (the rule for every vendor that takes a cache key); the order-independent cost when not.
export function isolatedCost(m: Model, perTurn: number[][]): number {
  return perTurn.reduce((sum, [i, r, w, o], n) => sum + turnCost(m, n === 0 ? [i, 0, w + r, o] : [i, r, w, o]), 0);
}
