# Does type-checking help MCP code mode?

A benchmark of code mode with flong-generated clients in TypeScript and Python, December 2026.

## Summary

Three Claude models (Haiku 5.5, Sonnet 5.5, Opus 5.5) worked 22 tasks against a stateful MCP server under twelve setups. The setups range from plain tool calling to code mode gated by `tsc --strict` or `mypy --strict`, with flong's clients from before and after a change that adds tool documentation and argument checks. Each task ran three times per model and setup, on two versions of the API: 4,752 episodes in all. Separately, 532 mistakes were injected into correct programs to see where each one surfaces.

1. **Task success didn't separate the setups.** Every setup passed 99–100% of episodes on both APIs, and no paired difference was significant.
2. **Before this change, flong's clients left out one fact that mattered: a limit.** With flong's declarations as the API description (TypeScript setup C, Python setup PC), the server rejected 0.55–0.58 calls per episode. Every one of them was a page size over the schema's maximum of 50. The declarations had all the names and shapes, and models made no naming or shape mistakes.
3. **Documenting each tool fixed that completely, in both languages.** With the new clients (H, PH), rejected calls fell to zero or near it. Episodes needed about 0.6 fewer turns and cost 16–26% less.
4. **flong's documented TypeScript client now matches the best baseline at fewer tokens.** Setup H made as few bad calls and took as many turns as code mode documented with the raw JSON Schemas (B). It used about 40% fewer tokens and cost 9–10% less per episode. In Python, the generated module is larger than the JSON Schemas, so PH cost 5–12% more than PB, again with zero bad calls.
5. **Type-check gates made no measurable difference to how models did.** Adding `tsc` changed nothing (D vs C, I vs H). Adding `mypy --strict` (PI) added 0.6 turns and 15–27% cost, mostly through strictness friction such as missing annotations on helper functions.
6. **The new client-side argument check fired once in 1,584 episodes.** The documentation had already prevented the mistakes it would catch, and the server rejects them anyway. Against a strict server it duplicates the server's own validation.
7. **The injected-mistake study still holds.** When a type-level mistake is made, the type check catches 490 of 500 before anything runs. Without the check, 52 of them give a wrong result with no error.

**For flong:** keep the doc comments; they account for the whole measured gain. Consider dropping the client-side argument check unless lenient servers turn out to need it. Don't promise that type-checking makes agents succeed more often; offer it as a guard against silent mistakes.

## Correction to the first version of this report

The first version was wrong in a way that matters. When the second API suite was added, the harness's prompts for setups C, D, E, F and G started showing `[object Object]` where the TypeScript declarations belonged. This applied to every run started after that change:

- all of C, D, E, F and G on the unfamiliar API;
- all of E, F and G on the conventional API;
- 108 C and D episodes on the conventional API, in the rerun after a grader fix.

Only the first conventional-API run of C and D had the real declarations.

So those setups measured models working with no type information at all. The following claims came from that and are withdrawn:

- that flong's declarations led to unknown argument names and missing fields (572 unknown arguments on the unfamiliar API);
- that the `tsc` gate cut rejected calls by 42–60%;
- that Opus opted out of the gate with `as any` in every episode;
- that rejecting escape hatches cut rejected calls by another two thirds;
- that seeing the shapes as JSON reduced mistakes by itself.

All of C, D, E and F were rerun with the declarations shown, and G was dropped. The affected records are kept in `results/runs-prompt-bug.jsonl`. The self-test now checks that every setup's prompt contains its API description and nothing unrendered.

Unaffected: A and B on both APIs, the injected-mistake study, and the generated clients.

## 1. Question

Code mode has the model write a program against an API instead of making one tool call per turn. flong generates typed clients for MCP servers, which makes two things possible: describing the API to the model as types, and type-checking its program before it runs. The question was whether either makes agents more reliable, and what a generator should put in its output to help.

## 2. Method

### 2.1 Server, APIs and tasks

The server is a stateful shop: 64 customers, 320 orders, 27 products, 3 warehouses and 24 tickets, generated from a fixed seed. It exposes 15 tools through the official MCP SDK. Their schemas use nested objects, enums, a `oneOf` union, cursor pagination, a numeric limit (`maximum: 50` on page size), formats and patterns. The server validates arguments strictly and logs every call.

There are two versions of the API:

- **Conventional:** camelCase names and descriptive documentation.
- **Unfamiliar:** the same tools with snake_case names, money as `{amount, currency}` objects, `{data, has_more, next_page_token}` pages, stock keyed by warehouse, renamed concepts, and one-line descriptions.

There are 22 tasks: lookups, read-only aggregations over paginated data, single writes with nested or union arguments, and conditional multi-step workflows. Answer tasks pass when the final `ANSWER:` line matches and nothing changed. State tasks pass when the shop's final state equals a correct oracle's, ignoring generated ids, timestamps, free text and key order.

