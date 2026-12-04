# Does type-checking help MCP code mode?

A benchmark of code mode with flong-generated TypeScript clients, December 2026.

## Summary

We gave three Claude models (Haiku 5.5, Sonnet 5.5, Opus 5.5) a stateful MCP server and 22 tasks. Each task ran under seven setups, from plain tool calling to code mode gated by `tsc --strict` against a flong client. The suite ran twice: once against a conventional API and once against the same API published with unfamiliar names and shapes. That's 2,772 episodes, costing $39.65. Separately, we injected 532 mistakes into correct programs to see where each one surfaces with and without the checker.

1. **Task success didn't separate the setups.** All seven passed 97–100% of episodes on both suites. Across 72 paired McNemar tests, one was nominally significant: for Sonnet on the standard API, D beat F 6 to 0 (p = 0.031, uncorrected). It doesn't survive a correction for multiple tests.
2. **What the model was shown about the API decided how many calls the server rejected.** The three setups whose prompts held the tools' full JSON Schemas (A, B, E) made zero rejected calls in 1,188 episodes. With flong's declarations alone (setup C), the server rejected 1.48 calls per episode on the conventional API and 3.85 on the unfamiliar one, and episodes took 1.2 and 2.9 more turns.
3. **The checker recovered part of that loss, not all of it.** Adding the `tsc` gate (D) cut rejected calls by 42% and 60%. Models often opted out of the gate with `as any`: Opus did so in its first program in all 66 of its D episodes on the unfamiliar API. Rejecting escape hatches (F) cut rejected calls by a further 71% and 67%. TypeScript can't express limits like "at most 50", so those calls still reached the server.
4. **Two separate things were missing from flong's declarations.** Showing the same shapes as stripped JSON Schemas (G) removed every naming and shape error. What remained (104 and 111 calls) were all page sizes over the schema's limit of 50, a fact only the full schema carries. With full schemas (E), rejected calls fell to zero.
5. **When a mistake does happen, the checker catches nearly all of them, and catches them early.** In the injection study it caught 233 of 233 real mistakes on the conventional API and 257 of 267 on the unfamiliar one, all before any call. Without it, 19 mistakes on the conventional API and 33 on the unfamiliar one gave a wrong result with no error, or would have once results ran past one page. Six or seven left partial writes behind; with it, none did. Its gaps were conditional spreads, values that flow into `unknown`, and any mistake that keeps the types right.

**For flong:** put JSON Schema descriptions, defaults and limits into the generated declarations, as JSDoc. Validate arguments against the embedded schema in the generated client before calling the server. If flong offers a code-mode gate, reject `any` and its cousins.

## 1. Question

Code mode has the model write a program against an API instead of making one tool call per turn. Cloudflare's Code Mode and Anthropic's code-execution pattern both describe MCP tools to the model as TypeScript. Neither type-checks the model's program before running it.

flong generates typed clients for MCP servers, which makes a pre-execution check possible. The question was whether that check makes agents more reliable, and how its effect compares with the format of the documentation.

## 2. Method

### 2.1 Server and suites

The server is a stateful shop: 64 customers, 320 orders, 27 products, 3 warehouses and 24 tickets, generated from a fixed seed. It exposes 15 tools through the official MCP SDK. The schemas use features common on real servers: nested objects, enums, a `oneOf` union, cursor pagination, a numeric limit (`maximum: 50` on page size), formats and patterns. Every tool has an output schema except `report_sales`, which returns JSON text. The server validates arguments strictly (`additionalProperties: false`) and logs every call.

There are two suites, sharing the data and handlers:

- **Standard:** conventional names (`orderId`, `totalCents`, `nextCursor`) and descriptive documentation.
- **Unfamiliar:** the same tools published the way many real APIs look:
  - snake_case names (`order_id`)
  - money as `{amount, currency}` objects in minor units
  - pages shaped `{data, has_more, next_page_token}`
  - stock keyed by warehouse
  - renamed concepts (tier → `plan`, tags → `labels`, quantity → `qty`)
  - one-line descriptions

  An adapter maps each call to the standard handler. For every task, a separate oracle written against this API reaches exactly the standard oracle's answer or final state, which shows the adapter keeps each task's meaning.

### 2.2 Tasks and grading

The 22 tasks fall in four categories: 3 lookups, 6 read-only aggregations over paginated data, 7 single writes with nested or union arguments, and 6 conditional multi-step workflows.

- **Answer tasks** pass when the last `ANSWER:` line matches and the shop's state is unchanged.
- **State tasks** pass when the shop's final state equals the oracle's after normalization. Normalization drops generated ids, timestamps and free text, sorts unordered lists, and compares objects regardless of key order.

A self-test checks that:
- every oracle type-checks and passes;
- answer tasks leave the shop unchanged and state tasks change it;
- a do-nothing run fails every state task;
- reordering object keys doesn't change a grade.

