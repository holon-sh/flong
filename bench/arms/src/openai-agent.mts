// GPT, GLM and DeepSeek as the agent, behind the one Anthropic SDK call the harness makes (client.messages.create),
// as src/gemini-agent.mts does for Gemini: the episode loop, sandbox, limits and grading stay the same for every
// model. Each key comes from the environment and is sent in a header.
//
// Two wire formats:
//   chat       POST <base>/chat/completions   Z.ai (GLM) and Together (DeepSeek)
//   responses  POST <base>/responses          OpenAI: its docs ask for the Responses API when a reasoning model
//              calls tools, because the model's reasoning items are handed back with each tool result
//
// What maps to what:
//   system -> a system message (chat) or `instructions` (responses); tools -> function tools; max_tokens ->
//   max_tokens (chat) or max_output_tokens (responses); output_config.effort -> the field models.json names for
//   the model (reasoning_effort, or reasoning.effort), with the model's `request` merged in. cache_control is
//   ignored: these vendors cache repeated prefixes by themselves. Tool results carry no error flag in either
//   format; a failed call's text already says so.
//   What the model returned goes back as it came (chat: content, tool_calls and its reasoning text under the key it
//   arrived in; responses: the output items, encrypted reasoning included), not rebuilt from the transcript.
//   An episode's requests share a prompt_cache_key, new for each episode, where the vendor takes one: the turns of
//   one episode reach the same cache, and no episode reads a prefix another wrote (pilots/pilot11-plan.md).
//   Usage: prompt tokens less cached and cache-written ones are input; thinking tokens are part of output.

import { randomUUID } from "node:crypto";
import { modelOf, reasoning, type Provider } from "./models.mts";

const VENDORS: Partial<Record<Provider, { wire: "chat" | "responses"; base: string; key: string; cacheKey: boolean }>> = {
  openai: { wire: "responses", base: process.env.OPENAI_BASE_URL ?? "https://api.openai.com/v1", key: "OPENAI_API_KEY", cacheKey: true },
  zai: { wire: "chat", base: process.env.ZAI_BASE_URL ?? "https://api.z.ai/api/paas/v4", key: "ZAI_API_KEY", cacheKey: false },
  together: { wire: "chat", base: process.env.TOGETHER_BASE_URL ?? "https://api.together.xyz/v1", key: "TOGETHER_API_KEY", cacheKey: true },
};
export const keyFor = (provider: Provider): string | undefined => VENDORS[provider]?.key;

const RETRIES = Number(process.env.OPENAI_AGENT_RETRIES ?? 6);
async function post(url: string, key: string, body: unknown): Promise<any> {
  for (let attempt = 0; ; attempt++) {
    let status = 0, text = "";
    try {
      const res = await fetch(url, { method: "POST", headers: { authorization: `Bearer ${key}`, "content-type": "application/json" }, body: JSON.stringify(body), signal: AbortSignal.timeout(600_000) });
      if (res.ok) return await res.json();
      status = res.status; text = await res.text();
    } catch (e) { text = String((e as Error).message ?? e); }
    // A dropped connection, a rate limit or a server error is tried again; anything else is the request's fault.
    if (attempt < RETRIES && (status === 0 || status === 429 || status >= 500)) { await new Promise((r) => setTimeout(r, 2 ** attempt * 5_000)); continue; }
    throw Object.assign(new Error(`${url}: ${status ? `HTTP ${status}` : "no response"} ${text.slice(0, 300)}`), { status: status || undefined });
  }
}

// A tool call's arguments as an object. Arguments that are not JSON are not guessed at: the call is not run, and
// the model is told (agent.mts turns input_error into the call's error result).
function args(raw: unknown): { input: Record<string, unknown>; input_error?: string } {
  if (raw && typeof raw === "object") return { input: raw as Record<string, unknown> };
  try {
    const v = JSON.parse(String(raw ?? "") || "{}");
    if (v && typeof v === "object" && !Array.isArray(v)) return { input: v };
  } catch {}
  return { input: {}, input_error: `the arguments of this call are not a JSON object: ${String(raw).slice(0, 200)}` };
}
const resultText = (r: any) => (typeof r.content === "string" ? r.content : JSON.stringify(r.content));
const raw = (content: any[], value: unknown) => Object.defineProperty(content, "_raw", { value, enumerable: false });  // sent back, not saved
const need = (n: unknown, what: string, usage: unknown) => {
  if (typeof n !== "number" || !Number.isFinite(n)) throw new Error(`no ${what} in the response's usage: ${JSON.stringify(usage ?? null).slice(0, 300)}`);
  return n;
};

function chatMessages(p: any) {
  const out: any[] = p.system ? [{ role: "system", content: p.system.map((b: any) => b.text).join("\n\n") }] : [];
  for (const m of p.messages) {
    if (m.role === "assistant") {
      out.push(m.content._raw ?? {
        role: "assistant", content: m.content.filter((b: any) => b.type === "text").map((b: any) => b.text).join("\n") || null,
        tool_calls: m.content.filter((b: any) => b.type === "tool_use").map((b: any) => ({ id: b.id, type: "function", function: { name: b.name, arguments: JSON.stringify(b.input) } })),
      });
    } else if (typeof m.content === "string") out.push({ role: "user", content: m.content });
    else for (const r of m.content) out.push(r.type === "tool_result" ? { role: "tool", tool_call_id: r.tool_use_id, content: resultText(r) } : { role: "user", content: r.text ?? "" });
  }
  return out;
}