Each task has an oracle program in TypeScript and in Python for both APIs, 88 in all. The self-test runs every oracle through each gate (`tsc --strict`, `mypy --strict`) and requires all of them to reach the expected answer or state.

### 2.2 Setups

| Setup | Language | API described as | Client | Gate before running |
|---|---|---|---|---|
| A | (tool calls) | each tool's JSON input schema | n/a | none |
| B | TypeScript | full JSON Schemas | flong, before | none |
| C | TypeScript | flong declarations, before | flong, before | none |
| D | TypeScript | flong declarations, before | flong, before | `tsc --strict` |
| E | TypeScript | flong declarations, before, plus full JSON Schemas | flong, before | `tsc --strict` |
| F | TypeScript | flong declarations, before | flong, before | `tsc --strict`, escape hatches rejected |
| H | TypeScript | flong declarations, documented | flong, documented | none |
| I | TypeScript | flong declarations, documented | flong, documented | `tsc --strict`, escape hatches rejected |
| PB | Python | full JSON Schemas | flong, before | none |
| PC | Python | flong module, before | flong, before | none |
| PH | Python | flong module, documented | flong, documented | none |
| PI | Python | flong module, documented | flong, documented | `mypy --strict`, no `Any`, `cast` or `# type: ignore` |

The setups use two versions of flong:

- **"Before"** is flong as of commit `0f55b8d`.
- **"Documented"** is this change. Each method carries the tool's description, plus a line for every argument and result property that has a description or a constraint its type can't show:

  ```
  - limit: Page size, default 20, at most 50. (maximum 50, minimum 1)
  ```

  The TypeScript and Python clients also check arguments against the tool's input schema before calling, and raise `TypeError` if they don't fit.

The Python module shown to the model leaves out its embedded `TOOLS` constant, which holds the raw JSON Schemas. TypeScript setups show only `index.d.mts`, which has no schemas either.

TypeScript programs run in the harness's process. Python programs run as subprocesses against the shop over Streamable HTTP, through the generated Python client.

All setups share one tool-level description list, `effort: medium`, adaptive thinking, at most 24 turns, and prompt caching. Each (model, setup, task, API) ran three times: 198 episodes per setup per API.

### 2.3 Measures and statistics

- **Pass rate:** with Wilson 95% intervals.
- **Invalid calls:** calls whose arguments the schema rules out, whether the server rejected them or the client refused them.
- **Turns, tokens and cost:** per episode.

Setups are compared on the same (model, task, repetition): McNemar tests for pass/fail, and paired bootstrap 95% intervals (2,000 resamples) for the rest.

## 3. Results

### 3.1 Task success is at ceiling

| Setup | Conventional | Unfamiliar |
|---|---|---|
| A | 197/198 | 198/198 |
| B | 198/198 | 197/198 |
| C | 198/198 | 198/198 |
| D | 198/198 | 198/198 |
| E | 198/198 | 198/198 |
| F | 198/198 | 196/198 |
| H | 198/198 | 198/198 |
| I | 198/198 | 198/198 |
| PB | 198/198 | 198/198 |
| PC | 198/198 | 196/198 |
| PH | 198/198 | 198/198 |
| PI | 198/198 | 198/198 |

Six failures in 4,752 episodes. The four in the reruns were the same slip: Sonnet refunded one extra order that was delivered on time. That's a mistake about the task's meaning, unrelated to the setup.

### 3.2 Invalid calls, turns and cost

| Setup | Invalid calls per episode (conventional / unfamiliar) | Turns | Tokens | Cost per episode |
|---|---|---|---|---|
| A | 0 / 0 | 3.5 / 3.5 | 27.8k / 25.7k | $0.0227 / $0.0235 |
| B | 0 / 0 | 2.5 / 2.6 | 25.4k / 26.5k | $0.0091 / $0.0098 |
| C | 0.55 / 0.55 | 3.0 / 3.1 | 15.3k / 15.1k | $0.0106 / $0.0106 |
| D | 0.55 / 0.54 | 3.0 / 3.1 | 15.6k / 15.6k | $0.0109 / $0.0115 |
| E | 0 / 0 | 2.5 / 2.6 | 32.7k / 33.4k | $0.0110 / $0.0113 |
| F | 0.55 / 0.53 | 3.1 / 3.3 | 16.4k / 16.6k | $0.0110 / $0.0122 |
| **H** | **0 / 0.01** | **2.4 / 2.6** | **15.8k / 15.0k** | **$0.0082 / $0.0089** |
| I | 0 / 0 | 2.5 / 2.7 | 16.3k / 16.0k | $0.0087 / $0.0090 |
| PB | 0.02 / 0 | 2.4 / 2.5 | 24.3k / 25.8k | $0.0087 / $0.0097 |
| PC | 0.56 / 0.58 | 3.0 / 3.2 | 33.2k / 34.6k | $0.0121 / $0.0138 |
| **PH** | **0 / 0** | **2.4 / 2.6** | **29.8k / 30.5k** | **$0.0091 / $0.0109** |
| PI | 0 / 0 | 3.0 / 3.1 | 38.5k / 37.6k | $0.0116 / $0.0125 |

