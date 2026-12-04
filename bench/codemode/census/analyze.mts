// Reads census/raw/*.json (verbatim tools/list results) and, if present,
// census/flong.json (from flong.mts), writes census/summary.json and prints
// markdown tables.
//
//   node census/analyze.mts
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
type S = Record<string, any>;
interface Tool { name: string; description?: string; inputSchema?: S; outputSchema?: S; annotations?: S; title?: string }
interface Raw { name: string; package: string; version: string; publisher: string; pages: { tools: Tool[] }[] }

export function loadRaw(): Raw[] {
  const dir = path.join(here, "raw");
  return fs.readdirSync(dir).filter(f => f.endsWith(".json")).sort()
    .map(f => JSON.parse(fs.readFileSync(path.join(dir, f), "utf8")) as Raw);
}
export const toolsOf = (raw: Raw): Tool[] => raw.pages.flatMap(page => page.tools ?? []);

// ---- schema walking ------------------------------------------------------------------
// Keywords that carry a constraint a TypeScript or Python type can't express.
export const KEYWORDS = [
  "minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum", "multipleOf",
  "minLength", "maxLength", "pattern", "format", "minItems", "maxItems", "uniqueItems",
  "default", "const", "dependentRequired", "dependencies", "not",
] as const;
type Keyword = typeof KEYWORDS[number];
const COMBINATORS = ["anyOf", "oneOf", "allOf"] as const;
const isObj = (x: unknown): x is S => typeof x === "object" && x !== null && !Array.isArray(x);

function pointer(root: S, ref: string): S | undefined {
  if (!ref.startsWith("#")) return undefined;
  let node: any = root;
  for (const raw of ref.slice(1).split("/").filter(Boolean)) {
    const key = decodeURIComponent(raw).replace(/~1/g, "/").replace(/~0/g, "~");
    node = node?.[key];
  }
  return isObj(node) ? node : undefined;
}

// The nodes that describe one value: the schema itself, the targets of its
// $refs and the branches of its anyOf/oneOf/allOf, recursively.
function facets(root: S, schema: S): S[] {
  const out: S[] = [];
  const seen = new Set<S>();
  const visit = (node: unknown) => {
    if (!isObj(node) || seen.has(node)) return;
    seen.add(node);
    out.push(node);
    if (typeof node.$ref === "string") visit(pointer(root, node.$ref));
    for (const c of COMBINATORS) if (Array.isArray(node[c])) node[c].forEach(visit);
  };
  visit(schema);
  return out;
}
const typesOf = (fs_: S[]) => new Set(fs_.flatMap(f => Array.isArray(f.type) ? f.type : f.type ? [f.type] : f.const === null ? ["null"] : []));
const hasProps = (fs_: S[]) => fs_.some(f => isObj(f.properties) && Object.keys(f.properties).length > 0);

export interface Prop {
  server: string; tool: string; path: string; name: string; depth: number; inArray: boolean;
  schema: S; facets: S[]; types: Set<string>; description: string; keywords: Set<Keyword>;
  nullDefaultOnly: boolean; enum: boolean; format?: string; side: "input" | "output";
}

interface Walk { props: Prop[]; depth: number; features: Set<string>; objectKeywords: Set<Keyword> }

// Walks every object schema reachable from root: nested properties, array
// items, additionalProperties, $ref targets (each once per tool) and
// anyOf/oneOf/allOf branches.
export function walk(server: string, tool: string, root: S | undefined, side: "input" | "output"): Walk {
  const result: Walk = { props: [], depth: 0, features: new Set(), objectKeywords: new Set() };
  if (!isObj(root)) return result;
  const refsDone = new Set<string>();
  const nodesDone = new Set<S>();
  const visit = (node: unknown, at: string, depth: number, inArray: boolean) => {
    if (!isObj(node) || nodesDone.has(node)) return;
    nodesDone.add(node);
    noteFeatures(node, result.features);
    if (typeof node.$ref === "string") {
      if (!refsDone.has(node.$ref)) { refsDone.add(node.$ref); visit(pointer(root, node.$ref), at, depth, inArray); }
    }
    for (const c of COMBINATORS) if (Array.isArray(node[c])) node[c].forEach((b: unknown) => visit(b, at, depth, inArray));
    for (const k of ["dependentRequired", "dependencies", "not"] as const) if (k in node && isObj(node.properties)) result.objectKeywords.add(k);
    if (isObj(node.properties)) {
      result.depth = Math.max(result.depth, depth + 1);
      for (const [name, schema] of Object.entries(node.properties)) {
        if (!isObj(schema)) continue;
        const fs_ = facets(root, schema);
        const sub = [...fs_];
        // An array's items count toward the property's constraints unless they are objects with their own properties.
        for (const f of fs_) for (const items of [f.items].flat()) if (isObj(items)) {
          const itemFacets = facets(root, items);
          if (!hasProps(itemFacets)) sub.push(...itemFacets);
        }
        const keywords = new Set<Keyword>();
        for (const f of sub) for (const k of KEYWORDS) if (k in f) keywords.add(k);
        const defaults = sub.filter(f => "default" in f);
        const types = typesOf(fs_);
        result.props.push({
          server, tool, side, name, path: at ? `${at}.${name}` : name, depth: depth + 1, inArray, schema, facets: fs_, types,
          description: fs_.map(f => typeof f.description === "string" ? f.description : "").find(Boolean) ?? "",
          keywords, nullDefaultOnly: defaults.length > 0 && defaults.every(f => f.default === null),
          enum: sub.some(f => Array.isArray(f.enum)), format: sub.map(f => f.format).find(x => typeof x === "string"),
        });
        visit(schema, at ? `${at}.${name}` : name, depth + 1, inArray);
      }
    }
    for (const items of [node.items, node.prefixItems].flat()) visit(items, `${at}[]`, depth, true);
    if (isObj(node.additionalProperties)) visit(node.additionalProperties, `${at}{}`, depth, inArray);
  };
  visit(root, "", 0, false);
  return result;
}