function fromChat(res: any) {
  const choice = res.choices?.[0], msg = choice?.message;
  if (!msg) throw new Error(`no message in the response: ${JSON.stringify(res).slice(0, 300)}`);
  if (choice.finish_reason === "network_error") throw new Error("the vendor reported a network error (finish_reason network_error)");
  const content: any[] = [];
  if (typeof msg.content === "string" && msg.content) content.push({ type: "text", text: msg.content });
  for (const [i, c] of (msg.tool_calls ?? []).entries()) content.push({ type: "tool_use", id: c.id ?? `call_${randomUUID()}_${i}`, name: c.function?.name, ...args(c.function?.arguments) });
  // The message as it goes back: what the model said and called, with its reasoning under the key it came in.
  const back: any = { role: "assistant", content: msg.content ?? null };
  if (msg.tool_calls?.length) back.tool_calls = msg.tool_calls.map((c: any, i: number) => ({ ...c, id: content.filter((b) => b.type === "tool_use")[i].id }));
  for (const k of ["reasoning_content", "reasoning"]) if (msg[k]) back[k] = msg[k];
  raw(content, back);
  const u = res.usage, prompt = need(u?.prompt_tokens, "prompt_tokens", u), cached = u.prompt_tokens_details?.cached_tokens ?? u.cached_tokens ?? 0;
  return {
    content, finish_reason: choice.finish_reason,
    stop_reason: content.some((b) => b.type === "tool_use") ? "tool_use" : choice.finish_reason === "length" ? "max_tokens" : ["sensitive", "content_filter"].includes(choice.finish_reason) ? "refusal" : "end_turn",
    usage: { input_tokens: prompt - cached, cache_read_input_tokens: cached, cache_creation_input_tokens: 0, output_tokens: need(u.completion_tokens, "completion_tokens", u), raw: u },
  };
}

function responsesInput(p: any) {
  const out: any[] = [];
  for (const m of p.messages) {
    if (m.role === "assistant") {
      out.push(...(m.content._raw ?? m.content.map((b: any) => b.type === "tool_use"
        ? { type: "function_call", call_id: b.id, name: b.name, arguments: JSON.stringify(b.input) }
        : { role: "assistant", content: b.text ?? "" })));
    } else if (typeof m.content === "string") out.push({ role: "user", content: m.content });
    else for (const r of m.content) out.push(r.type === "tool_result" ? { type: "function_call_output", call_id: r.tool_use_id, output: resultText(r) } : { role: "user", content: r.text ?? "" });
  }
  return out;
}

function fromResponses(res: any) {
  if (res.status === "failed" || res.error) throw new Error(`the response failed: ${JSON.stringify(res.error ?? res.status).slice(0, 300)}`);
  const items: any[] = res.output ?? [], content: any[] = [];
  let refused = false;
  for (const item of items) {
    if (item.type === "function_call") content.push({ type: "tool_use", id: item.call_id, name: item.name, ...args(item.arguments) });
    else if (item.type === "message") for (const part of item.content ?? []) {
      if (part.type === "output_text" && part.text) content.push({ type: "text", text: part.text });
      else if (part.type === "refusal") { refused = true; if (part.refusal) content.push({ type: "text", text: part.refusal }); }
    }
  }
  raw(content, items);
  const why = res.incomplete_details?.reason;
  const u = res.usage, input = need(u?.input_tokens, "input_tokens", u), d = u.input_tokens_details ?? {}, read = d.cached_tokens ?? 0, write = d.cache_write_tokens ?? 0;
  return {
    content, finish_reason: why ?? res.status,
    stop_reason: content.some((b) => b.type === "tool_use") ? "tool_use" : why === "max_output_tokens" ? "max_tokens" : refused || why === "content_filter" ? "refusal" : "end_turn",
    usage: { input_tokens: input - read - write, cache_read_input_tokens: read, cache_creation_input_tokens: write, output_tokens: need(u.output_tokens, "output_tokens", u), raw: u },
  };
}

export function openaiClient() {
  // One key per episode. The harness passes the same messages array, growing, for every turn of an episode.
  const episodes = new WeakMap<object, string>();
  return {
    messages: {
      async create(p: any) {
        const model = modelOf(p.model), vendor = VENDORS[model.provider];
        if (!vendor) throw new Error(`${p.model}: src/openai-agent.mts does not serve ${model.provider}`);
        const key = process.env[vendor.key];
        if (!key) throw new Error(`${vendor.key} is not set (${p.model})`);
        if (!episodes.has(p.messages)) episodes.set(p.messages, `episode-${randomUUID()}`);
        const cache = vendor.cacheKey ? { prompt_cache_key: episodes.get(p.messages) } : {};
        const setting = p.output_config?.effort ? reasoning(model, p.output_config.effort) : model.request;
        if (vendor.wire === "chat") return fromChat(await post(`${vendor.base}/chat/completions`, key, {
          model: model.apiModel, messages: chatMessages(p), max_tokens: p.max_tokens, ...cache, ...setting,
          ...(p.tools.length ? { tools: p.tools.map((t: any) => ({ type: "function", function: { name: t.name, description: t.description, parameters: t.input_schema } })) } : {}),
        }));
        return fromResponses(await post(`${vendor.base}/responses`, key, {
          model: model.apiModel, input: responsesInput(p), max_output_tokens: p.max_tokens, ...cache, ...setting,
          ...(p.system ? { instructions: p.system.map((b: any) => b.text).join("\n\n") } : {}),
          tools: p.tools.map((t: any) => ({ type: "function", name: t.name, description: t.description, parameters: t.input_schema, strict: false })),
          // Nothing is kept on OpenAI's side: each request carries the conversation, reasoning items included.
          store: false, include: ["reasoning.encrypted_content"],
        }));
      },
    },
  };
}