Every invalid call in C, D, F and PC was a page size over 50, except 5 unknown arguments in PC. Paired differences, conventional / unfamiliar, with 95% intervals:

| Comparison | Invalid calls | Turns | Cost |
|---|---|---|---|
| H − C (documenting the TypeScript client) | −0.55 [−0.62, −0.48] / −0.54 [−0.61, −0.47] | −0.61 / −0.53 | −22% / −16% |
| I − F (the same, under the strict gate) | −0.55 / −0.53 | −0.65 / −0.61 | −21% / −26% |
| PH − PC (documenting the Python client) | −0.56 / −0.58 | −0.63 / −0.62 | −25% / −21% |
| H − B (documented client vs JSON Schemas) | 0 / +0.01 | −0.04 / −0.03, n.s. | −10% [−17%, −4%] / −9% [−16%, −3%] |
| PH − PB (the same, in Python) | −0.02 / 0 | 0 / +0.02, n.s. | +5%, n.s. / +12% [+5%, +22%] |
| D − C (adding `tsc`) | 0 [−0.03, 0.01] / 0 [−0.05, 0.02] | 0 / 0 | +3% / +8% |
| I − H (adding `tsc` and rejecting escapes) | 0 / 0 | +0.04 / +0.09 | +6% / +1%, n.s. |
| PI − PH (adding `mypy --strict`) | 0 / 0 | +0.64 / +0.54 | +27% / +15% |
| E − D (adding full JSON Schemas to the declarations) | −0.55 / −0.54 | −0.54 / −0.58 | +1%, n.s. / −2%, n.s. |

### 3.3 What the documented client changed

flong's declarations already carried everything the models needed except one fact. The tools' page size is limited to 50, which TypeScript and Python types can't express and the old declarations didn't say. Models asked for `limit: 100` or `page_size: 200` in about half of all episodes. The server rejected the call, and the model retried with a smaller page, costing a turn.

The documented client states the limit next to the argument:

```ts
  /**
   * List orders, oldest first, filtered by customer, status and placement time.
   *
   * Arguments:
   * - limit: Page size, default 20, at most 50. (maximum 50, minimum 1)
   * ...
   */
  "orders_list": { ... };
```

With that, invalid calls went to zero in both languages.

In TypeScript, the documented declarations are about 40% smaller than the JSON Schemas carrying the same facts (15–16k against 25–27k tokens per episode). Episodes cost 9–10% less than with JSON Schemas, with the same turns and correctness.

The generated Python module is larger than the JSON Schemas, so that saving doesn't carry over. PH cost about the same as PB on the conventional API and 12% more on the unfamiliar one. The module's private `_builtins.`-prefixed names and long generated type names make it verbose.

### 3.4 What the type-check gates did

**`tsc` made no difference.** With declarations in the prompt, models didn't make the mistakes `tsc` catches, and it can't catch the one they did make (a limit). D matched C, and I matched H, within a few percent of cost.

**Models still opt out of `tsc` sometimes.** A third of D episodes used `any` or `as unknown as` somewhere (17–45% by model and API). Rejecting those (F, I) made no measurable difference to invalid calls or task success.

**`mypy --strict` cost turns without catching mistakes.** PI added about 0.6 turns per episode. Of the 370 mypy errors models got back, most were strictness friction: 172 functions missing annotations, 28 variables needing annotations, 24 union attribute accesses. 116 were argument types, which models fixed and resubmitted. None of this changed task success or invalid calls, which were already zero in PH.

### 3.5 What the client-side argument check did

It fired once in 1,584 episodes with the documented client: a `null` `page_token`, which the server would also have rejected. The documentation prevented the mistakes it would catch, and this server validates arguments itself.

Its remaining value is against servers that accept bad arguments without complaint. There, a wrong limit or a misspelled key could be silently ignored instead of rejected. This benchmark doesn't measure that.

### 3.6 Injected mistakes

For each task's correct TypeScript program, one realistic mistake was injected at a time, at every place it applied:

- a hallucinated tool name;
- an argument key in the wrong case;
- a number sent as a string;
- an enum value in the wrong case;
- a misread result field;
- a money object used as a number (unfamiliar API only);
- two controls that change meaning without breaking a type: a wrong date, and a wrong amount or sign.

Each mutant ran unchecked and checked. No model was involved, so the prompt bug didn't affect this study.