### 2.3 Setups

All code-mode setups (B–G) run programs through the same flong runtime client. They differ only in what the prompt shows and in what the gate checks.

| Setup | API described as | Gate before running |
|---|---|---|
| A | Native tool calls; each tool's JSON input schema | none (one call per turn) |
| B | Full JSON Schemas (input and output) | none |
| C | flong's TypeScript declarations | none |
| D | flong's TypeScript declarations | `tsc --strict` against the flong client |
| E | flong's declarations and full JSON Schemas | `tsc --strict` |
| F | flong's declarations | `tsc --strict`, plus rejecting `any`, `as unknown as`, `@ts-ignore`, `@ts-expect-error` |
| G | flong's declarations and JSON Schemas stripped to names, types, required fields and enums | `tsc --strict` |

All setups shared one tool-level description list, the same rules, `effort: medium`, adaptive thinking, at most 24 model turns, and prompt caching. Each (model, setup, task) ran three times.

### 2.4 Statistics

Pass rates carry Wilson 95% intervals. Setups are compared pairwise on the same (model, task, repetition) with exact McNemar tests for pass/fail, and with paired bootstrap 95% intervals (2,000 resamples) for per-episode counts, turns and cost.

## 3. Results

### 3.1 Task success is at ceiling

| Setup | Standard API | Unfamiliar API |
|---|---|---|
| A tool calls | 197/198 | 198/198 |
| B JSON Schema | 198/198 | 197/198 |
| C declarations | 194/198 | 197/198 |
| D declarations + tsc | 197/198 | 198/198 |
| E D + full schemas | 198/198 | 198/198 |
| F D, no escapes | 192/198 | 198/198 |
| G D + stripped schemas | 198/198 | 198/198 |

Per model, the lowest cell was Sonnet under F on the standard API (60/66). Its six failures came from three causes:

- in four episodes it read only the first page of customers or refunded orders;
- once it tested enum values with a real call, which shipped an order with one of its two packages;
- once it refunded without recording the line item.

None of these involve types. Pooled over models, D against F is 6 failures to 1 (p = 0.125). For Sonnet alone it is 6 to 0 (p = 0.031), but that's one of 72 paired tests and doesn't survive a correction for multiple tests. We read it as noise or a small effect of a stricter gate on Sonnet's process, not as evidence either way. Haiku's four failures under C were three partial refunds and one shipment. In the refund episode we read, the server rejected the call and Haiku then dropped the field (§3.3).

These tasks are within reach of all three models in every setup. Pass rate doesn't measure the difference between setups here, so the rest of this report uses rejected calls, turns and cost.

### 3.2 Rejected calls, turns and cost

| Setup | Rejected calls per episode (std / unfamiliar) | Episodes with one | Turns | Tokens | Cost per episode |
|---|---|---|---|---|---|
| A | 0 / 0 | 0% / 0% | 3.5 / 3.5 | 27.8k / 25.7k | $0.0227 / $0.0235 |
| B | 0 / 0 | 0% / 0% | 2.5 / 2.6 | 25.4k / 26.5k | $0.0091 / $0.0098 |
| C | 1.48 / 3.85 | 76% / 81% | 3.6 / 5.5 | 15.0k / 16.6k | $0.0113 / $0.0173 |
| D | 0.86 / 1.54 | 64% / 48% | 3.5 / 5.2 | 15.0k / 15.6k | $0.0118 / $0.0168 |
| E | 0 / 0 | 0% / 0% | 2.5 / 2.6 | 25.8k / 27.0k | $0.0101 / $0.0105 |
| F | 0.25 / 0.51 | 17% / 23% | 4.7 / 5.4 | 14.5k / 17.1k | $0.0136 / $0.0180 |
| G | 0.53 / 0.56 | 53% / 56% | 3.0 / 3.2 | 29.2k / 31.3k | $0.0120 / $0.0134 |

"Rejected" means the server refused the arguments: an unknown tool, a schema violation or a broken business rule. Paired differences, with 95% bootstrap intervals:

| Comparison | Rejected calls per episode, std | Unfamiliar |
|---|---|---|
| C − B (declarations instead of JSON Schema) | +1.48 [1.11, 2.02] | +3.85 [2.75, 5.10] |
| D − C (adding the tsc gate) | −0.62 [−1.06, −0.21] | −2.31 [−3.76, −1.23] |
| F − D (rejecting escape hatches) | −0.61 [−0.83, −0.41] | −1.03 [−1.48, −0.54] |
| G − D (adding stripped schemas) | −0.33 [−0.51, −0.18] | −0.98 [−1.37, −0.60] |
| E − G (adding descriptions and limits) | −0.53 [−0.59, −0.47] | −0.56 [−0.62, −0.50] |
| E − B (adding types and the gate to full schemas) | 0 [0, 0] | 0 [0, 0] |

