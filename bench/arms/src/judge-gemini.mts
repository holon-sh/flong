// MCP-Atlas's own judge model, Gemini 3.1 Pro, through the Gemini API's batch mode (half price), graded as MCP-Atlas's
// scorer grades (services/scoring/score_claims.py): the same prompt and schema as the Claude judge (src/bench-atlas.mts),
// temperature 0, JSON output, and a response over 500,000 characters cut with MCP-Atlas's note. Pilots 9 and 10 used
// Gemini's default temperature (pilots/pilot9-plan.md, amendment 5); temperature 0 from 7 December 2026.
//
// The key comes from GEMINI_API_KEY and is sent in a header, never in a URL.

import { judgePrompt, SCHEMA, SCORE } from "./bench-atlas.mts";

export const GEMINI_JUDGE = "gemini-3.1-pro-preview";
const API = process.env.GEMINI_BASE_URL ?? "https://generativelanguage.googleapis.com/v1beta";  // the override is for src/offline-check.mts
// Batch price per million tokens, prompts up to 200,000 tokens: input $1, output (response and thinking) $6.
const PRICE = { in: 1, out: 6 };
export const geminiCost = { usd: 0 };
// One claim's cost, for checking the cap before batches are sent: at temperature 0 the regrade of pilots 7, 9 and 10
// cost $0.0024-0.0025 per claim (8,152 claims), so 0.0027 leaves a margin without refusing batches that would fit.
const EST = 0.0027;