| | Conventional | Unfamiliar |
|---|---|---|
| Type-level mutants that changed the outcome | 233 | 267 |
| Unchecked: rejected by the server / crashed | 125 / 89 | 142 / 92 |
| Unchecked: silently wrong / latent | 11 / 8 | 18 / 15 |
| Unchecked: left partial writes | 6 | 7 |
| Checked: caught before running | 233 | 257 |
| Checked: left partial writes | 0 | 0 |
| Correct programs the checker refused | 1 | 0 |
| Controls caught | 0 of 14 | 0 of 15 |

"Latent" means the result was wrong only once results ran past one page. The checker missed 10 mistakes on the unfamiliar API:

- **Nine wrong-case keys inside conditional spreads**, such as `...(token ? { pageToken: token } : {})`, where TypeScript skips its excess-property check.
- **One money object returned instead of its amount.** A return value is typed `unknown`, so nothing compares it with the task.

This study shows where mistakes surface, not how often models make them. In the model runs, given declarations, models rarely made type-level mistakes.

## 4. What types don't catch

- **Limits and formats:** `maximum`, `pattern`, `format`. All of the invalid calls in this benchmark were limits.
- **Unknown keys outside fresh object literals,** such as conditional spreads.
- **Values that flow into `unknown`:** return values, logs and templates.
- **Mistakes of meaning:** a wrong date range, a wrong sign, refunding the wrong order, reading only the first page.

## 5. Threats to validity

- **One domain, one server, tasks written by the author.** The unfamiliar API is a deliberate stress test of naming, not a sample of real servers.
- **Ceiling.** The tasks don't separate the setups on pass rate. Harder tasks, larger APIs or weaker models could show differences that invalid-call counts don't capture.
- **The only limit in these schemas is page size.** Servers with more constraints would make documentation matter more, not less, but that's not measured here.
- **The argument check was tested only against a strict server.**
- **The settings were fixed:** `effort: medium`, three repetitions, default temperature.
- **The harness itself had a bug** (see the correction). It was caught while extending the harness, not by a check. The self-test now checks every prompt.

## 6. Recommendations for flong

1. **Ship the doc comments.** They account for the whole measured improvement: about 0.55 fewer invalid calls, 0.6 fewer turns and 16–26% lower cost per episode, in both languages.
2. **Consider removing the client-side argument check.** It fired once in 1,584 episodes and duplicates the server's validation. It also adds a dependency on the SDK's validator in TypeScript, and an untyped `jsonschema` import in Python. Keep it only if lenient servers show a need.
3. **Make the Python module leaner for prompts.** It costs more tokens than the JSON Schemas it replaces. The private `_builtins.` prefixes and generated type names are the obvious places to cut.
4. **Offer type-checking as a guard, not a performance feature.** It catches type-level mistakes before they run and prevents partial writes, but models rarely make those mistakes when the API is well described. Under `mypy --strict`, it costs turns.

## 7. Reproducing

```sh
cd bench/codemode && npm install
FLONG_BEFORE=<flong built from 0f55b8d> npm run generate   # or keep the committed generated/
npm run selftest
node src/mutate.mts && node src/mutate.mts --hard
M=claude-haiku-5-5,claude-sonnet-5-5,claude-opus-5-5
ANTHROPIC_API_KEY=... node src/run.mts --models $M --setups A,B,C,D,E,F,H,I,PB,PC,PH,PI --reps 3
ANTHROPIC_API_KEY=... node src/run.mts --suite hard --models $M --setups A,B,C,D,E,F,H,I,PB,PC,PH,PI --reps 3
node src/analyze.mts
```

Python setups need `tooling/` installed (`uv sync --project ../../tooling`).

Raw results are in `results/`:

- `runs.jsonl` and `runs-hard.jsonl`: one record per episode;
- `runs-prompt-bug.jsonl`: the withdrawn runs;
- `mutants*.json`: the injected-mistake study;
- `summary.json`: every number above;
- `transcripts.tar.gz`: every episode's transcript.

This round of runs cost $41.99. The withdrawn records (1,980 episodes, including the superseded first C and D runs) cost $26.73.

## Related work

- **[CodeAct](https://arxiv.org/abs/2402.01030)** (ICML 2024) found code actions up to 20% more successful than JSON tool calls across 17 models.
- **[MCP-Universe](https://arxiv.org/abs/2508.14704)** and **[MCPMark](https://arxiv.org/abs/2509.24002)** benchmark plain MCP tool calling on real servers.
- **[Type-constrained decoding](https://arxiv.org/abs/2504.09246)** reports that 94% of compile errors in model-written TypeScript are type errors.
- **Cloudflare's [Code Mode](https://blog.cloudflare.com/code-mode/)** presents MCP tools as TypeScript without checking the program.