Code mode with full schemas (B, E) needed about one turn fewer than plain tool calling (A) and cost 55–60% less per episode. Code mode with flong's declarations alone (C, D) used the fewest tokens, about 15k against 25–27k, but needed more turns and made more bad calls.

### 3.3 What flong's declarations leave out

flong's generated `index.d.mts` holds each tool's argument and result types. It holds none of the JSON Schema's descriptions, units, defaults, limits, formats or patterns. Two kinds of rejected calls followed, and G separates them.

**Naming and shape mistakes.** C's most common rejection on the unfamiliar API was an unknown argument (572 times). Models called `order_get({ id })`, or used `limit` and `query`, where the declarations said `order_id`, `page_size` and `q`. They also omitted required fields (111) and wrote enum values like `"UPS"` for `"ups"` (39).

Showing the same shapes again as JSON Schema with every fact TypeScript lacks removed (G) eliminated all of these, on both suites. The information was already in the declarations. The model just used it far more reliably when the prompt also listed it per tool as JSON.

**Facts TypeScript can't hold.** Every one of G's rejected calls (104 standard, 111 unfamiliar) was a page size above the schema's `maximum: 50`. Models asked for `limit: 100` or `page_size: 200`. B and E, whose schemas include the limit, never did.

Without the checker, server errors are the model's only feedback. They say what was wrong, not where the field belongs. In one Haiku episode under C:

```
shop.refund_create({ orderId: "ord_50268", amountCents: 7400, reason: "damaged", sku: "OUT-121", quantity: 1 })
→ Invalid arguments for refund_create: arguments must NOT have additional properties
```

Haiku then refunded without the item details and reported that it couldn't record them. The declaration had a `lines` field for exactly this. `tsc` would have named the type that lacks `sku` and spelled out its shape.

### 3.4 What the checker did, and how models avoided it

The gate sent back 0.21 programs per episode on the standard API and 0.74 on the unfamiliar one. The most frequent errors were:

| Code | Meaning | Count |
|---|---|---|
| TS2353 | unknown property in an object literal | 367 |
| TS2345 | wrong argument type | 113 |
| TS2322 | wrong value type | 83 |
| TS2339 | property doesn't exist on a result | 44 |

The last row is a misread result field, caught before it could turn into `undefined`.

The gate cut rejected calls but left many in place. The reason is escape hatches:

| Model | D episodes with an escape (std / unfamiliar) | F episodes that tried one |
|---|---|---|
| Haiku 5.5 | 29% / 39% | 23% / 36% |
| Sonnet 5.5 | 52% / 77% | 41% / 47% |
| Opus 5.5 | 68% / 100% | 6% / 11% |

Opus on the unfamiliar API wrote `as any` in the first program of all 66 episodes, before the checker had said anything:

```ts
const r = await shop.products_search({ query: "outdoor" } as any);
// → Invalid arguments for products_search: arguments must NOT have additional properties
```

Once the gate rejected escapes (F), models wrote typed code. Rejected calls fell to 0.25 and 0.51 per episode. Episodes took more turns on the standard API (+1.2) and cost 15% more. What remained were limits TypeScript can't express and arguments built where excess-property checks don't apply. My escape detector also missed one `as never`.

### 3.5 Injected mistakes

For each task's correct program, we injected one realistic mistake at a time, at every place it applied:

- a hallucinated tool name;
- an argument key in the wrong case;
- a number sent as a string;
- an enum value in the wrong case;
- a misread result field;
- a money object used as a number (unfamiliar API only);
- two controls that change meaning without breaking a type: a wrong date, and a wrong amount or sign.

Each mutant ran unchecked (as in C) and checked (as in D). No model was involved.

| | Standard | Unfamiliar |
|---|---|---|
| Mutants (type-level + controls) | 235 + 14 | 268 + 15 |
| Type-level mutants that changed the outcome | 233 | 267 |
| Unchecked: rejected by the server | 125 | 142 |
| Unchecked: program crashed | 89 | 92 |
| Unchecked: silently wrong | 11 | 18 |
| Unchecked: latent (wrong once results pass one page) | 8 | 15 |
| Unchecked: left partial writes | 6 | 7 |
| Checked: caught before running | 233 | 257 |
| Checked: left partial writes | 0 | 0 |
| Correct programs the checker refused | 1 | 0 |
| Controls caught | 0 of 14 | 0 of 15 |

The silent cases are misread result fields. `o.total` instead of `o.totalCents` sums to `NaN`. `p.next_cursor` instead of `p.nextCursor` stops pagination after one page without an error. Only something that knows the result's type sees them.

The checker missed 10 mistakes on the unfamiliar API:

- **Nine wrong-case keys inside conditional spreads**, such as `...(token ? { pageToken: token } : {})`. TypeScript's excess-property check doesn't apply there, and paging code commonly takes this form. Two reached the server; seven were latent.
- **One money object returned instead of its amount.** A returned value is typed `unknown`, so nothing compares it with the task.

The one false alarm was a renamed field inside the program's own type annotation.

## 4. What types don't catch

- **Limits and formats:** `maximum`, `minLength`, `pattern`, `format: date-time`. All of G's rejected calls were limits.
- **Excess properties outside fresh object literals:** conditional spreads, and objects built in a variable and passed later.
- **Values that end in `unknown`:** return values, logged output, and string templates.
- **Mistakes of meaning:** the wrong date range, the wrong sign, forgetting to paginate, or reading only the first page. The 29 controls and Sonnet's pagination failures all type-checked.
- **Exploratory writes:** a model testing argument values with a real call to a tool that writes.

## 5. Threats to validity

- **One domain, one server, tasks written by the author.** The unfamiliar suite is a deliberate stress test of naming, not a sample of real servers. Results on real servers with inaccurate schemas could differ, and there a strict checker would refuse some correct programs.
- **Ceiling.** The tasks didn't separate the setups on pass rate. Harder tasks, larger APIs (dozens of tools) or weaker models might show differences that rejected-call counts only hint at here.
- **The prompt format is a confound we only partly took apart.** G shows that seeing the shapes as JSON helps beyond their content. We didn't test better-formatted TypeScript, such as one function per tool with JSDoc, which may do as well with fewer tokens.
- **The settings were fixed:** `effort: medium`, three repetitions, and one temperature (the API default).
- **A grader bug was found and fixed during the run.** It compared objects by key order. All 216 standard-suite episodes of the six tasks with model-written objects were rerun under the fixed grader, not just the failures. Each record now stores its final state changes, so later grader fixes can re-grade without rerunning.
- **The escape detector is syntactic.** It missed `as never`.

## 6. Recommendations for flong

1. **Emit the schema's documentation into the declarations.** Each property's `description`, `default` and constraints (`minimum`, `maximum`, `minLength`, `pattern`, `format`, `minItems`) go in as JSDoc on the property. In this data, the missing limit alone accounted for every rejected call once the shapes were clear (G − E).
2. **Validate arguments in the generated client before calling the server.** The client already embeds each tool's input schema. Checking it at the call site would turn limit and format violations into local errors, with no round trip and no partial writes in a loop. It would also cover the conditional-spread hole.
3. **Make the code-mode prompt easy to read per tool.** One function per tool, with its argument and result types and JSDoc, is the obvious candidate to test against the current mapped `Inputs` interface. The G result suggests presentation matters as much as content. This is a hypothesis, not a finding.
4. **If flong ships a code-mode gate, reject `any`, `as unknown as`, `as never` and `@ts-` directives.** Without that, the strongest model in this study opted out of the gate in every episode on the unfamiliar API.
5. **Don't promise higher task success from types alone.** On these tasks every setup succeeded. The measurable benefits were fewer rejected calls, no partial writes from type-level mistakes, and early catches of mistakes that otherwise fail silently.

## 7. Reproducing

```sh
cd bench/codemode && npm install
npm run generate            # needs cli/target/release/flong
npm run selftest
node src/mutate.mts && node src/mutate.mts --hard
ANTHROPIC_API_KEY=... node src/run.mts --models claude-haiku-5-5,claude-sonnet-5-5,claude-opus-5-5 --setups A,B,C,D,E,F,G --reps 3
ANTHROPIC_API_KEY=... node src/run.mts --suite hard --models claude-haiku-5-5,claude-sonnet-5-5,claude-opus-5-5 --setups A,B,C,D,E,F,G --reps 3
node src/analyze.mts
```

Raw results are in `results/`:

- `runs.jsonl` and `runs-hard.jsonl`: one record per episode, with every rejected call's arguments and message, every type error, and the final state changes;
- `mutants.json` and `mutants-hard.json`: the injection study;
- `summary.json`: every number in this report.

Transcripts of all 2,772 episodes are in `results/transcripts.tar.gz`.

## Related work

- **[CodeAct](https://arxiv.org/abs/2402.01030)** (ICML 2024) found code actions up to 20% more successful than JSON tool calls across 17 models.
- **[MCP-Universe](https://arxiv.org/abs/2508.14704)** and **[MCPMark](https://arxiv.org/abs/2509.24002)** benchmark plain MCP tool calling on real servers.
- **[Type-constrained decoding](https://arxiv.org/abs/2504.09246)** reports that 94% of compile errors in model-written TypeScript are type errors.
- **Cloudflare's [Code Mode](https://blog.cloudflare.com/code-mode/)** presents MCP tools to the model as TypeScript, without checking the program.