function noteFeatures(node: S, features: Set<string>) {
  if (Array.isArray(node.enum)) features.add("enum");
  for (const c of COMBINATORS) if (Array.isArray(node[c])) features.add(c);
  if (typeof node.$ref === "string") features.add("$ref");
  if (Array.isArray(node.type) && node.type.includes("null")) features.add("nullable");
  for (const c of ["anyOf", "oneOf"] as const) if (Array.isArray(node[c]) && node[c].some((b: S) => isObj(b) && (b.type === "null" || b.const === null))) features.add("nullable");
  if (node.nullable === true) features.add("nullable");
  if (node.additionalProperties === false) features.add("additionalProperties:false");
  if ("$defs" in node || "definitions" in node) features.add("$defs");
}
const FEATURES = ["enum", "oneOf", "anyOf", "allOf", "$ref", "$defs", "nullable", "additionalProperties:false"];

// ---- prose constraints -------------------------------------------------------------
// A pattern in a description, and the keywords that would state it in the schema.
const PROSE: { label: string; re: RegExp; keywords: string[] }[] = [
  { label: "max / maximum", re: /\bmax(imum)?\b/i, keywords: ["maximum", "exclusiveMaximum", "maxLength", "maxItems", "enum", "const"] },
  { label: "at most", re: /\bat most\b/i, keywords: ["maximum", "exclusiveMaximum", "maxLength", "maxItems", "enum", "const"] },
  { label: "up to N", re: /\bup to \d+/i, keywords: ["maximum", "exclusiveMaximum", "maxLength", "maxItems", "enum", "const"] },
  { label: "min / minimum / at least", re: /\bmin(imum)?\b|\bat least\b/i, keywords: ["minimum", "exclusiveMinimum", "minLength", "minItems", "enum", "const"] },
  { label: "between N and M", re: /\bbetween -?\d+(\.\d+)? and -?\d+/i, keywords: ["minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum", "minLength", "maxLength", "minItems", "maxItems", "enum"] },
  { label: "default(s)", re: /\bdefault(s|ed)?\b/i, keywords: ["default"] },
  { label: "enum in prose (one of / can be / supported values)", re: /\bone of:?\s*[`'"(]|\bcan be (`|'|")|\b(supported|possible|valid|allowed|accepted) values\b|\bmust be (either|one of)\b/i, keywords: ["enum", "const"] },
  { label: "must be", re: /\bmust be\b/i, keywords: [...KEYWORDS, "enum"] },
  { label: "ISO 8601 / RFC 3339 / YYYY-MM-DD", re: /ISO[ -]?8601|RFC ?3339|YYYY-MM-DD/i, keywords: ["format", "pattern"] },
  { label: "in cents / minor units", re: /\bin cents\b|smallest currency unit|minor units?/i, keywords: [] },
  { label: "unit(s)", re: /\bunits?\b(?! (price|amount|cost))/i, keywords: [] },
  { label: "deprecated", re: /\bdeprecated\b/i, keywords: ["deprecated"] },
];
const NUMERIC = new Set(["max / maximum", "at most", "up to N", "min / minimum / at least", "between N and M"]);
// A bound with its number: "maximum is 1000", "up to 3", "at least 1", "between 0.0 and 1.0".
const NUMBERED_BOUND = /(?<!["'])\b(max(imum)?|min(imum)?|at most|at least|up to|between|no more than|cannot exceed|limit(ed)? (to|of))\b[^.;]{0,25}?(?<![A-Za-z])\d/i;

// ---- pagination ---------------------------------------------------------------------
// The brief's pattern, plus Jira's start_at/startAt and skip, which census found in Atlassian and MongoDB-style tools.
const PAGINATION_NAME = /cursor|page_?token|after|before|offset|^page$|per_?page|page_?size|limit|start_?cursor|^start_?at$|^skip$/i;
const CURSOR = /cursor|page_?token|next_?token|continuation|^(after|before|starting_after|ending_before|marker)$/i;
const PAGE = /^page(_?(num|number|index|no))?$/i;
const OFFSET = /offset|^skip$|^start_?at$/i;
const NOT_OFFSET = /utc_?offset|tz_?offset|time_?zone_?offset|seconds|minutes|time/i;
const SIZE = /per_?page|page_?size|limit|max_?results|^top$/i;
const NOT_SIZE = /rate|time|byte|delimiter|observation|check|threshold/i;
const NEXT_FIELD = /next_?cursor|next_?page_?token|nextPageToken|end_?cursor|^cursor$|has_?more|has_?next|has_?next_?page|next_?page$|next_?offset|^next$|is_?truncated|continuation/i;
const dateLike = (p: Prop) => /date|time/.test(p.format ?? "") || /\b(date|time|timestamp|ISO ?8601)\b/i.test(p.description) || /date|time|_at$|At$/i.test(p.name);

function pagination(props: Prop[]) {
  // Top-level input properties only: deeper ones are parts of other values (e.g. Notion's insert_content.after).
  const candidates = props.filter(p => p.depth === 1 && PAGINATION_NAME.test(p.name));
  const named = (re: RegExp) => candidates.filter(p => re.test(p.name));
  const cursor = named(CURSOR).filter(p => !dateLike(p) && !/^(limit)/i.test(p.name));
  const page = named(PAGE);
  const offset = named(OFFSET).filter(p => !NOT_OFFSET.test(p.name));
  const size = named(SIZE).filter(p => !NOT_SIZE.test(p.name));
  const timeFilters = candidates.filter(p => /after|before/i.test(p.name) && dateLike(p));
  const kind = cursor.length ? "cursor/token" : page.length ? "page number" : offset.length ? "offset/limit" : size.length ? "limit only" : null;
  const names = [...new Set([...cursor, ...page, ...offset, ...size].map(p => p.path))].sort();
  return { kind, names, timeFilters: timeFilters.map(p => p.path), matched: candidates.map(p => p.path) };
}

// ---- identifiers, money, time --------------------------------------------------------
const ID = /^id$|[_-]id$|[a-z0-9]Id$|^ids$|[_-]ids$|[a-z0-9]Ids$|ID$|IDs$/;
// The last word of the name is a money word (unit_amount, price, total_cost), so budget_name or cost_category don't count.
const MONEY = /(^|_|-|[a-z])(amount|price|cost|cents|money|fee|balance|budget|revenue|salary|tax|discount|refund|subtotal)s?$/i;
const DATE_NAME = /(^|_)(date|time|timestamp|datetime)s?($|_)|[a-z](Date|Time|Timestamp)s?$|^(date|time|timestamp)|_at$|[a-z]At$|^(since|until|before|after)$|_(since|until)$|[a-z](Since|Until)$|^(start|end)_?(date|time)?$|^(from|to)_?(date|time)$/i;
const DURATION = /timeout|duration|interval$|ttl|delay|_ms$|[a-z]Ms$|millis|seconds|_secs?$|minutes|_mins?$|hours|_days?$|retention|(^|_)wait|max_?age/i;
const UNIT_IN_NAME = /ms$|Ms$|millis|sec|seconds|minutes|_mins?$|hours|days|_hrs?$/i;
const UNIT_IN_TEXT = /\b(ms|milliseconds?|seconds?|secs?|minutes?|mins?|hours?|hrs?|days?|weeks?)\b/i;

// ---- output schemas ---------------------------------------------------------------
// empty: no properties at all; wrapper: a single property (FastMCP's {result}, the
// filesystem server's {content}) holding a string or an untyped value, which tells
// a client nothing a text result doesn't; structured: anything more.
function outputKind(schema: S | undefined, w: Walk): "none" | "empty" | "wrapper" | "structured" {
  if (!isObj(schema)) return "none";
  if (w.props.length === 0) return "empty";
  if (w.props.length === 1) {
    const p = w.props[0];
    const informative = p.enum || hasProps(p.facets) || p.facets.some(f => isObj(f.items) && Object.keys(f.items).length > 0) ||
      [...p.types].some(t => !["string", "object", "null"].includes(t));
    if (!informative) return "wrapper";
  }
  return "structured";
}

// ---- helpers -----------------------------------------------------------------------
const median = (xs: number[]) => { if (!xs.length) return 0; const s = [...xs].sort((a, b) => a - b); const m = s.length >> 1; return s.length % 2 ? s[m] : Math.round((s[m - 1] + s[m]) / 2); };
const pct = (n: number, d: number) => d ? Math.round(1000 * n / d) / 10 : 0;
const count = <T,>(xs: T[], f: (x: T) => boolean) => xs.reduce((n, x) => n + (f(x) ? 1 : 0), 0);
const constrained = (p: Prop, opts: { withDefault: boolean }) =>
  [...p.keywords].some(k => k === "default" ? opts.withDefault && !p.nullDefaultOnly : true);

function analyzeServer(raw: Raw) {
  const tools = toolsOf(raw);
  const chars = raw.pages.reduce((n, page) => n + JSON.stringify(page).length, 0);
  const walks = tools.map(t => ({ tool: t, input: walk(raw.name, t.name, t.inputSchema, "input"), output: walk(raw.name, t.name, t.outputSchema, "output") }));
  const props = walks.flatMap(w => w.input.props);
  const descLens = tools.map(t => (t.description ?? "").length);
  const keywordCounts = Object.fromEntries(KEYWORDS.map(k => [k, count(props, p => p.keywords.has(k))]));
  const toolConstrained = (w: typeof walks[number], withDefault: boolean) =>
    w.input.props.some(p => constrained(p, { withDefault })) || w.input.objectKeywords.size > 0;
  const paging = walks.map(w => ({ tool: w.tool.name, ...pagination(w.input.props), outputNext: w.output.props.some(p => NEXT_FIELD.test(p.name)), hasOutput: isObj(w.tool.outputSchema) }));
  const features = Object.fromEntries(FEATURES.map(f => [f, count(walks, w => w.input.features.has(f))]));
  const outputKinds = { none: 0, empty: 0, wrapper: 0, structured: 0 };
  for (const w of walks) outputKinds[outputKind(w.tool.outputSchema, w.output)]++;
  const outputFeatures = Object.fromEntries(FEATURES.map(f => [f, count(walks, w => w.output.features.has(f))]));
  return {
    name: raw.name, package: raw.package, version: raw.version, publisher: raw.publisher,
    tools: tools.length, chars, tokens: Math.round(chars / 4),
    descriptionMedian: median(descLens), descriptionMax: Math.max(0, ...descLens), descriptionChars: descLens.reduce((a, b) => a + b, 0),
    propertyDescriptionChars: [...walks.flatMap(w => [...w.input.props, ...w.output.props])].reduce((n, p) => n + p.description.length, 0),
    schemaChars: tools.reduce((n, t) => n + JSON.stringify(t.inputSchema ?? {}).length + (t.outputSchema ? JSON.stringify(t.outputSchema).length : 0), 0),
    withOutputSchema: count(tools, t => isObj(t.outputSchema)),
    outputKinds,
    withAnnotations: count(tools, t => isObj(t.annotations) && Object.keys(t.annotations).length > 0),
    withTitle: count(tools, t => typeof t.title === "string" || typeof t.annotations?.title === "string"),
    properties: props.length,
    described: count(props, p => p.description.length > 0),
    constrainedProps: count(props, p => constrained(p, { withDefault: true })),
    constrainedPropsNoDefault: count(props, p => constrained(p, { withDefault: false })),
    keywordCounts,
    nonNullDefaults: count(props, p => p.keywords.has("default") && !p.nullDefaultOnly),
    toolsConstrained: count(walks, w => toolConstrained(w, true)),
    toolsConstrainedNoDefault: count(walks, w => toolConstrained(w, false)),
    maxDepth: Math.max(0, ...walks.map(w => w.input.depth)),
    features, outputFeatures,
    paging, props, walks,
  };
}
type ServerStats = ReturnType<typeof analyzeServer>;

function proseFindings(all: ServerStats[]) {
  const rows = PROSE.map(p => ({ label: p.label, matches: 0, proseOnly: 0, proseOnlyWithNumber: 0, servers: new Set<string>() }));
  const examples: { label: string; where: string; text: string }[] = [];
  const proseOnly = new Set<string>();
  const numericProseOnly = new Map<string, Set<string>>(); // server -> properties with a numeric bound stated only in prose
  for (const s of all) for (const p of s.props) {
    if (!p.description) continue;
    const present = new Set<string>([...p.keywords, ...(p.enum ? ["enum"] : []), ...(p.facets.some(f => f.deprecated === true) ? ["deprecated"] : [])]);
    PROSE.forEach((rule, i) => {
      if (!rule.re.test(p.description)) return;
      rows[i].matches++;
      const nullDefault = rule.label.startsWith("default") && p.nullDefaultOnly;
      if (rule.keywords.some(k => present.has(k)) && !nullDefault) return;
      rows[i].proseOnly++;
      rows[i].servers.add(s.name);
      proseOnly.add(`${s.name}/${p.tool}.${p.path}`);
      const numbered = NUMERIC.has(rule.label) ? NUMBERED_BOUND.test(p.description) : /\d/.test(p.description);
      if (numbered) rows[i].proseOnlyWithNumber++;
      if (NUMERIC.has(rule.label) && numbered) (numericProseOnly.get(s.name) ?? numericProseOnly.set(s.name, new Set()).get(s.name)!).add(`${p.tool}.${p.path}`);
      // Numeric patterns make good examples only when they state a number.
      const goodDefault = !rule.label.startsWith("default") || /\bdefaults?( value)?(( is| to)\s*|:\s*|=\s*|\s+)[`'"\d]/i.test(p.description);
      if ((!NUMERIC.has(rule.label) || numbered) && goodDefault) examples.push({ label: rule.label, where: `${s.name}/${p.tool}.${p.path}`, text: p.description });
    });
  }
  // Ten examples: round-robin over patterns, one per server at a time, short ones first.
  const chosen: typeof examples = [];
  const usedServers = new Set<string>();
  // Within a pattern, examples from the server that states it most often come first.
  const serverOf = (e: { where: string }) => e.where.split("/")[0];
  const byLabel = PROSE.map(r => {
    const list = examples.filter(e => e.label === r.label && e.text.length <= 220);
    const perServer = new Map<string, number>();
    for (const e of list) perServer.set(serverOf(e), (perServer.get(serverOf(e)) ?? 0) + 1);
    return list.sort((a, b) => perServer.get(serverOf(b))! - perServer.get(serverOf(a))! || a.where.localeCompare(b.where));
  });
  for (let round = 0; chosen.length < 10 && round < 50; round++) {
    for (const list of byLabel) {
      const pick = list.find(e => !usedServers.has(e.where.split("/")[0]) && !chosen.includes(e)) ?? (round > 3 ? list.find(e => !chosen.includes(e)) : undefined);
      if (pick && chosen.length < 10) { chosen.push(pick); usedServers.add(pick.where.split("/")[0]); }
    }
  }
  const PROSE_LIMIT = /\b(up to|at most|max(imum)?( of)?|limit(ed)? (to|of))\s+\d+/i;
  const toolLimitProse = all.flatMap(s => s.walks.filter(w => PROSE_LIMIT.test(w.tool.description ?? "")).map(w => `${s.name}/${w.tool.name}`));
  const numericBounds = Object.fromEntries([...numericProseOnly].map(([server, props]) => [server, props.size]).sort((a, b) => (b[1] as number) - (a[1] as number)));
  return {
    rows: rows.map(r => ({ ...r, servers: r.servers.size })), examples: chosen, propsWithProseOnlyConstraint: proseOnly.size,
    numericBoundsOnlyInProse: { properties: Object.values(numericBounds).reduce((a, b) => a + (b as number), 0), servers: numericProseOnly.size, byServer: numericBounds }, toolDescriptionsStatingNumericLimits: toolLimitProse.length, toolDescriptionLimitExamples: toolLimitProse.slice(0, 15) };
}

function paginationFindings(all: ServerStats[]) {
  const conventions = new Map<string, { kind: string; names: string; tools: number; servers: Set<string>; withOutputNext: number; withOutputSchema: number }>();
  const kinds: Record<string, number> = {};
  const timeFilters = new Set<string>();
  for (const s of all) for (const p of s.paging) {
    for (const t of p.timeFilters) timeFilters.add(`${s.name}/${p.tool}.${t}`);
    if (!p.kind) continue;
    kinds[p.kind] = (kinds[p.kind] ?? 0) + 1;
    const key = `${p.kind}|${p.names.join(", ")}`;
    const c = conventions.get(key) ?? { kind: p.kind, names: p.names.join(", "), tools: 0, servers: new Set(), withOutputNext: 0, withOutputSchema: 0 };
    c.tools++; c.servers.add(s.name); if (p.outputNext) c.withOutputNext++; if (p.hasOutput) c.withOutputSchema++;
    conventions.set(key, c);
  }
  const paged = all.flatMap(s => s.paging.filter(p => p.kind && p.kind !== "limit only"));
  const serversByKind: Record<string, string[]> = {};
  for (const s of all) for (const k of new Set(s.paging.map(p => p.kind).filter(Boolean) as string[])) (serversByKind[k] ??= []).push(s.name);
  const pagedServers = all.filter(s => s.paging.some(p => p.kind && p.kind !== "limit only"));
  return {
    kinds, serversByKind,
    serversWithPagedTools: pagedServers.length,
    serversMixingConventions: count(pagedServers, s => new Set(s.paging.filter(p => p.kind && p.kind !== "limit only").map(p => p.names.join(","))).size > 1),
    pagedTools: paged.length,
    pagedWithOutputSchema: count(paged, p => p.hasOutput),
    pagedWithOutputNextField: count(paged, p => p.outputNext),
    timeFilterProperties: timeFilters.size,
    conventions: [...conventions.values()].map(c => ({ ...c, servers: [...c.servers].sort() })).sort((a, b) => b.tools - a.tools || a.names.localeCompare(b.names)),
  };
}

function domainFindings(all: ServerStats[]) {
  const props = all.flatMap(s => s.props);
  const ids = props.filter(p => ID.test(p.name));
  const idType = (p: Prop) => p.types.has("array") ? "array" : p.types.has("string") ? "string" : p.types.has("integer") || p.types.has("number") ? "number" : p.types.size ? [...p.types].join("|") : "untyped";
  const idTypes: Record<string, number> = {};
  for (const p of ids) idTypes[idType(p)] = (idTypes[idType(p)] ?? 0) + 1;
  // Id names used by two or more tools of the same server: candidates for a shared domain type.
  let reusedNames = 0, reusedUses = 0, distinctNames = 0;
  const reusedExamples: string[] = [];
  for (const s of all) {
    const tools = new Map<string, Set<string>>();
    for (const p of s.props.filter(p => ID.test(p.name))) (tools.get(p.name) ?? tools.set(p.name, new Set()).get(p.name)!).add(p.tool);
    distinctNames += tools.size;
    for (const [name, ts] of tools) if (ts.size >= 2) { reusedNames++; reusedUses += ts.size; if (reusedExamples.length < 12 && ts.size >= 5) reusedExamples.push(`${s.name}.${name} ×${ts.size}`); }
  }
  const money = props.filter(p => MONEY.test(p.name) && !p.types.has("boolean"));
  const currency = props.filter(p => /currency/i.test(p.name));
  const moneyTypes: Record<string, number> = {};
  for (const p of money) { const t = [...p.types].filter(t => t !== "null").join("|") || "untyped"; moneyTypes[t] = (moneyTypes[t] ?? 0) + 1; }
  const moneyUnitStated = count(money, p => /cents|minor unit|smallest (currency )?unit|decimal|currency/i.test(p.description));
  const formats: Record<string, number> = {};
  for (const p of props) if (p.format) formats[p.format] = (formats[p.format] ?? 0) + 1;
  const dateFormat = props.filter(p => /^(date-time|date|time|duration)$/.test(p.format ?? ""));
  const dateNamed = props.filter(p => DATE_NAME.test(p.name) && !p.types.has("boolean") && !/^(date|time)-?/.test(p.format ?? ""));
  const dateNamedIsoProse = count(dateNamed, p => /ISO[ -]?8601|RFC ?3339|YYYY|date-time|timestamp/i.test(p.description));
  const durations = props.filter(p => DURATION.test(p.name) && (p.types.has("integer") || p.types.has("number")) && !DATE_NAME.test(p.name));
  const durationUnit = count(durations, p => UNIT_IN_NAME.test(p.name) || UNIT_IN_TEXT.test(p.description));
  return {
    ids: { count: ids.length, share: pct(ids.length, props.length), byType: idTypes, withPatternOrFormat: count(ids, p => p.keywords.has("pattern") || p.keywords.has("format")), described: count(ids, p => !!p.description), distinctNamesPerServerSum: distinctNames, namesUsedByTwoOrMoreTools: reusedNames, usesOfThoseNames: reusedUses, reusedExamples },
    money: { count: money.length, byType: moneyTypes, unitOrCurrencyInDescription: moneyUnitStated, currencyProperties: currency.length, examples: money.slice(0, 12).map(p => `${p.server}/${p.tool}.${p.path}: ${[...p.types].join("|") || "untyped"}${p.description ? ` — ${p.description.slice(0, 100)}` : ""}`) },
    time: { formatDateTime: dateFormat.length, dateNamedWithoutFormat: dateNamed.length, dateNamedWithoutFormatButIsoInProse: dateNamedIsoProse, durations: durations.length, durationsWithUnitInNameOrDescription: durationUnit, durationExamples: durations.filter(p => !(UNIT_IN_NAME.test(p.name) || UNIT_IN_TEXT.test(p.description))).slice(0, 8).map(p => `${p.server}/${p.tool}.${p.path}`) },
    formats,
  };
}

function loadFlong(): Record<string, any> {
  const file = path.join(here, "flong.json");
  return fs.existsSync(file) ? Object.fromEntries((JSON.parse(fs.readFileSync(file, "utf8")).servers as any[]).map(s => [s.name, s])) : {};
}

// ---- main -------------------------------------------------------------------------
if (import.meta.url === `file://${process.argv[1]}`) {
  const all = loadRaw().map(analyzeServer);
  const flong = loadFlong();
  const allTools = all.flatMap(s => s.walks.map(w => w.tool));
  const allProps = all.flatMap(s => s.props);
  const sum = (f: (s: ServerStats) => number) => all.reduce((n, s) => n + f(s), 0);
  const keywordTotals = Object.fromEntries(KEYWORDS.map(k => [k, sum(s => s.keywordCounts[k])]));
  const totals = {
    servers: all.length, tools: allTools.length, chars: sum(s => s.chars), tokens: Math.round(sum(s => s.chars) / 4),
    descriptionMedian: median(allTools.map(t => (t.description ?? "").length)), descriptionMax: Math.max(...allTools.map(t => (t.description ?? "").length)),
    descriptionChars: sum(s => s.descriptionChars), schemaChars: sum(s => s.schemaChars),
    withOutputSchema: sum(s => s.withOutputSchema), outputSchemaShare: pct(sum(s => s.withOutputSchema), allTools.length),
    serversWithAnyOutputSchema: count(all, s => s.withOutputSchema > 0),
    outputKinds: Object.fromEntries((["none", "empty", "wrapper", "structured"] as const).map(kk => [kk, sum(s => s.outputKinds[kk])])),
    serversWithStructuredOutput: count(all, s => s.outputKinds.structured > 0),
    // Medians over servers, so the two biggest servers (azure, twilio) don't decide the answer.
    medianServer: {
      outputSchemaShare: median(all.map(s => pct(s.withOutputSchema, s.tools))),
      structuredOutputShare: median(all.map(s => pct(s.outputKinds.structured, s.tools))),
      describedShare: median(all.filter(s => s.properties).map(s => pct(s.described, s.properties))),
      constrainedPropsShare: median(all.filter(s => s.properties).map(s => pct(s.constrainedProps, s.properties))),
      toolsConstrainedShare: median(all.map(s => pct(s.toolsConstrained, s.tools))),
      toolsConstrainedNoDefaultShare: median(all.map(s => pct(s.toolsConstrainedNoDefault, s.tools))),
    },
    withAnnotations: sum(s => s.withAnnotations),
    properties: allProps.length, describedShare: pct(sum(s => s.described), allProps.length),
    constrainedPropsShare: pct(sum(s => s.constrainedProps), allProps.length),
    constrainedPropsNoDefaultShare: pct(sum(s => s.constrainedPropsNoDefault), allProps.length),
    toolsConstrainedShare: pct(sum(s => s.toolsConstrained), allTools.length),
    toolsConstrainedNoDefaultShare: pct(sum(s => s.toolsConstrainedNoDefault), allTools.length),
    keywordCounts: keywordTotals,
    keywordShares: Object.fromEntries(KEYWORDS.map(k => [k, pct(keywordTotals[k], allProps.length)])),
    nonNullDefaults: sum(s => s.nonNullDefaults),
    features: Object.fromEntries(FEATURES.map(f => [f, sum(s => s.features[f])])),
    featureShares: Object.fromEntries(FEATURES.map(f => [f, pct(sum(s => s.features[f]), allTools.length)])),
    outputFeatures: Object.fromEntries(FEATURES.map(f => [f, sum(s => s.outputFeatures[f])])),
    maxDepth: Math.max(...all.map(s => s.maxDepth)),
    sizeDistribution: {
      serversOver10kTokens: count(all, s => s.tokens > 10_000), serversOver25kTokens: count(all, s => s.tokens > 25_000),
      toolsMedianPerServer: median(all.map(s => s.tools)), tokensMedianPerServer: median(all.map(s => s.tokens)),
      descriptionShareOfChars: pct(sum(s => s.descriptionChars), sum(s => s.chars)),
      allDescriptionsShareOfChars: pct(sum(s => s.descriptionChars + s.propertyDescriptionChars), sum(s => s.chars)),
    },
  };
  const prose = proseFindings(all);
  const paging = paginationFindings(all);
  const domain = domainFindings(all);
  const flongTotals = Object.keys(flong).length ? {
    typescriptOk: count(all, s => flong[s.name]?.typescript?.ok), pythonOk: count(all, s => flong[s.name]?.python?.ok),
    dtsChars: sum(s => flong[s.name]?.typescript?.dtsChars ?? 0), pyChars: sum(s => flong[s.name]?.python?.moduleChars ?? 0), pyiChars: sum(s => flong[s.name]?.python?.stubChars ?? 0),
    rawCharsOfGenerated: sum(s => flong[s.name]?.typescript?.ok ? s.chars : 0),
    tscErrors: sum(s => flong[s.name]?.typescript?.typeErrors ?? 0), mypyErrors: sum(s => flong[s.name]?.python?.typeErrors ?? 0),
  } : null;

  const servers = all.map(({ props, walks, paging: pg, ...s }) => ({
    ...s,
    outputSchemaShare: pct(s.withOutputSchema, s.tools), describedShare: pct(s.described, s.properties),
    constrainedPropsShare: pct(s.constrainedProps, s.properties), toolsConstrainedShare: pct(s.toolsConstrained, s.tools),
    toolsConstrainedNoDefaultShare: pct(s.toolsConstrainedNoDefault, s.tools),
    structuredOutputShare: pct(s.outputKinds.structured, s.tools),
    paging: Object.fromEntries(["cursor/token", "page number", "offset/limit", "limit only"].map(k => [k, count(pg, p => p.kind === k)])),
    pagingTools: pg.filter(p => p.kind).map(p => ({ tool: p.tool, kind: p.kind, names: p.names, outputNext: p.outputNext })),
    flong: flong[s.name] ?? null,
  }));
  fs.writeFileSync(path.join(here, "summary.json"), JSON.stringify({ generatedAt: new Date().toISOString(), totals, flong: flongTotals, servers, prose, pagination: paging, domain }, null, 1) + "\n");

  // ---- markdown ----
  const out: string[] = [];
  const row = (cells: (string | number)[]) => out.push(`| ${cells.join(" | ")} |`);
  out.push("## Servers\n");
  const head = ["server", "tools", "chars", "~tokens", "desc med/max", "outputSchema (structured)", "props", "described", "constrained props", "constrained tools", "excl. default", "paging (cur/page/off/lim)", "depth"];
  const fl = Object.keys(flong).length > 0;
  if (fl) head.push("TS d.mts chars", "Py .py chars", "Py .pyi chars", "flong");
  row(head); row(head.map(() => "---"));
  const pctCell = (x: number) => `${x}%`;
  for (const s of servers) {
    const cells: (string | number)[] = [s.name, s.tools, s.chars, s.tokens, `${s.descriptionMedian}/${s.descriptionMax}`, `${s.outputSchemaShare}% (${s.structuredOutputShare}%)`, s.properties, `${s.describedShare}%`, `${s.constrainedPropsShare}%`, `${s.toolsConstrainedShare}%`, `${s.toolsConstrainedNoDefaultShare}%`, `${s.paging["cursor/token"]}/${s.paging["page number"]}/${s.paging["offset/limit"]}/${s.paging["limit only"]}`, s.maxDepth];
    if (fl) {
      const f = s.flong;
      const status = !f ? "–" : [f.typescript?.ok ? (f.typescript.typeErrors ? `TS ${f.typescript.typeErrors} err` : "TS ok") : "TS refused", f.python?.ok ? (f.python.typeErrors ? `Py ${f.python.typeErrors} err` : "Py ok") : "Py refused"].join(", ");
      cells.push(f?.typescript?.dtsChars ?? "–", f?.python?.moduleChars ?? "–", f?.python?.stubChars ?? "–", status);
    }
    row(cells);
  }
  const t = totals;
  const totalCells: (string | number)[] = [`**total (${t.servers})**`, t.tools, t.chars, t.tokens, `${t.descriptionMedian}/${t.descriptionMax}`, `${t.outputSchemaShare}% (${pct(t.outputKinds.structured, t.tools)}%)`, t.properties, `${t.describedShare}%`, `${t.constrainedPropsShare}%`, `${t.toolsConstrainedShare}%`, `${t.toolsConstrainedNoDefaultShare}%`, `${paging.kinds["cursor/token"] ?? 0}/${paging.kinds["page number"] ?? 0}/${paging.kinds["offset/limit"] ?? 0}/${paging.kinds["limit only"] ?? 0}`, t.maxDepth];
  if (fl && flongTotals) totalCells.push(flongTotals.dtsChars, flongTotals.pyChars, flongTotals.pyiChars, `TS ${flongTotals.typescriptOk}/${t.servers}, Py ${flongTotals.pythonOk}/${t.servers}; tsc ${flongTotals.tscErrors} err, mypy ${flongTotals.mypyErrors} err`);
  row(totalCells);
  if (flongTotals) out.push("", `Generated declarations against the raw tools/list JSON of the same servers (${flongTotals.rawCharsOfGenerated} chars): TS d.mts ${pct(flongTotals.dtsChars, flongTotals.rawCharsOfGenerated)}%, Python .pyi ${pct(flongTotals.pyiChars, flongTotals.rawCharsOfGenerated)}%.`);
  out.push("", "\"constrained\": the property carries at least one keyword a type can't express (a `default: null` alone doesn't count); \"excl. default\": the same, ignoring `default`.");
  const m = t.medianServer;
  out.push(`Median over servers: outputSchema ${pctCell(m.outputSchemaShare)}, structured outputSchema ${pctCell(m.structuredOutputShare)}, described ${pctCell(m.describedShare)}, constrained props ${pctCell(m.constrainedPropsShare)}, constrained tools ${pctCell(m.toolsConstrainedShare)}, excl. default ${pctCell(m.toolsConstrainedNoDefaultShare)}.`);
  out.push(`Output schemas: ${t.withOutputSchema}/${t.tools} tools have one: ${t.outputKinds.structured} structured, ${t.outputKinds.wrapper} a single string/untyped wrapper such as {result: string}, ${t.outputKinds.empty} with no properties. Servers with any structured output schema: ${t.serversWithStructuredOutput}/${t.servers}.`);
  out.push(`Servers with any outputSchema: ${t.serversWithAnyOutputSchema}/${t.servers}. Tools with annotations: ${t.withAnnotations}/${t.tools}. Tool descriptions are ${t.sizeDistribution.descriptionShareOfChars}% of tools/list characters, tool and property descriptions together ${t.sizeDistribution.allDescriptionsShareOfChars}%. Median server: ${t.sizeDistribution.toolsMedianPerServer} tools, ${t.sizeDistribution.tokensMedianPerServer} tokens; ${t.sizeDistribution.serversOver10kTokens} servers over 10k tokens, ${t.sizeDistribution.serversOver25kTokens} over 25k.`);

  out.push("", "## Constraint keywords on input properties\n");
  row(["keyword", "properties", "share of properties"]); row(["---", "---", "---"]);
  for (const kw of KEYWORDS) row([kw, t.keywordCounts[kw], `${t.keywordShares[kw]}%`]);
  row(["default (non-null)", t.nonNullDefaults, `${pct(t.nonNullDefaults, t.properties)}%`]);
  out.push("", `Formats: ${Object.entries(domain.formats).sort((a, b) => b[1] - a[1]).map(([f, n]) => `${f} ${n}`).join(", ")}`);

  out.push("", "## Constraints stated only in prose (input property descriptions)\n");
  row(["pattern", "descriptions matching", "with no matching keyword", "…that state a number", "servers"]); row(["---", "---", "---", "---", "---"]);
  for (const r of prose.rows) row([r.label, r.matches, r.proseOnly, r.proseOnlyWithNumber, r.servers]);
  const nb = prose.numericBoundsOnlyInProse;
  out.push("", "\"…that state a number\": for the bound patterns, a number follows the bound word within the sentence (\"the maximum is 1000\", \"up to 3\"); for the others, the description contains a digit.");
  out.push("", `Numeric bounds stated only in prose: ${nb.properties} properties in ${nb.servers} servers (${Object.entries(nb.byServer).slice(0, 8).map(([sv, n]) => `${sv} ${n}`).join(", ")}).`);
  out.push(`Properties with at least one prose-only constraint: ${prose.propsWithProseOnlyConstraint}. Tool descriptions stating a numeric limit (up to/at most/max N): ${prose.toolDescriptionsStatingNumericLimits}.`, "");
  for (const e of prose.examples) out.push(`- [${e.label}] \`${e.where}\`: ${JSON.stringify(e.text)}`);

  out.push("", "## Pagination\n");
  out.push(`Tools by convention: ${Object.entries(paging.kinds).map(([kk, n]) => `${kk} ${n} (${paging.serversByKind[kk]?.length ?? 0} servers)`).join(", ")}. Paged tools (cursor, page or offset): ${paging.pagedTools} in ${paging.serversWithPagedTools} servers (${paging.serversMixingConventions} of them use more than one set of paging properties); with an outputSchema: ${paging.pagedWithOutputSchema}; whose outputSchema has a next-cursor/has-more field: ${paging.pagedWithOutputNextField}. after/before properties that are time filters, not cursors: ${paging.timeFilterProperties}.`, "");
  row(["convention", "properties", "tools", "servers", "output next field"]); row(["---", "---", "---", "---", "---"]);
  for (const c of paging.conventions.filter(c => c.kind !== "limit only").slice(0, 25)) row([c.kind, c.names, c.tools, c.servers.join(", "), `${c.withOutputNext}/${c.tools}`]);
  const limitOnly = paging.conventions.filter(c => c.kind === "limit only");
  out.push("", `Limit only (no way to fetch the next page): ${limitOnly.reduce((n, c) => n + c.tools, 0)} tools; names: ${limitOnly.slice(0, 12).map(c => `${c.names} ×${c.tools}`).join("; ")}`);

  out.push("", "## Identifiers, money and time\n");
  const d = domain;
  out.push(`- Id properties: ${d.ids.count} (${d.ids.share}% of input properties); by type ${JSON.stringify(d.ids.byType)}; with pattern/format ${d.ids.withPatternOrFormat}; described ${d.ids.described}. Id names reused by ≥2 tools of a server: ${d.ids.namesUsedByTwoOrMoreTools} of ${d.ids.distinctNamesPerServerSum} distinct names, ${d.ids.usesOfThoseNames} tools use them (e.g. ${d.ids.reusedExamples.join(", ")}).`);
  out.push(`- Money properties: ${d.money.count}; by type ${JSON.stringify(d.money.byType)}; description states unit/currency ${d.money.unitOrCurrencyInDescription}; currency properties ${d.money.currencyProperties}.`);
  for (const e of d.money.examples.slice(0, 6)) out.push(`  - ${e}`);
  out.push(`- Time: ${d.time.formatDateTime} properties with format date-time/date/time/duration; ${d.time.dateNamedWithoutFormat} date-named properties without a format (${d.time.dateNamedWithoutFormatButIsoInProse} of them say ISO 8601/RFC 3339/timestamp in prose). Durations: ${d.time.durations}, ${d.time.durationsWithUnitInNameOrDescription} state their unit in name or description; without: ${d.time.durationExamples.join(", ")}.`);

  out.push("", "## Schema features (share of tools whose inputSchema uses it)\n");
  row(["feature", "tools", "share", "output schemas"]); row(["---", "---", "---", "---"]);
  for (const f of FEATURES) row([f, t.features[f], `${t.featureShares[f]}%`, t.outputFeatures[f]]);
  out.push("", `Max object nesting depth in an inputSchema: ${t.maxDepth}.`);
  console.log(out.join("\n"));
}
