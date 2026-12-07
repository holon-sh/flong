// A Gemini model as the agent, behind the one Anthropic SDK call the harness makes (client.messages.create), so the
// episode loop, sandbox, limits and grading are the same as for Claude (pilots/pilot11-plan.md). Requests go to
// the Gemini API's generateContent; the key comes from GEMINI_API_KEY and is sent in a header, never in a URL.
//
// What maps to what:
//   system -> systemInstruction; tools -> functionDeclarations (their JSON Schema as parametersJsonSchema);
//   effort -> thinkingConfig.thinkingLevel; max_tokens -> maxOutputTokens; cache_control is ignored (Gemini caches
//   repeated prefixes by itself). A response's function calls become tool_use blocks and its text text blocks;
//   thought parts are dropped from the transcript but sent back as they came, with their thought signatures, as
//   Gemini requires. Usage: prompt tokens less cached ones are input, cached ones are cache reads, and response
//   plus thinking tokens are output.

const API = "https://generativelanguage.googleapis.com/v1beta";
const REFUSAL = new Set(["SAFETY", "PROHIBITED_CONTENT", "BLOCKLIST", "SPII", "RECITATION", "IMAGE_SAFETY"]);
let calls = 0;
const names = new Map<string, { name: string; id?: string }>();  // tool_use id -> the function call, for its response

async function post(model: string, body: unknown) {
  for (let attempt = 0; ; attempt++) {
    const res = await fetch(`${API}/models/${model}:generateContent`, {
      method: "POST", headers: { "x-goog-api-key": process.env.GEMINI_API_KEY!, "content-type": "application/json" }, body: JSON.stringify(body),
    });
    if (res.ok) return res.json() as Promise<any>;
    const text = await res.text();
    if (attempt < 6 && (res.status === 429 || res.status >= 500)) { await new Promise((r) => setTimeout(r, 2 ** attempt * 5_000)); continue; }
    throw new Error(`Gemini ${model}: HTTP ${res.status} ${text.slice(0, 300)}`);
  }
}

function contents(messages: any[]) {
  return messages.map((m) => {
    if (m.role === "assistant") return { role: "model", parts: m.content._gemini ?? m.content.map((b: any) => b.type === "tool_use" ? { functionCall: { name: b.name, args: b.input } } : { text: b.text ?? "" }) };
    if (typeof m.content === "string") return { role: "user", parts: [{ text: m.content }] };
    return {
      role: "user",
      parts: m.content.map((r: any) => r.type === "tool_result"
        ? { functionResponse: { name: names.get(r.tool_use_id)?.name ?? "unknown", ...(names.get(r.tool_use_id)?.id ? { id: names.get(r.tool_use_id)!.id } : {}), response: r.is_error ? { error: r.content } : { output: r.content } } }
        : { text: r.text ?? "" }),
    };
  });
}

export function geminiClient() {
  return {
    messages: {
      async create(p: any) {
        const res = await post(p.model, {
          ...(p.system ? { systemInstruction: { parts: p.system.map((b: any) => ({ text: b.text })) } } : {}),
          contents: contents(p.messages),
          tools: [{ functionDeclarations: p.tools.map((t: any) => ({ name: t.name, description: t.description, parametersJsonSchema: t.input_schema })) }],
          generationConfig: { maxOutputTokens: p.max_tokens, ...(p.output_config?.effort ? { thinkingConfig: { thinkingLevel: p.output_config.effort } } : {}) },
        });
        const candidate = res.candidates?.[0];
        const parts: any[] = candidate?.content?.parts ?? [];
        const content: any[] = [];
        for (const part of parts) {
          if (part.thought) continue;
          if (part.functionCall) {
            const id = `gemini_${++calls}`;
            names.set(id, { name: part.functionCall.name, id: part.functionCall.id });
            content.push({ type: "tool_use", id, name: part.functionCall.name, input: part.functionCall.args ?? {} });
          } else if (typeof part.text === "string" && part.text) content.push({ type: "text", text: part.text });
        }
        // Sent back as Gemini gave it, thought signatures included; not part of the saved transcript.
        Object.defineProperty(content, "_gemini", { value: parts, enumerable: false });
        const reason: string = candidate?.finishReason ?? (res.promptFeedback?.blockReason ? "SAFETY" : "STOP");
        const u = res.usageMetadata ?? {};
        const cached = u.cachedContentTokenCount ?? 0;
        return {
          content,
          stop_reason: content.some((b) => b.type === "tool_use") ? "tool_use" : reason === "MAX_TOKENS" ? "max_tokens" : REFUSAL.has(reason) ? "refusal" : "end_turn",
          gemini_finish_reason: reason,
          usage: { input_tokens: (u.promptTokenCount ?? 0) - cached, cache_read_input_tokens: cached, cache_creation_input_tokens: 0, output_tokens: (u.candidatesTokenCount ?? 0) + (u.thoughtsTokenCount ?? 0) },
        };
      },
    },
  };
}