async function api(method: string, url: string, body?: unknown) {
  for (let attempt = 0; ; attempt++) {
    const res = await fetch(url, { method, headers: { "x-goog-api-key": process.env.GEMINI_API_KEY!, "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined });
    if (res.ok) return res.json() as Promise<any>;
    const text = await res.text();
    if (attempt < 5 && (res.status === 429 || res.status >= 500)) { await new Promise((r) => setTimeout(r, 2 ** attempt * 5_000)); continue; }
    throw new Error(`${method} ${url.replace(API, "")}: HTTP ${res.status} ${text.slice(0, 300)}`);
  }
}

// MCP-Atlas's cut for an oversized response, with its note.
const truncate = (text: string) => (text.length > 500_000 ? text.slice(0, 500_000) + "\n\n[TRUNCATED — original response was too long]" : text);

const request = (claim: string, text: string) => ({
  contents: [{ role: "user", parts: [{ text: judgePrompt(claim, text) }] }],
  generationConfig: { temperature: 0, responseMimeType: "application/json", responseJsonSchema: SCHEMA },
});

// Like batchJudge in bench-atlas.mts: null for an answer whose claims could not all be graded. Stops sending new
// batches that would take the spend past capUsd, by estimate, and leaves the rest ungraded. With resume, the first attempt's
// chunks are not sent again: chunk k collects the earlier batch resume[k], sent for the same items in the same order
// (same runs, seed and options), and is refused unless that batch holds exactly the chunk's claims.
export async function batchGeminiJudge(items: { claims: string[]; response: string }[], { model = GEMINI_JUDGE, capUsd = Infinity, chunk = 300, log = console.log, resume = [] as string[] } = {}) {
  const res = items.map((it) => (!it.response.trim() || it.response.startsWith("ERROR:"))
    ? { perClaim: it.claims.map((claim) => ({ claim, outcome: "not_fulfilled", reason: "empty response" })), usd: 0, done: true }
    : { perClaim: it.claims.map((claim) => ({ claim, outcome: "", reason: "" })), usd: 0, done: false });
  let todo: [number, number][] = items.flatMap((it, i) => res[i].done ? [] : it.claims.map((_, j) => [i, j] as [number, number]));
  for (let attempt = 0; attempt < 3 && todo.length; attempt++) {
    const failed: [number, number][] = [];
    // Every chunk of an attempt is sent at once and collected as it ends, so the batches run side by side. The cap
    // is checked before sending, against the spend so far plus an estimate for each chunk (EST per claim).
    const parts: { part: [number, number][]; k: number; earlier?: string }[] = [];
    let planned = geminiCost.usd;
    for (let k = 0; k < todo.length; k += chunk) {
      const part = todo.slice(k, k + chunk), earlier = attempt === 0 ? resume[k / chunk] : undefined;
      if (!earlier && planned + part.length * EST > capUsd) { log(`spend cap $${capUsd}: ${todo.length - k} claims left ungraded`); failed.push(...todo.slice(k)); break; }
      if (!earlier) planned += part.length * EST;
      parts.push({ part, k, earlier });
    }
    const ops = [];
    for (const p of parts) {
      const op = p.earlier ? await api("GET", `${API}/${p.earlier}`) : await api("POST", `${API}/models/${model}:batchGenerateContent`, { batch: { display_name: `atlas-judge-${Date.now()}`, input_config: { requests: { requests: p.part.map(([i, j]) => ({ request: request(items[i].claims[j], truncate(items[i].response)), metadata: { key: `i${i}-c${j}` } })) } } } });
      log(`gemini batch ${op.name}: ${p.part.length} claims (attempt ${attempt + 1}${p.earlier ? ", collected from the earlier batch" : ""})`);
      ops.push(op);
    }
    await Promise.all(parts.map(async ({ part, earlier }, n) => {
      let b = ops[n];
      const name = b.name as string;
      while (!b.done) { await new Promise((r) => setTimeout(r, 30_000)); b = await api("GET", `${API}/${name}`); }
      const out = b.response?.inlinedResponses?.inlinedResponses ?? b.metadata?.output?.inlinedResponses?.inlinedResponses ?? [];
      if (earlier) {
        const want = part.map(([i, j]) => `i${i}-c${j}`).sort().join(), got = out.map((r: any) => r.metadata?.key ?? "").sort().join();
        if (want !== got) throw new Error(`${earlier} does not hold this chunk's claims; were the runs, seed or options changed?`);
      }
      const seen = new Set<string>();
      for (const [m, r] of out.entries()) {
        const key: string = r.metadata?.key ?? (part[m] ? `i${part[m][0]}-c${part[m][1]}` : "");
        const [i, j] = key.slice(1).split("-c").map(Number);
        try {
          if (r.error || !r.response) throw new Error(JSON.stringify(r.error ?? "no response"));
          const u = r.response.usageMetadata ?? {};
          const cost = ((u.promptTokenCount ?? 0) * PRICE.in + ((u.candidatesTokenCount ?? 0) + (u.thoughtsTokenCount ?? 0)) * PRICE.out) / 1e6;
          res[i].usd += cost; geminiCost.usd += cost;
          const text = (r.response.candidates?.[0]?.content?.parts ?? []).filter((p: any) => !p.thought).map((p: any) => p.text ?? "").join("");
          const o = JSON.parse(text);
          if (!(o.coverage_outcome in SCORE)) throw new Error(`outcome ${o.coverage_outcome}`);
          res[i].perClaim[j] = { claim: items[i].claims[j], outcome: o.coverage_outcome, reason: String(o.justification).slice(0, 400) };
          seen.add(key);
        } catch { /* left for the next attempt */ }
      }
      for (const [i, j] of part) if (!seen.has(`i${i}-c${j}`)) failed.push([i, j]);
      log(`  ${name}: graded ${part.length - part.filter(([i, j]) => !seen.has(`i${i}-c${j}`)).length} of ${part.length}; gemini spend $${geminiCost.usd.toFixed(2)}`);
    }));
    todo = failed;
  }
  const ungraded = new Set(todo.map(([i]) => i));
  const coverage = (p: { outcome: string }[]) => Math.round((p.reduce((n, c) => n + (SCORE[c.outcome] ?? 0), 0) / p.length) * 1000) / 1000;
  return res.map((r, i) => ungraded.has(i) ? null : { coverage: r.done ? 0 : coverage(r.perClaim), perClaim: r.perClaim, usd: r.usd });
}
