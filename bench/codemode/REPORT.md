# What typed clients change for code-mode agents

**A controlled benchmark of flong's generated MCP clients in TypeScript and Python**

holon-sh/flong · December 2026 · 4,752 model episodes plus 532 injected mistakes · code, data and transcripts in [`bench/codemode`](.)

---

## Abstract

Code mode lets a language model call MCP tools by writing a program against a client library, instead of emitting one tool call per turn. Typed clients, such as those flong generates, could make this more reliable in two ways: by describing the API to the model as types, and by type-checking the program before it runs.

We test both on a stateful MCP server with 22 graded tasks, two versions of its API and twelve setups, using Claude Haiku 5.5, Sonnet 5.5 and Opus 5.5 (three runs each, 4,752 episodes).

- **Task success is at ceiling.** Every setup solves 196–198 of 198 episodes, so nothing here separates the setups on success.
- **A documentation change in the client separates them.** Before it, flong's clients described names and types but not a page-size limit. Models asked for pages larger than the server allows in about half of all episodes: 0.55 invalid calls per episode in TypeScript (95% interval with tasks resampled: 0.36–0.74), and 0.56 in Python.
- **Rendering the schema's descriptions and limits as doc comments removed those calls.** Invalid calls fell to zero or near it, turns fell by 0.6, and cost per episode fell by 22% in TypeScript (interval 12–32%) and 25% in Python (14–38%).
- **The documented TypeScript client matches the JSON Schemas as an API description at 38–43% fewer tokens,** and costs 9–10% less per episode.
- **Type-check gates change nothing measurable.** Adding `tsc` changes no outcome. `mypy --strict` adds 0.6 turns and 15–27% cost.
- **When a type-level mistake is made, a type check catches it first.** In a separate study of 532 injected mistakes, the checker stops 490 of 500 consequential ones before any call. Without it, 52 of them produce wrong results with no error.

We describe what this benchmark cannot show and what it would take to show it (§7).

---

## 1. Introduction

The Model Context Protocol (MCP) exposes tools to language models as names with JSON Schemas. The conventional loop has the model emit one tool call per turn and read each result before choosing the next.

*Code mode* replaces that loop with a program: the model writes code against a client library and runs it in a sandbox. Loops, filters and joins happen in code, so intermediate results don't pass through the model.

Wang et al. found that code actions beat JSON tool calls by up to 20 percentage points on multi-tool tasks [1]. Cloudflare presents MCP servers to the model as a TypeScript API [2]. Anthropic describes generating a file per tool so the model loads only what it needs [3].

A typed client makes two further things possible:

1. **Types as documentation.** The model sees argument and result types, rather than JSON Schemas or nothing.
2. **Types as a gate.** The program is type-checked before it runs, and errors go back to the model instead of reaching the server.

flong generates such clients for TypeScript, Python and Go from any MCP server's tool list. This report asks whether either use of types makes agents more reliable or cheaper, and what a client generator should put in its output.

**Contributions.**

- A self-contained benchmark: a stateful MCP server, two API surfaces, 22 tasks with oracle programs in two languages, and a grader validated against those oracles and a do-nothing baseline (§3).
- A comparison of twelve setups across two languages, with paired, task-clustered statistics (§4–5).
- An error-injection study that isolates what a type check catches, independent of model behavior (§5.6).
- A change to flong motivated and measured here: generated clients now carry each tool's description, and each argument's description and constraints, as doc comments (§5.3).
- A self-audit against the Agentic Benchmark Checklist [4], and a costed plan for what this benchmark cannot show (§7).

## 2. Related work

**Code as action.**
- *CodeAct* [1] introduced executable Python as an agent action space. On its 82-task M3ToolEval, code actions beat JSON and text formats for 12 of 17 models. It reports single runs without variance.
- Cloudflare's *Code Mode* [2] and Anthropic's *code execution with MCP* [3] argue for code mode on token efficiency and composability. Neither publishes a controlled measurement.

**MCP and tool-use benchmarks.**
- *τ-bench* [5] grades agents on the final database state in simulated customer-service domains. It introduced pass^k, the probability that all k runs of a task succeed, as a consistency measure.
- *MCPMark* [6] has 127 tasks on five real MCP servers, verified by scripts. The best model reaches 52.6% pass@1 and 33.9% pass^4.
- *MCP-Universe* [7] evaluates models on eleven real MCP servers.

All three use plain tool calling. None compares code mode with typed clients.

**Evaluation methodology.**
- Miller [8] recommends clustered standard errors when items are related, paired differences when comparing setups on the same items, and power analysis to size an evaluation.
- *AI Agents That Matter* [9] argues for cost-controlled evaluation and holdout sets matched to an agent's intended generality.
- The *Agentic Benchmark Checklist* (ABC) [4] lists task-validity, outcome-validity and reporting criteria. It finds that most agentic benchmarks fail several of them.

We follow all three and report where we fall short (§7).

**Tool documentation.** Anthropic's guidance on writing tools for agents recommends describing parameters precisely and limiting response sizes, because "even small refinements to tool descriptions can yield dramatic improvements" [10]. Our main result is a measured instance of that advice.

## 3. Benchmark design

### 3.1 Environment

The server is a stateful online shop generated from a fixed seed: 64 customers, 320 orders, 27 products, 3 warehouses and 24 support tickets. It exposes 15 MCP tools through the official TypeScript SDK. Their schemas use features found in real servers:

- nested objects and enums;
- a `oneOf` union (a discount's scope);
- cursor pagination with a page-size limit (`limit`: integer, minimum 1, maximum 50);
- string formats and patterns;
- output schemas for all tools but one, whose result is JSON text.

The server validates arguments strictly (`additionalProperties: false`) and records every call with its outcome. Each episode starts from a fresh copy of the seed state.

### 3.2 Two API surfaces

We publish the same shop twice:

- **Conventional API:** camelCase names and descriptive documentation.
- **Unfamiliar API:** the same operations with snake_case names, money as `{amount, currency}` objects, `{data, has_more, next_page_token}` pages, stock keyed by warehouse, renamed concepts (tier → `plan`, tags → `labels`, quantity → `qty`), and one-line descriptions.

An adapter maps each unfamiliar call onto the conventional handler, so both surfaces share the data and the grader.

### 3.3 Tasks

There are 22 tasks in four categories:

- **Lookups (3):** one or two calls, e.g. the email of the customer who placed an order.
- **Aggregations (6):** read-only work over paginated data, e.g. counting orders delivered late in a quarter.
- **Writes (7):** one write with nested or union arguments, e.g. shipping an order in two packages with weights and dimensions.
- **Workflows (6):** conditional writes over many records, e.g. refunding every late Q3 order from paying customers.

Appendix D lists every task.

Grading is programmatic:

- **Answer tasks** pass when the final `ANSWER:` line matches the expected value and the shop's state is unchanged.
- **State tasks** pass when the shop's final state equals the state an oracle program leaves. Generated ids, timestamps and free text are normalized away, and object key order is ignored.

**Validation.** Each task has a correct oracle program in TypeScript and in Python, for each API: 88 oracles.

The self-test runs every oracle through every gate in the study (`tsc --strict`, `mypy --strict`, escape-hatch rejection). It requires each to reach the expected answer or state, and checks that the two APIs' oracles reach identical states.

A do-nothing agent fails all 22 tasks: answer tasks don't get the right value, and state tasks don't reach the target state. The self-test also checks that:

- a program with mistakes is rejected with useful errors;
- every setup's prompt contains the API description it promises.

### 3.4 Setups

| Setup | Language | API described as | Client | Checked before running |
|---|---|---|---|---|
| A | (tool calls) | each tool's JSON input schema | n/a | n/a |
| B | TypeScript | full JSON Schemas | flong, before | no |
| C | TypeScript | flong declarations, before | flong, before | no |
| D | TypeScript | flong declarations, before | flong, before | `tsc --strict` |
| E | TypeScript | flong declarations, before, plus full JSON Schemas | flong, before | `tsc --strict` |
| F | TypeScript | flong declarations, before | flong, before | `tsc --strict`, escape hatches rejected |
| H | TypeScript | flong declarations, documented | flong, documented | no |
| I | TypeScript | flong declarations, documented | flong, documented | as F |
| PB | Python | full JSON Schemas | flong, before | no |
| PC | Python | flong module, before | flong, before | no |
| PH | Python | flong module, documented | flong, documented | no |
| PI | Python | flong module, documented | flong, documented | `mypy --strict`; `Any`, `cast`, `# type: ignore` rejected |

**Client versions.**

- *Before* is flong at commit `0f55b8d`.
- *Documented* is commit `8c317ce`. Each generated method carries the tool's description, plus one line per argument or result field with a description or a constraint its type can't express:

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

  The documented clients also check arguments against the tool's schema before calling, and raise `TypeError` on a mismatch. They use the TypeScript SDK's validator and Python's `jsonschema`.

**What each setup is designed to isolate.**

- B vs C: JSON Schemas vs types as the API description.
- C vs D: the type check.
- D vs F: escape hatches.
- C vs H, F vs I, PC vs PH: the documentation change.
- E: types with full schemas, as an upper reference.

**Code-mode details.** Code-mode setups give the model one `execute` tool.

- TypeScript programs run in the harness's process with the client in scope.
- Python programs run as subprocesses against the shop over Streamable HTTP, through the generated Python client.

The Python module shown to the model omits its embedded `TOOLS` constant, which holds the raw JSON Schemas, so the module doesn't describe the API twice.

### 3.5 Models and harness

- **Models:** Claude Haiku 5.5, Sonnet 5.5 and Opus 5.5, through the Messages API.
- **Settings:** adaptive thinking, `effort: medium`, default temperature, at most 24 turns, prompt caching on.
- **Runs:** three per (model, setup, task, API), giving 198 episodes per setup per API.
- **Cost:** computed from token counts at published prices (§10).

### 3.6 Measures and statistics

**Measures.**

- *Pass rate*, and *pass^3* [5]: the share of (model, task) pairs whose three runs all pass.
- *Invalid calls per episode*: calls whose arguments the tool's schema rules out, whether the server rejected them or the client refused them.
- *Turns*, *tokens* by kind, *cost* and *wall time* per episode.

**Comparisons.** Setups are compared on the same (model, task, run).

- **Pass/fail:** an exact McNemar test.
- **Counts and costs:** 95% intervals from a bootstrap that resamples whole tasks (2,000 draws), plus Miller's clustered standard error [8, eq. 8].

We report the clustered intervals because episodes of one task are not independent. For the main effect, the clustered standard error is 2.9× the naive one (Appendix C). That's similar to the ratios Miller reports for clustered benchmarks such as DROP (3.05×) [8].

## 4. Results: success

<picture><source media="(prefers-color-scheme: dark)" srcset="report/figures/fig1-invalid-calls-dark.svg"><img src="report/figures/fig1-invalid-calls.svg" alt="Bar chart of invalid calls per episode for each of twelve setups on two APIs: about 0.55 for setups C, D, F and PC, and zero or near zero for all others." width="720"></picture>

*Figure 1. Invalid calls per episode, by setup and API. Intervals resample tasks.*

**Every setup solves nearly every task.**

- Pass rates are 196–198 of 198 per setup, and pass^3 is 98.5–100% (Appendix A).
- None of 34 paired McNemar tests is significant (smallest p = 0.50).
- All six failures in 4,752 episodes are the same model on the same task: Sonnet on `wf-refund-late-q3`, in setups A, B, F and PC. Each time it refunded the late orders plus one that was delivered before its deadline (`ord_50169` in five episodes, `ord_50102` in one). That's a misreading of the task, unrelated to the setup.

These tasks are within reach of all three models however the API is presented. Task success therefore cannot show an effect of types here. The rest of this section uses process measures, which do vary.

## 5. Results: process and cost

### 5.1 Invalid calls come from one undocumented limit

With flong's clients before the change (C, D, F, PC), models made 0.53–0.58 invalid calls per episode on both APIs (Figure 1). Every one in C, D and F, and all but 5 in PC, was the same mistake: a page size above the schema's maximum of 50.

The pattern is the same everywhere:

- Invalid calls happen in the 13 (conventional) or 15 (unfamiliar) tasks that read more than one page (Figure 3).
- Each affected episode has exactly one: 109 of 198 C episodes have one, the rest none, and no episode has two (Appendix A).
- The model asks for `limit: 100`, the server rejects the call, and the model retries with 50:

```ts
// Sonnet 5.5, setup C, agg-vip-open-tickets
const r = await shop.customers_search({ tag: "vip", limit: 100, cursor: c });
// → customers_search: Invalid arguments: arguments/limit must be <= 50
const r = await shop.customers_search({ tag: "vip", limit: 50, cursor: c });   // next program
```

The old declarations gave `limit?: number`, and TypeScript and Python types can't express "at most 50". The JSON Schemas (B, PB, E) state the limit, and with them models made no such call.

<picture><source media="(prefers-color-scheme: dark)" srcset="report/figures/fig3-per-task-dark.svg"><img src="report/figures/fig3-per-task.svg" alt="Heatmap of invalid calls per episode by task and setup, showing about one invalid call per episode in the paginated tasks for setups C, D and PC, and none for the JSON Schema and documented setups." width="760"></picture>

*Figure 3. Invalid calls per episode, by task, for selected setups. Each cell is 9 episodes.*

**The result replicates.** The first conventional-API run of C and D, made before an unrelated harness bug (§8), covered 16 of the tasks. On those tasks it measured 0.69 invalid calls per episode, all page sizes. The rerun measured exactly the same on the same 16 tasks.

### 5.2 Names and shapes were never the problem

The old declarations carried every argument name, type and enum value. With them, models made no naming or shape mistakes at all on either API, including the unfamiliar one with its snake_case names, money objects and renamed concepts.

The only exception is 5 unknown-argument calls in PC (Python, conventional API), out of 198 episodes. Types worked as documentation, except for the one fact types can't hold.

### 5.3 Documenting constraints removes the invalid calls

The documented clients (H, I, PH, PI) render each property's description and constraints as doc comments. With them, invalid calls fell to zero or near it in both languages (Figure 1, Figure 4).

| Paired change (b − a) | API | Invalid calls / ep | Turns | Cost / ep |
|---|---|---|---|---|
| H − C (TypeScript) | conventional | −0.55 [−0.74, −0.34] | −0.61 [−0.82, −0.38] | −22% [−32%, −12%] |
| | unfamiliar | −0.54 [−0.73, −0.33] | −0.53 [−0.74, −0.28] | −16% [−27%, −5%] |
| I − F (TypeScript, gated) | conventional | −0.55 | −0.65 [−0.86, −0.40] | −21% [−32%, −10%] |
| | unfamiliar | −0.53 | −0.61 [−0.83, −0.38] | −26% [−37%, −14%] |
| PH − PC (Python) | conventional | −0.56 [−0.77, −0.34] | −0.63 [−0.83, −0.41] | −25% [−38%, −14%] |
| | unfamiliar | −0.58 [−0.77, −0.39] | −0.62 [−0.81, −0.42] | −21% [−30%, −13%] |

*Table 1. The documentation change. 95% intervals resample tasks (198 pairs per row). Full intervals, standard errors and McNemar tests are in Appendix C.*

<picture><source media="(prefers-color-scheme: dark)" srcset="report/figures/fig4-paired-effects-dark.svg"><img src="report/figures/fig4-paired-effects.svg" alt="Forest plot of paired changes in invalid calls and in cost for eight comparisons on two APIs, with task-clustered intervals; the documentation comparisons cut invalid calls by about 0.55 and cost by 16 to 26 percent, the gates change neither invalid calls nor, except mypy, cost." width="780"></picture>

*Figure 4. Paired effects with task-clustered 95% intervals.*

The saving comes almost entirely from turns. Without the documented limit, a paginated task needs an extra round trip to learn it from the error.

The client-side argument check played no part. It refused one call in 1,584 episodes with the documented client: a `null` page token on the unfamiliar API, which the server would also have rejected. The documentation had already prevented the calls it would have caught.

### 5.4 Cost and efficiency

<picture><source media="(prefers-color-scheme: dark)" srcset="report/figures/fig2-cost-vs-invalid-dark.svg"><img src="report/figures/fig2-cost-vs-invalid.svg" alt="Scatter plot of cost per episode against invalid calls per episode for twelve setups on two APIs; setup H has the lowest cost with no invalid calls, setup A the highest cost." width="780"></picture>

*Figure 2. Cost against invalid calls per episode, for each setup.*

**Tool calls vs code mode.** Plain tool calling (A) costs $0.0227 and $0.0235 per episode. That's 2.2–2.8× as much as the ungated code-mode setups with a full API description (B, H, PB and PH), which cost $0.0082–0.0109. It also needs about one more turn (3.5 against 2.4–2.6). This matches the token-efficiency argument for code mode [2, 3], on tasks where all setups succeed.

**TypeScript: flong vs JSON Schemas.** The documented client (H) makes the same number of invalid calls and turns as the JSON Schemas (B). It uses 38% fewer tokens on the conventional API and 43% fewer on the unfamiliar one (15.8k and 15.0k against 25.4k and 26.5k), and costs 10% less [4%, 17%] and 9% less [1%, 18%].

**Python: flong vs JSON Schemas.** The generated Python module is larger than the JSON Schemas it replaces: 29.8k and 30.5k tokens per episode against 24.3k and 25.8k. So the documented Python client (PH) costs 4% more [−2%, 11%] and 12% more [4%, 20%] than PB, with the same invalid calls and turns. The module's `_builtins.`-qualified names and long generated type names account for the difference.

Table A gives tokens by kind (uncached input, cache reads, cache writes, output) for every setup, so costs can be recomputed at other prices [9].

### 5.5 Type-check gates

**Adding `tsc` to flong's declarations (D vs C) changed no outcome.**
- Invalid calls: −0.005 [−0.015, 0.000].
- Turns: unchanged.
- Cost: 3% and 8% higher, intervals [0%, 6%] and [2%, 17%].

**Adding `tsc` with escapes rejected to the documented client (I vs H) also changed nothing measurable.** Invalid calls and turns stayed the same, and cost was +6% [2%, 10%] and +1% [−7%, 9%].

The models made almost no type errors once they could see the types. The one systematic mistake (§5.1) is invisible to a type checker.

**Models still reach for escape hatches.** Under D, models wrote `any` or `as unknown as` in 35% and 34% of episodes (17–45% by model and API; Appendix B), even with full declarations in view. Rejecting escapes (F, I) made them write typed code instead, and changed neither invalid calls nor success.

**`mypy --strict` costs turns without catching mistakes.** PI added 0.64 [0.47, 0.82] and 0.54 [0.43, 0.67] turns per episode, and 27% [16%, 39%] and 15% [7%, 24%] cost over PH, which already had zero invalid calls. Most of the 370 errors mypy returned were strictness friction (Appendix G):

| Error | Count |
|---|---:|
| `no-untyped-def` (helper functions without annotations) | 172 |
| `arg-type` | 116 |
| `var-annotated` | 28 |
| `union-attr` | 24 |
| Other | 30 |

### 5.6 What a type check catches when a mistake is made

Models rarely made type-level mistakes in these runs, so the model runs can't show what a checker does about them. To isolate that, we took each task's correct TypeScript program and injected one realistic mistake at a time, at every site where it applied. Each mutant ran unchecked (as in C) and checked (as in D). No model is involved.

| | Conventional | Unfamiliar |
|---|---:|---:|
| Mutants (type-level + controls) | 235 + 14 | 268 + 15 |
| Type-level mutants that changed the outcome | 233 | 267 |
| Unchecked: rejected by the server | 125 | 142 |
| Unchecked: program crashed | 89 | 92 |
| Unchecked: silently wrong | 11 | 18 |
| Unchecked: latent (wrong once results pass one page) | 8 | 15 |
| Unchecked: left partial writes | 6 | 7 |
| Checked: caught before running | 233 | 257 |
| Checked: left partial writes | 0 | 0 |
| False alarms (correct programs refused) | 1 | 0 |
| Controls (wrong dates, signs) caught | 0 of 14 | 0 of 15 |

*Table 2. The error-injection study (Appendix H has each family).*

<picture><source media="(prefers-color-scheme: dark)" srcset="report/figures/fig5-injected-mistakes-dark.svg"><img src="report/figures/fig5-injected-mistakes.svg" alt="Stacked bars for each kind of injected mistake, unchecked and checked; checked bars are almost entirely caught by tsc, unchecked bars split between server rejections, crashes and silent or latent errors; the two control families are silently wrong either way." width="760"></picture>

*Figure 5. Where injected mistakes surface, both APIs.*

**The checker's value is in the silent cases.** A misread result field (`o.total` for `o.totalCents`) gives `undefined`, which becomes `NaN` in a sum or an empty result in a filter. A misread cursor field stops pagination after the first page. Neither raises an error.

**It missed 10 mistakes, all on the unfamiliar API.**
- Nine are wrong-case keys inside conditional spreads such as `...(token ? { pageToken: token } : {})`, where TypeScript doesn't check for unknown properties. This is a common idiom in pagination loops.
- One is a money object returned where its amount was meant. A return value is typed `unknown`, so nothing compares it with the task.

**It can't see mistakes of meaning.** None of the 29 controls (a wrong date range, a wrong sign) was caught, as expected.

## 6. Discussion

**Documentation, not checking, is what mattered here.** Given flong's declarations, models used names, types and enums correctly on both APIs and in both languages. The one systematic mistake came from a fact no type expresses: a numeric maximum. Saying it in a doc comment fixed it completely and saved a round trip per paginated task.

This is a narrow result. It rests on a single constraint (`maximum: 50`) that matters in 13–15 of 22 tasks. But the mechanism is general: whatever a schema says beyond its types (limits, formats, units, defaults, which arguments go together) is invisible to a model that sees only the types. Most real servers' schemas carry such facts in their descriptions.

**Type checking is insurance against a risk these models rarely took.** The injected-mistake study shows the checker catches nearly every type-level mistake before it reaches a server, and prevents partial writes. It also catches the silent result-misreads that nothing else catches.

But with good declarations, frontier models made almost none of those mistakes. Their reliability came from reading the types, not from being corrected by them. A checker's value should grow with weaker models, larger and less familiar APIs, and longer programs. This benchmark has none of those, so it can't measure that value.

**Code mode is cheaper here, and typed descriptions are cheaper still in TypeScript.** Code mode with a full API description halved cost against tool calling. TypeScript declarations are a more compact API description than JSON Schemas, so the documented TypeScript client was the cheapest setup we measured. Python's generated module isn't compact, which is a fixable presentation issue.

## 7. Is this benchmark sufficient?

Not for every question it raises. We audited it against the Agentic Benchmark Checklist [4] and the power analysis in [8].

### 7.1 What it does well

| ABC item | Status here |
|---|---|
| T.4 State reset between tasks | Fresh seed state per episode |
| T.5 Agents isolated from ground truth | **Not enforced:** programs run with the harness's privileges. None of 7,743 programs tried to read files, the environment or the network (scanned) |
| T.6 Frozen environment | Synthetic, seeded, versioned |
| T.7–T.9 Verified ground truth; oracle solver | 88 oracles across two languages and two APIs, each passing every gate; cross-API state equivalence checked |
| T.10 Pilot inspection | Two harness bugs found this way (§8) |
| O.g State checks cover relevant and irrelevant state | The whole normalized state is compared, so unrequested changes fail |
| O.h Answer parsing stated | Final `ANSWER:` line, numeric or case-insensitive match |
| R.1–R.2 Open data and harness | All code, records and transcripts published |
| R.10 Statistical significance | Paired tests, task-clustered intervals |
| R.12–R.13 Baselines | Do-nothing agent (0/22); plain tool calling (A) |

### 7.2 What it cannot show, and why

1. **Ceiling.** Success rates of 99–100% leave no room to measure whether types help an agent succeed. That's the question users care about most. MCPMark's best model solves 52.6% of its tasks [6]; ours are too easy for these models.
2. **One constraint carries the effect.** The documentation result rests on a single undocumented limit in 13–15 tasks. How much documentation matters elsewhere depends on how many such facts real schemas carry and how often agents trip on them. This benchmark doesn't measure that.
3. **No holdout.** The documentation change was designed after this benchmark exposed the page-size problem, then evaluated on the same benchmark. AI Agents That Matter [9] would call this in-distribution evaluation. The effect needs confirming on servers and tasks that played no part in designing the change.
4. **Statistical power.** With 22 tasks, the minimum detectable effect at 80% power is about 0.29 invalid calls per episode, and about 15% of cost (2.80 × clustered SE; Appendix C). Smaller effects, such as the gates' 3–8% cost changes, are at the edge of detection.

   For success rates, Miller's eq. 9 [8] gives the task count needed. Suppose a baseline success near 70% and a per-task correlation of 0.5 between setups. Detecting a 10-point difference then needs about 165 tasks, and a 5-point difference about 660.
5. **One server, one domain, tasks by the author.** The unfamiliar API stresses naming, not realism. Real servers have inaccurate schemas, which make a strict checker refuse correct programs, and lenient validation, which makes a client-side check matter. Neither is tested.
6. **One model family, one effort setting, one harness.** Results may differ for other providers' models, at other reasoning efforts (MCPMark found large effort effects [6]), and in production agent harnesses.
7. **Prompt sensitivity is untested.** Each setup has one prompt template.

### 7.3 What we would need, in priority order

| | Experiment | Answers | Size and rough cost |
|---|---|---|---|
| 1 | **Held-out, realistic tasks.** Port MCPMark's PostgreSQL and Filesystem tasks (51 tasks, programmatic verifiers) [6]. Run B, C, H and PB, PC, PH | Does the documentation effect hold on servers and tasks it wasn't designed on? Do types affect success where success is hard? | 51 tasks × 6 setups × 3 models × 3 runs ≈ 2,750 episodes; MCPMark averages 16 turns, so roughly $300–800 |
| 2 | **Schema census.** Sample 50–100 public MCP servers' tool lists. Measure how often properties carry descriptions and constraints that types can't express | How much documentation the effect has to work with in the wild | No model cost; about a day |
| 3 | **Constraint suite.** 40–60 tasks on the shop that each hinge on a different kind of constraint: ranges, formats, patterns, mutually exclusive arguments, units, defaults, deprecations | Whether documentation helps beyond one limit | ≈ $40 at current per-episode costs |
| 4 | **Lenient and inaccurate servers.** Variants of the shop that clamp or ignore bad arguments, or whose schemas disagree with their behavior | The value of the client-side argument check, and the checker's false-alarm rate | ≈ $30 |
| 5 | **Harder regime.** Larger API surfaces (50–100 tools), longer workflows, smaller models or lower effort. Size it to 150+ tasks | Whether type checking helps success when models make type-level mistakes | ≈ $150–300 |
| 6 | **Breadth.** Other providers' models, an effort sweep, and production harnesses (Claude Code, the Agent SDK) | Generality across models and harnesses | Depends on scope |
| 7 | **Hygiene.** Run programs in a real sandbox (ABC T.5); have a person review a stratified sample of transcripts and grades; add prompt-template variants | Isolation, grader validity, prompt sensitivity | Mostly engineering time |

## 8. Threats to validity and corrections

**Internal validity.** Two harness bugs were found during this work.

1. **Grading by key order.** The first grader compared objects by key order, so it failed correct answers whose keys came in a different order. All 216 affected episodes were rerun under a fixed grader, not just the failed ones. Each record now stores its final state changes, so a future grader fix can re-grade without rerunning.
2. **Missing declarations.** Extending the harness to a second API made the prompts for setups C–G show `[object Object]` in place of flong's declarations. An earlier version of this report drew conclusions from those runs, and they are withdrawn. Their records are kept separately (Appendix I).

   The setups were rerun. The one unaffected run agrees exactly with the rerun on the tasks both covered (§5.1). The self-test now checks every prompt.

**Construct validity.** "Invalid calls" counts calls whose arguments the schema rules out. That's a proxy for wasted work, not for harm. On this strict server they cost a turn, not data.

**External validity.** See §7.2.

**Reproducibility.** Model outputs vary between runs. We report three runs per cell and task-clustered intervals. Exact model behavior may drift as models are updated.

## 9. Recommendations for flong

1. **Keep the doc comments.** They account for the whole measured improvement: 0.55 fewer invalid calls, 0.6 fewer turns and 16–26% lower cost per episode, in both languages. This holds pending the held-out test in §7.3.
2. **Reconsider the client-side argument check.** It refused one call in 1,584 episodes, and it duplicates a strict server's validation. It adds a dependency on the SDK's validator in TypeScript and an untyped `jsonschema` import in Python. Keep it if lenient servers (§7.3, item 4) show a need; otherwise remove it.
3. **Make the Python module more compact for prompts.** It costs 18–22% more tokens than the JSON Schemas it replaces.
4. **Position type checking as insurance, not a success booster.** It reliably catches type-level mistakes before they reach a server, including silent misreads (§5.6), but frontier models rarely make them when the API is well described. If a code-mode gate is offered, reject `any`, `as unknown as`, `as never` and `@ts-` directives, since models reach for them in a third of episodes.

## 10. Reproducing

```sh
cd bench/codemode && npm install && uv sync --project ../../tooling
npm run generate          # FLONG_BEFORE=<flong at 0f55b8d> also rebuilds generated/
npm run selftest
node src/mutate.mts && node src/mutate.mts --hard
M=claude-haiku-5-5,claude-sonnet-5-5,claude-opus-5-5
ANTHROPIC_API_KEY=... node src/run.mts --models $M --setups A,B,C,D,E,F,H,I,PB,PC,PH,PI --reps 3
ANTHROPIC_API_KEY=... node src/run.mts --suite hard --models $M --setups A,B,C,D,E,F,H,I,PB,PC,PH,PI --reps 3
node src/analyze.mts && node src/report-tables.mts
uv run --with matplotlib --with numpy python src/figures.py
```

| | |
|---|---|
| Models | `claude-haiku-5-5`, `claude-sonnet-5-5`, `claude-opus-5-5` |
| Model settings | Adaptive thinking, `effort: medium`, default temperature, `max_tokens` 16,000, at most 24 turns, top-level prompt caching |
| Prices ($ per million tokens: input / output / cache read; cache writes at 1.25× input) | Haiku 0.10 / 0.50 / 0.01 · Sonnet 2 / 10 / 0.10 · Opus 4 / 20 / 0.20 |
| Spend | $54.90 for the 4,752 reported episodes; $26.73 for the withdrawn records |
| Software | MCP TypeScript SDK 1.32.2 · MCP Python SDK 2.3.0 · TypeScript 5.9.3 · mypy 2.4.1 · Node 22 · Python 3.13 |
| flong commits | before: `0f55b8d` · documented: `8c317ce` |
| Results | `results/runs.jsonl` and `runs-hard.jsonl`: one record per episode, with every invalid call's arguments and message, every type error, and the final state changes |
| Summary | `results/summary.json` |
| Error-injection study | `results/mutants*.json` |
| Transcripts | `results/transcripts.tar.gz` |
| Withdrawn runs | `results/runs-prompt-bug.jsonl` |

## References

1. X. Wang, Y. Chen, L. Yuan, Y. Zhang, Y. Li, H. Peng, H. Ji. *Executable Code Actions Elicit Better LLM Agents.* ICML 2024. https://arxiv.org/abs/2402.01030
2. K. Varda, S. Pai. *Code Mode: the better way to use MCP.* Cloudflare blog, Sep 2025. https://blog.cloudflare.com/code-mode/
3. A. Jones, C. Kelly. *Code execution with MCP: Building more efficient agents.* Anthropic Engineering, Nov 2025. https://www.anthropic.com/engineering/code-execution-with-mcp
4. Y. Zhu et al. *Establishing Best Practices for Building Rigorous Agentic Benchmarks.* 2025. https://arxiv.org/abs/2507.02825
5. S. Yao, N. Shinn, P. Razavi, K. Narasimhan. *τ-bench: A Benchmark for Tool-Agent-User Interaction in Real-World Domains.* 2024. https://arxiv.org/abs/2406.12045
6. Z. Wu et al. *MCPMark: A Benchmark for Stress-Testing Realistic and Comprehensive MCP Use.* 2025. https://arxiv.org/abs/2509.24002
7. Salesforce AI Research. *MCP-Universe: Benchmarking Large Language Models with Real-World Model Context Protocol Servers.* 2025. https://arxiv.org/abs/2508.14704
8. E. Miller. *Adding Error Bars to Evals: A Statistical Approach to Language Model Evaluations.* 2024. https://arxiv.org/abs/2411.00640
9. S. Kapoor, B. Stroebl, Z. S. Siegel, N. Nadgir, A. Narayanan. *AI Agents That Matter.* 2024. https://arxiv.org/abs/2407.01502
10. Anthropic. *Writing effective tools for AI agents — with agents.* Anthropic Engineering, Sep 2025. https://www.anthropic.com/engineering/writing-tools-for-agents

---

## Appendices

Appendices A–I are generated from `results/` by `src/report-tables.mts`, so every number in them comes from the data.

<!-- Appendix tables: generated by src/report-tables.mts; do not edit below. -->

### A. Results per setup (all three models pooled)

Invalid calls carry a 95% interval from resampling tasks. pass^3 is the share of (model, task) pairs whose three runs all passed. Tokens are means per episode: uncached input, cache reads, cache writes, output.

**Conventional API** (198 episodes per setup)

| Setup | Passed | pass^3 | Invalid calls / ep [95%] | Server rejections / ep | Client refusals / ep | Programs sent back / ep | Turns | Input | Cache read | Cache write | Output | Cost / ep | Seconds / ep |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 197/198 | 98.5% | 0.00 [0.00, 0.00] | 0.000 | 0.000 | 0.00 | 3.45 | 9 | 22.6k | 4.1k | 1.1k | $0.0227 | 7.5 |
| B | 198/198 | 100.0% | 0.00 [0.00, 0.00] | 0.000 | 0.000 | 0.00 | 2.46 | 7 | 24.2k | 0.8k | 0.5k | $0.0091 | 4.0 |
| C | 198/198 | 100.0% | 0.55 [0.36, 0.74] | 0.551 | 0.000 | 0.00 | 3.03 | 8 | 13.5k | 1.1k | 0.7k | $0.0106 | 5.1 |
| D | 198/198 | 100.0% | 0.55 [0.33, 0.73] | 0.545 | 0.000 | 0.04 | 3.02 | 8 | 13.6k | 1.2k | 0.7k | $0.0109 | 5.5 |
| E | 198/198 | 100.0% | 0.00 [0.00, 0.00] | 0.000 | 0.000 | 0.03 | 2.48 | 7 | 31.1k | 1.1k | 0.5k | $0.0110 | 4.3 |
| F | 198/198 | 100.0% | 0.55 [0.36, 0.73] | 0.545 | 0.000 | 0.10 | 3.11 | 8 | 14.4k | 1.2k | 0.8k | $0.0110 | 5.6 |
| H | 198/198 | 100.0% | 0.00 [0.00, 0.00] | 0.000 | 0.000 | 0.00 | 2.42 | 7 | 14.4k | 0.9k | 0.5k | $0.0082 | 3.9 |
| I | 198/198 | 100.0% | 0.00 [0.00, 0.00] | 0.000 | 0.000 | 0.06 | 2.46 | 7 | 14.8k | 0.9k | 0.5k | $0.0087 | 4.2 |
| PB | 198/198 | 100.0% | 0.02 [0.00, 0.04] | 0.015 | 0.000 | 0.00 | 2.35 | 7 | 23.0k | 0.8k | 0.5k | $0.0087 | 5.1 |
| PC | 198/198 | 100.0% | 0.56 [0.34, 0.76] | 0.556 | 0.000 | 0.00 | 2.98 | 8 | 31.3k | 1.1k | 0.7k | $0.0121 | 6.8 |
| PH | 198/198 | 100.0% | 0.00 [0.00, 0.00] | 0.000 | 0.000 | 0.00 | 2.35 | 7 | 28.4k | 0.8k | 0.5k | $0.0091 | 5.2 |
| PI | 198/198 | 100.0% | 0.00 [0.00, 0.00] | 0.000 | 0.000 | 0.61 | 2.99 | 8 | 36.7k | 1.1k | 0.7k | $0.0116 | 6.7 |

**Unfamiliar API** (198 episodes per setup)

| Setup | Passed | pass^3 | Invalid calls / ep [95%] | Server rejections / ep | Client refusals / ep | Programs sent back / ep | Turns | Input | Cache read | Cache write | Output | Cost / ep | Seconds / ep |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 198/198 | 100.0% | 0.00 [0.00, 0.00] | 0.000 | 0.000 | 0.00 | 3.46 | 9 | 20.0k | 4.5k | 1.2k | $0.0235 | 7.7 |
| B | 197/198 | 98.5% | 0.00 [0.00, 0.00] | 0.000 | 0.000 | 0.00 | 2.60 | 7 | 24.8k | 1.2k | 0.5k | $0.0098 | 4.6 |
| C | 198/198 | 100.0% | 0.55 [0.35, 0.73] | 0.545 | 0.000 | 0.00 | 3.10 | 8 | 13.1k | 1.3k | 0.7k | $0.0106 | 5.3 |
| D | 198/198 | 100.0% | 0.54 [0.33, 0.72] | 0.535 | 0.000 | 0.07 | 3.13 | 8 | 13.5k | 1.4k | 0.7k | $0.0115 | 5.7 |
| E | 198/198 | 100.0% | 0.00 [0.00, 0.00] | 0.000 | 0.000 | 0.05 | 2.55 | 7 | 31.6k | 1.3k | 0.6k | $0.0113 | 4.4 |
| F | 196/198 | 98.5% | 0.53 [0.34, 0.72] | 0.530 | 0.000 | 0.16 | 3.27 | 9 | 14.4k | 1.4k | 0.8k | $0.0122 | 5.9 |
| H | 198/198 | 100.0% | 0.01 [0.00, 0.02] | 0.000 | 0.005 | 0.00 | 2.58 | 7 | 13.3k | 1.1k | 0.5k | $0.0089 | 4.4 |
| I | 198/198 | 100.0% | 0.00 [0.00, 0.00] | 0.000 | 0.000 | 0.12 | 2.66 | 7 | 14.2k | 1.2k | 0.6k | $0.0090 | 4.3 |
| PB | 198/198 | 100.0% | 0.00 [0.00, 0.00] | 0.000 | 0.000 | 0.00 | 2.53 | 7 | 24.2k | 1.0k | 0.5k | $0.0097 | 5.6 |
| PC | 196/198 | 98.5% | 0.58 [0.38, 0.76] | 0.576 | 0.000 | 0.00 | 3.17 | 8 | 32.5k | 1.3k | 0.8k | $0.0138 | 7.5 |
| PH | 198/198 | 100.0% | 0.00 [0.00, 0.00] | 0.000 | 0.000 | 0.00 | 2.55 | 7 | 28.9k | 1.1k | 0.6k | $0.0109 | 5.7 |
| PI | 198/198 | 100.0% | 0.00 [0.00, 0.00] | 0.000 | 0.000 | 0.59 | 3.09 | 8 | 35.5k | 1.3k | 0.8k | $0.0125 | 7.3 |

### B. Results per model, setup and API

| API | Model | Setup | Passed | Invalid calls / ep | Programs sent back / ep | Episodes with a type escape | Turns | Tokens | Cost / ep | Seconds / ep |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Conventional | Haiku 5.5 | A | 66/66 | 0.00 | 0.00 | 0.0% | 3.42 | 28.2k | $0.0015 | 6.1 |
| Conventional | Haiku 5.5 | B | 66/66 | 0.00 | 0.00 | 0.0% | 2.48 | 26.0k | $0.0007 | 3.4 |
| Conventional | Haiku 5.5 | C | 66/66 | 0.53 | 0.00 | 0.0% | 3.02 | 15.8k | $0.0007 | 4.0 |
| Conventional | Haiku 5.5 | D | 66/66 | 0.55 | 0.09 | 31.8% | 3.14 | 17.0k | $0.0008 | 4.9 |
| Conventional | Haiku 5.5 | E | 66/66 | 0.00 | 0.05 | 31.8% | 2.53 | 33.8k | $0.0008 | 3.5 |
| Conventional | Haiku 5.5 | F | 66/66 | 0.55 | 0.21 | 16.7% | 3.35 | 18.7k | $0.0009 | 5.0 |
| Conventional | Haiku 5.5 | H | 66/66 | 0.00 | 0.00 | 0.0% | 2.41 | 16.3k | $0.0006 | 3.4 |
| Conventional | Haiku 5.5 | I | 66/66 | 0.00 | 0.14 | 12.1% | 2.55 | 17.4k | $0.0007 | 3.6 |
| Conventional | Haiku 5.5 | PB | 66/66 | 0.00 | 0.00 | 0.0% | 2.42 | 25.6k | $0.0007 | 4.6 |
| Conventional | Haiku 5.5 | PC | 66/66 | 0.61 | 0.00 | 0.0% | 3.14 | 35.8k | $0.0010 | 6.2 |
| Conventional | Haiku 5.5 | PH | 66/66 | 0.00 | 0.00 | 0.0% | 2.52 | 32.6k | $0.0008 | 4.8 |
| Conventional | Haiku 5.5 | PI | 66/66 | 0.00 | 1.17 | 0.0% | 3.55 | 46.5k | $0.0011 | 7.0 |
| Conventional | Sonnet 5.5 | A | 65/66 | 0.00 | 0.00 | 0.0% | 3.36 | 26.2k | $0.0217 | 7.0 |
| Conventional | Sonnet 5.5 | B | 66/66 | 0.00 | 0.00 | 0.0% | 2.36 | 23.7k | $0.0069 | 3.3 |
| Conventional | Sonnet 5.5 | C | 66/66 | 0.58 | 0.00 | 0.0% | 2.89 | 13.7k | $0.0080 | 4.4 |
| Conventional | Sonnet 5.5 | D | 66/66 | 0.55 | 0.02 | 31.8% | 2.83 | 13.6k | $0.0083 | 4.5 |
| Conventional | Sonnet 5.5 | E | 66/66 | 0.00 | 0.03 | 36.4% | 2.29 | 29.5k | $0.0083 | 3.8 |
| Conventional | Sonnet 5.5 | F | 66/66 | 0.55 | 0.08 | 1.5% | 2.86 | 14.0k | $0.0086 | 4.8 |
| Conventional | Sonnet 5.5 | H | 66/66 | 0.00 | 0.00 | 0.0% | 2.27 | 14.0k | $0.0061 | 3.4 |
| Conventional | Sonnet 5.5 | I | 66/66 | 0.00 | 0.03 | 0.0% | 2.26 | 14.2k | $0.0061 | 3.4 |
| Conventional | Sonnet 5.5 | PB | 66/66 | 0.05 | 0.00 | 0.0% | 2.27 | 22.9k | $0.0070 | 4.5 |
| Conventional | Sonnet 5.5 | PC | 66/66 | 0.52 | 0.00 | 0.0% | 2.73 | 29.4k | $0.0095 | 5.6 |
| Conventional | Sonnet 5.5 | PH | 66/66 | 0.00 | 0.00 | 0.0% | 2.21 | 27.4k | $0.0076 | 4.4 |
| Conventional | Sonnet 5.5 | PI | 66/66 | 0.00 | 0.56 | 0.0% | 2.74 | 34.7k | $0.0107 | 5.8 |
| Conventional | Opus 5.5 | A | 66/66 | 0.00 | 0.00 | 0.0% | 3.58 | 28.9k | $0.0451 | 9.3 |
| Conventional | Opus 5.5 | B | 66/66 | 0.00 | 0.00 | 0.0% | 2.55 | 26.6k | $0.0198 | 5.3 |
| Conventional | Opus 5.5 | C | 66/66 | 0.55 | 0.00 | 3.0% | 3.18 | 16.4k | $0.0230 | 6.9 |
| Conventional | Opus 5.5 | D | 66/66 | 0.55 | 0.00 | 40.9% | 3.08 | 16.1k | $0.0235 | 7.0 |
| Conventional | Opus 5.5 | E | 66/66 | 0.00 | 0.00 | 37.9% | 2.62 | 34.9k | $0.0238 | 5.7 |
| Conventional | Opus 5.5 | F | 66/66 | 0.55 | 0.02 | 0.0% | 3.11 | 16.5k | $0.0237 | 7.1 |
| Conventional | Opus 5.5 | H | 66/66 | 0.00 | 0.00 | 3.0% | 2.59 | 17.0k | $0.0180 | 4.9 |
| Conventional | Opus 5.5 | I | 66/66 | 0.00 | 0.00 | 0.0% | 2.58 | 17.3k | $0.0193 | 5.6 |
| Conventional | Opus 5.5 | PB | 66/66 | 0.00 | 0.00 | 0.0% | 2.36 | 24.4k | $0.0183 | 6.1 |
| Conventional | Opus 5.5 | PC | 66/66 | 0.55 | 0.00 | 0.0% | 3.09 | 34.3k | $0.0259 | 8.6 |
| Conventional | Opus 5.5 | PH | 66/66 | 0.00 | 0.00 | 0.0% | 2.33 | 29.3k | $0.0188 | 6.3 |
| Conventional | Opus 5.5 | PI | 66/66 | 0.00 | 0.11 | 0.0% | 2.68 | 34.4k | $0.0229 | 7.4 |
| Unfamiliar | Haiku 5.5 | A | 66/66 | 0.00 | 0.00 | 0.0% | 3.33 | 25.3k | $0.0015 | 6.2 |
| Unfamiliar | Haiku 5.5 | B | 66/66 | 0.00 | 0.00 | 0.0% | 2.67 | 27.8k | $0.0008 | 3.9 |
| Unfamiliar | Haiku 5.5 | C | 66/66 | 0.58 | 0.00 | 0.0% | 3.27 | 16.8k | $0.0008 | 4.5 |
| Unfamiliar | Haiku 5.5 | D | 66/66 | 0.50 | 0.20 | 16.7% | 3.32 | 17.6k | $0.0008 | 4.9 |
| Unfamiliar | Haiku 5.5 | E | 66/66 | 0.00 | 0.14 | 22.7% | 2.73 | 36.6k | $0.0009 | 4.0 |
| Unfamiliar | Haiku 5.5 | F | 66/66 | 0.48 | 0.36 | 33.3% | 3.48 | 18.6k | $0.0009 | 5.2 |
| Unfamiliar | Haiku 5.5 | H | 66/66 | 0.00 | 0.00 | 0.0% | 2.59 | 15.7k | $0.0007 | 3.7 |
| Unfamiliar | Haiku 5.5 | I | 66/66 | 0.00 | 0.32 | 28.8% | 3.02 | 18.9k | $0.0008 | 4.2 |
| Unfamiliar | Haiku 5.5 | PB | 66/66 | 0.00 | 0.00 | 0.0% | 2.64 | 27.7k | $0.0008 | 5.1 |
| Unfamiliar | Haiku 5.5 | PC | 66/66 | 0.56 | 0.00 | 0.0% | 3.27 | 36.7k | $0.0010 | 6.7 |
| Unfamiliar | Haiku 5.5 | PH | 66/66 | 0.00 | 0.00 | 0.0% | 2.64 | 32.3k | $0.0008 | 5.2 |
| Unfamiliar | Haiku 5.5 | PI | 66/66 | 0.00 | 1.08 | 3.0% | 3.73 | 46.3k | $0.0012 | 7.6 |
| Unfamiliar | Sonnet 5.5 | A | 66/66 | 0.00 | 0.00 | 0.0% | 3.36 | 23.5k | $0.0215 | 7.1 |
| Unfamiliar | Sonnet 5.5 | B | 65/66 | 0.00 | 0.00 | 0.0% | 2.52 | 24.8k | $0.0077 | 3.6 |
| Unfamiliar | Sonnet 5.5 | C | 66/66 | 0.55 | 0.00 | 0.0% | 2.92 | 13.4k | $0.0086 | 4.4 |
| Unfamiliar | Sonnet 5.5 | D | 66/66 | 0.53 | 0.00 | 40.9% | 2.83 | 13.0k | $0.0086 | 4.6 |
| Unfamiliar | Sonnet 5.5 | E | 66/66 | 0.00 | 0.00 | 34.8% | 2.36 | 30.0k | $0.0087 | 3.7 |
| Unfamiliar | Sonnet 5.5 | F | 64/66 | 0.55 | 0.09 | 6.1% | 2.97 | 13.9k | $0.0089 | 4.7 |
| Unfamiliar | Sonnet 5.5 | H | 66/66 | 0.00 | 0.00 | 0.0% | 2.44 | 13.5k | $0.0067 | 3.8 |
| Unfamiliar | Sonnet 5.5 | I | 66/66 | 0.00 | 0.03 | 3.0% | 2.38 | 13.4k | $0.0069 | 3.5 |
| Unfamiliar | Sonnet 5.5 | PB | 66/66 | 0.00 | 0.00 | 0.0% | 2.38 | 23.6k | $0.0077 | 4.8 |
| Unfamiliar | Sonnet 5.5 | PC | 64/66 | 0.58 | 0.00 | 0.0% | 2.92 | 30.9k | $0.0107 | 6.5 |
| Unfamiliar | Sonnet 5.5 | PH | 66/66 | 0.00 | 0.00 | 0.0% | 2.38 | 27.7k | $0.0083 | 4.7 |
| Unfamiliar | Sonnet 5.5 | PI | 66/66 | 0.00 | 0.59 | 0.0% | 2.86 | 34.1k | $0.0114 | 6.2 |
| Unfamiliar | Opus 5.5 | A | 66/66 | 0.00 | 0.00 | 0.0% | 3.70 | 28.2k | $0.0476 | 9.9 |
| Unfamiliar | Opus 5.5 | B | 66/66 | 0.00 | 0.00 | 0.0% | 2.62 | 26.8k | $0.0209 | 6.3 |
| Unfamiliar | Opus 5.5 | C | 66/66 | 0.52 | 0.00 | 6.1% | 3.11 | 15.1k | $0.0225 | 6.9 |
| Unfamiliar | Opus 5.5 | D | 66/66 | 0.58 | 0.02 | 45.5% | 3.23 | 16.1k | $0.0250 | 7.6 |
| Unfamiliar | Opus 5.5 | E | 66/66 | 0.00 | 0.00 | 48.5% | 2.56 | 33.6k | $0.0242 | 5.6 |
| Unfamiliar | Opus 5.5 | F | 66/66 | 0.56 | 0.02 | 1.5% | 3.36 | 17.3k | $0.0267 | 7.9 |
| Unfamiliar | Opus 5.5 | H | 66/66 | 0.02 | 0.00 | 3.0% | 2.70 | 15.7k | $0.0193 | 5.8 |
| Unfamiliar | Opus 5.5 | I | 66/66 | 0.00 | 0.00 | 0.0% | 2.59 | 15.6k | $0.0194 | 5.3 |
| Unfamiliar | Opus 5.5 | PB | 66/66 | 0.00 | 0.00 | 0.0% | 2.58 | 26.2k | $0.0206 | 7.0 |
| Unfamiliar | Opus 5.5 | PC | 66/66 | 0.59 | 0.00 | 0.0% | 3.30 | 36.1k | $0.0296 | 9.3 |
| Unfamiliar | Opus 5.5 | PH | 66/66 | 0.00 | 0.00 | 0.0% | 2.64 | 31.6k | $0.0234 | 7.2 |
| Unfamiliar | Opus 5.5 | PI | 66/66 | 0.00 | 0.11 | 1.5% | 2.68 | 32.4k | $0.0248 | 8.0 |

### C. Paired comparisons

Each comparison pairs the same model, task and run (198 pairs per API). Changes are b − a. "Episode" intervals resample pairs; "task" intervals resample whole tasks, which is the honest interval when episodes of a task are correlated. Clustered SE follows Miller (2024), eq. 8. MDE is the minimum detectable effect at α = 0.05 and 80% power (2.80 × clustered SE). McNemar counts the pairs where only one setup passed.

| API | Comparison | Measure | Mean a | Mean b | Change | 95% episode | 95% task | SE naive | SE clustered | MDE | Tasks changed | Pass/fail (McNemar) |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Conventional | B − A | Invalid calls / ep | 0.000 | 0.000 | 0.000 | [0.000, 0.000] | [0.000, 0.000] | 0.000 | 0.000 | 0.000 | 0/22 | 0/1, p = 1.000 |
| Conventional | B − A | Turns | 3.45 | 2.46 | -0.99 | [-1.21, -0.79] | [-1.56, -0.51] | 0.11 | 0.28 | 0.78 | 16/22 |  |
| Conventional | B − A | Tokens | 27.8k | 25.4k | -2.4k | [-7.3k, 1.7k] | [-14.3k, 7.5k] | 2.2k | 5.7k | 16.0k | 22/22 |  |
| Conventional | B − A | Cost / ep | $0.02275 | $0.00911 | $-0.01364 | [$-0.01991, $-0.00861] | [$-0.02553, $-0.00367] | $0.00257 | $0.00565 | $0.01581 | 22/22 |  |
| Conventional | C − B | Invalid calls / ep | 0.000 | 0.551 | 0.551 | [0.480, 0.616] | [0.338, 0.737] | 0.035 | 0.103 | 0.289 | 13/22 | 0/0, p = 1.000 |
| Conventional | C − B | Turns | 2.46 | 3.03 | 0.57 | [0.44, 0.65] | [0.35, 0.77] | 0.05 | 0.11 | 0.32 | 16/22 |  |
| Conventional | C − B | Tokens | 25.4k | 15.3k | -10.1k | [-11.1k, -9.4k] | [-12.0k, -8.5k] | 0.4k | 0.9k | 2.5k | 22/22 |  |
| Conventional | C − B | Cost / ep | $0.00911 | $0.01057 | $0.00146 | [$0.00066, $0.00220] | [$0.00024, $0.00256] | $0.00038 | $0.00059 | $0.00165 | 22/22 |  |
| Conventional | D − C | Invalid calls / ep | 0.551 | 0.545 | -0.005 | [-0.025, 0.010] | [-0.015, 0.000] | 0.011 | 0.005 | 0.014 | 2/22 | 0/0, p = 1.000 |
| Conventional | D − C | Turns | 3.03 | 3.02 | -0.02 | [-0.08, 0.05] | [-0.09, 0.05] | 0.03 | 0.04 | 0.10 | 14/22 |  |
| Conventional | D − C | Tokens | 15.3k | 15.6k | 0.3k | [-0.1k, 0.6k] | [-0.2k, 0.7k] | 0.2k | 0.2k | 0.6k | 22/22 |  |
| Conventional | D − C | Cost / ep | $0.01057 | $0.01087 | $0.00030 | [$-0.00000, $0.00061] | [$0.00002, $0.00063] | $0.00016 | $0.00015 | $0.00041 | 22/22 |  |
| Conventional | F − D | Invalid calls / ep | 0.545 | 0.545 | 0.000 | [-0.010, 0.010] | [-0.015, 0.015] | 0.007 | 0.007 | 0.020 | 2/22 | 0/0, p = 1.000 |
| Conventional | F − D | Turns | 3.02 | 3.11 | 0.09 | [0.02, 0.18] | [0.01, 0.18] | 0.04 | 0.05 | 0.13 | 16/22 |  |
| Conventional | F − D | Tokens | 15.6k | 16.4k | 0.9k | [0.2k, 1.5k] | [0.4k, 1.4k] | 0.3k | 0.3k | 0.8k | 22/22 |  |
| Conventional | F − D | Cost / ep | $0.01087 | $0.01104 | $0.00017 | [$-0.00018, $0.00054] | [$-0.00028, $0.00070] | $0.00019 | $0.00026 | $0.00072 | 22/22 |  |
| Conventional | E − D | Invalid calls / ep | 0.545 | 0.000 | -0.545 | [-0.611, -0.475] | [-0.727, -0.328] | 0.035 | 0.104 | 0.292 | 13/22 | 0/0, p = 1.000 |
| Conventional | E − D | Turns | 3.02 | 2.48 | -0.54 | [-0.62, -0.44] | [-0.73, -0.34] | 0.05 | 0.10 | 0.29 | 18/22 |  |
| Conventional | E − D | Tokens | 15.6k | 32.7k | 17.2k | [16.4k, 18.2k] | [15.4k, 19.1k] | 0.5k | 1.0k | 2.7k | 22/22 |  |
| Conventional | E − D | Cost / ep | $0.01087 | $0.01097 | $0.00010 | [$-0.00054, $0.00085] | [$-0.00113, $0.00143] | $0.00036 | $0.00063 | $0.00176 | 22/22 |  |
| Conventional | E − B | Invalid calls / ep | 0.000 | 0.000 | 0.000 | [0.000, 0.000] | [0.000, 0.000] | 0.000 | 0.000 | 0.000 | 0/22 | 0/0, p = 1.000 |
| Conventional | E − B | Turns | 2.46 | 2.48 | 0.02 | [-0.05, 0.08] | [-0.06, 0.10] | 0.03 | 0.04 | 0.11 | 15/22 |  |
| Conventional | E − B | Tokens | 25.4k | 32.7k | 7.3k | [6.5k, 8.2k] | [6.3k, 8.3k] | 0.4k | 0.5k | 1.4k | 22/22 |  |
| Conventional | E − B | Cost / ep | $0.00911 | $0.01097 | $0.00186 | [$0.00125, $0.00237] | [$0.00132, $0.00246] | $0.00028 | $0.00030 | $0.00083 | 22/22 |  |
| Conventional | H − C | Invalid calls / ep | 0.551 | 0.000 | -0.551 | [-0.616, -0.475] | [-0.737, -0.338] | 0.035 | 0.103 | 0.289 | 13/22 | 0/0, p = 1.000 |
| Conventional | H − C | Turns | 3.03 | 2.42 | -0.61 | [-0.71, -0.51] | [-0.82, -0.38] | 0.05 | 0.12 | 0.33 | 17/22 |  |
| Conventional | H − C | Tokens | 15.3k | 15.8k | 0.5k | [-0.2k, 1.1k] | [-0.8k, 1.7k] | 0.3k | 0.7k | 1.9k | 22/22 |  |
| Conventional | H − C | Cost / ep | $0.01057 | $0.00823 | $-0.00235 | [$-0.00298, $-0.00169] | [$-0.00335, $-0.00125] | $0.00033 | $0.00056 | $0.00157 | 22/22 |  |
| Conventional | I − F | Invalid calls / ep | 0.545 | 0.000 | -0.545 | [-0.611, -0.480] | [-0.727, -0.318] | 0.035 | 0.106 | 0.297 | 12/22 | 0/0, p = 1.000 |
| Conventional | I − F | Turns | 3.11 | 2.46 | -0.65 | [-0.74, -0.55] | [-0.86, -0.40] | 0.05 | 0.12 | 0.35 | 16/22 |  |
| Conventional | I − F | Tokens | 16.4k | 16.3k | -0.1k | [-0.9k, 0.5k] | [-1.5k, 1.4k] | 0.4k | 0.8k | 2.1k | 22/22 |  |
| Conventional | I − F | Cost / ep | $0.01104 | $0.00871 | $-0.00234 | [$-0.00303, $-0.00167] | [$-0.00350, $-0.00116] | $0.00034 | $0.00061 | $0.00171 | 22/22 |  |
| Conventional | H − B | Invalid calls / ep | 0.000 | 0.000 | 0.000 | [0.000, 0.000] | [0.000, 0.000] | 0.000 | 0.000 | 0.000 | 0/22 | 0/0, p = 1.000 |
| Conventional | H − B | Turns | 2.46 | 2.42 | -0.04 | [-0.11, 0.03] | [-0.10, 0.02] | 0.03 | 0.03 | 0.08 | 11/22 |  |
| Conventional | H − B | Tokens | 25.4k | 15.8k | -9.7k | [-10.4k, -8.9k] | [-10.6k, -8.9k] | 0.3k | 0.4k | 1.2k | 22/22 |  |
| Conventional | H − B | Cost / ep | $0.00911 | $0.00823 | $-0.00088 | [$-0.00155, $-0.00033] | [$-0.00151, $-0.00034] | $0.00026 | $0.00029 | $0.00083 | 22/22 |  |
| Conventional | I − B | Invalid calls / ep | 0.000 | 0.000 | 0.000 | [0.000, 0.000] | [0.000, 0.000] | 0.000 | 0.000 | 0.000 | 0/22 | 0/0, p = 1.000 |
| Conventional | I − B | Turns | 2.46 | 2.46 | -0.01 | [-0.08, 0.06] | [-0.08, 0.07] | 0.04 | 0.04 | 0.11 | 16/22 |  |
| Conventional | I − B | Tokens | 25.4k | 16.3k | -9.2k | [-9.9k, -8.5k] | [-10.1k, -8.3k] | 0.4k | 0.5k | 1.4k | 22/22 |  |
| Conventional | I − B | Cost / ep | $0.00911 | $0.00871 | $-0.00040 | [$-0.00111, $0.00021] | [$-0.00117, $0.00039] | $0.00029 | $0.00038 | $0.00107 | 22/22 |  |
| Conventional | I − H | Invalid calls / ep | 0.000 | 0.000 | 0.000 | [0.000, 0.000] | [0.000, 0.000] | 0.000 | 0.000 | 0.000 | 0/22 | 0/0, p = 1.000 |
| Conventional | I − H | Turns | 2.42 | 2.46 | 0.04 | [-0.02, 0.10] | [-0.02, 0.08] | 0.03 | 0.03 | 0.07 | 14/22 |  |
| Conventional | I − H | Tokens | 15.8k | 16.3k | 0.5k | [0.0k, 1.0k] | [0.2k, 0.8k] | 0.2k | 0.2k | 0.5k | 22/22 |  |
| Conventional | I − H | Cost / ep | $0.00823 | $0.00871 | $0.00048 | [$0.00011, $0.00086] | [$0.00016, $0.00086] | $0.00018 | $0.00018 | $0.00049 | 22/22 |  |
| Conventional | PC − PB | Invalid calls / ep | 0.015 | 0.556 | 0.540 | [0.460, 0.616] | [0.333, 0.747] | 0.045 | 0.110 | 0.307 | 12/22 | 0/0, p = 1.000 |
| Conventional | PC − PB | Turns | 2.35 | 2.98 | 0.63 | [0.52, 0.74] | [0.38, 0.87] | 0.05 | 0.12 | 0.35 | 17/22 |  |
| Conventional | PC − PB | Tokens | 24.3k | 33.2k | 8.9k | [7.5k, 10.1k] | [6.0k, 11.6k] | 0.6k | 1.5k | 4.1k | 22/22 |  |
| Conventional | PC − PB | Cost / ep | $0.00867 | $0.01212 | $0.00345 | [$0.00258, $0.00440] | [$0.00196, $0.00493] | $0.00043 | $0.00075 | $0.00210 | 22/22 |  |
| Conventional | PH − PC | Invalid calls / ep | 0.556 | 0.000 | -0.556 | [-0.652, -0.480] | [-0.768, -0.343] | 0.045 | 0.112 | 0.312 | 12/22 | 0/0, p = 1.000 |
| Conventional | PH − PC | Turns | 2.98 | 2.35 | -0.63 | [-0.72, -0.54] | [-0.83, -0.41] | 0.05 | 0.11 | 0.30 | 16/22 |  |
| Conventional | PH − PC | Tokens | 33.2k | 29.8k | -3.4k | [-4.5k, -2.3k] | [-5.8k, -0.8k] | 0.6k | 1.3k | 3.6k | 22/22 |  |
| Conventional | PH − PC | Cost / ep | $0.01212 | $0.00906 | $-0.00306 | [$-0.00390, $-0.00215] | [$-0.00460, $-0.00168] | $0.00044 | $0.00075 | $0.00210 | 22/22 |  |
| Conventional | PI − PH | Invalid calls / ep | 0.000 | 0.000 | 0.000 | [0.000, 0.000] | [0.000, 0.000] | 0.000 | 0.000 | 0.000 | 0/22 | 0/0, p = 1.000 |
| Conventional | PI − PH | Turns | 2.35 | 2.99 | 0.64 | [0.55, 0.74] | [0.47, 0.82] | 0.05 | 0.09 | 0.24 | 22/22 |  |
| Conventional | PI − PH | Tokens | 29.8k | 38.5k | 8.8k | [7.6k, 10.1k] | [6.6k, 11.3k] | 0.7k | 1.2k | 3.3k | 22/22 |  |
| Conventional | PI − PH | Cost / ep | $0.00906 | $0.01155 | $0.00249 | [$0.00192, $0.00302] | [$0.00148, $0.00356] | $0.00035 | $0.00058 | $0.00162 | 22/22 |  |
| Conventional | PH − PB | Invalid calls / ep | 0.015 | 0.000 | -0.015 | [-0.030, 0.000] | [-0.035, 0.000] | 0.009 | 0.011 | 0.030 | 2/22 | 0/0, p = 1.000 |
| Conventional | PH − PB | Turns | 2.35 | 2.35 | 0.00 | [-0.07, 0.06] | [-0.06, 0.06] | 0.03 | 0.03 | 0.09 | 15/22 |  |
| Conventional | PH − PB | Tokens | 24.3k | 29.8k | 5.4k | [4.6k, 6.2k] | [4.6k, 6.3k] | 0.4k | 0.5k | 1.3k | 22/22 |  |
| Conventional | PH − PB | Cost / ep | $0.00867 | $0.00906 | $0.00039 | [$-0.00017, $0.00089] | [$-0.00021, $0.00097] | $0.00026 | $0.00031 | $0.00086 | 22/22 |  |
| Conventional | PI − PB | Invalid calls / ep | 0.015 | 0.000 | -0.015 | [-0.030, 0.000] | [-0.040, 0.000] | 0.009 | 0.011 | 0.030 | 2/22 | 0/0, p = 1.000 |
| Conventional | PI − PB | Turns | 2.35 | 2.99 | 0.64 | [0.55, 0.73] | [0.47, 0.80] | 0.05 | 0.08 | 0.24 | 22/22 |  |
| Conventional | PI − PB | Tokens | 24.3k | 38.5k | 14.2k | [13.0k, 15.4k] | [12.0k, 16.5k] | 0.7k | 1.2k | 3.3k | 22/22 |  |
| Conventional | PI − PB | Cost / ep | $0.00867 | $0.01155 | $0.00288 | [$0.00238, $0.00349] | [$0.00205, $0.00373] | $0.00032 | $0.00046 | $0.00128 | 22/22 |  |
| Conventional | PI − PC | Invalid calls / ep | 0.556 | 0.000 | -0.556 | [-0.636, -0.485] | [-0.768, -0.348] | 0.045 | 0.112 | 0.312 | 12/22 | 0/0, p = 1.000 |
| Conventional | PI − PC | Turns | 2.98 | 2.99 | 0.01 | [-0.13, 0.16] | [-0.22, 0.28] | 0.07 | 0.13 | 0.37 | 22/22 |  |
| Conventional | PI − PC | Tokens | 33.2k | 38.5k | 5.4k | [3.7k, 7.3k] | [2.5k, 8.6k] | 0.8k | 1.6k | 4.5k | 22/22 |  |
| Conventional | PI − PC | Cost / ep | $0.01212 | $0.01155 | $-0.00057 | [$-0.00116, $0.00013] | [$-0.00158, $0.00035] | $0.00033 | $0.00049 | $0.00138 | 22/22 |  |
| Unfamiliar | B − A | Invalid calls / ep | 0.000 | 0.000 | 0.000 | [0.000, 0.000] | [0.000, 0.000] | 0.000 | 0.000 | 0.000 | 0/22 | 1/0, p = 1.000 |
| Unfamiliar | B − A | Turns | 3.46 | 2.60 | -0.86 | [-1.08, -0.65] | [-1.44, -0.41] | 0.11 | 0.28 | 0.77 | 17/22 |  |
| Unfamiliar | B − A | Tokens | 25.7k | 26.5k | 0.8k | [-2.8k, 4.4k] | [-11.1k, 9.9k] | 2.0k | 5.5k | 15.4k | 22/22 |  |
| Unfamiliar | B − A | Cost / ep | $0.02355 | $0.00982 | $-0.01373 | [$-0.01967, $-0.00865] | [$-0.02587, $-0.00427] | $0.00261 | $0.00582 | $0.01630 | 22/22 |  |
| Unfamiliar | C − B | Invalid calls / ep | 0.000 | 0.545 | 0.545 | [0.485, 0.616] | [0.338, 0.727] | 0.035 | 0.103 | 0.288 | 13/22 | 0/1, p = 1.000 |
| Unfamiliar | C − B | Turns | 2.60 | 3.10 | 0.50 | [0.41, 0.60] | [0.26, 0.74] | 0.05 | 0.13 | 0.35 | 17/22 |  |
| Unfamiliar | C − B | Tokens | 26.5k | 15.1k | -11.4k | [-12.1k, -10.5k] | [-13.4k, -9.6k] | 0.4k | 1.0k | 2.7k | 22/22 |  |
| Unfamiliar | C − B | Cost / ep | $0.00982 | $0.01064 | $0.00082 | [$0.00016, $0.00131] | [$-0.00027, $0.00187] | $0.00033 | $0.00058 | $0.00162 | 22/22 |  |
| Unfamiliar | D − C | Invalid calls / ep | 0.545 | 0.535 | -0.010 | [-0.045, 0.015] | [-0.040, 0.020] | 0.016 | 0.017 | 0.049 | 4/22 | 0/0, p = 1.000 |
| Unfamiliar | D − C | Turns | 3.10 | 3.13 | 0.03 | [-0.06, 0.10] | [-0.07, 0.12] | 0.04 | 0.05 | 0.13 | 17/22 |  |
| Unfamiliar | D − C | Tokens | 15.1k | 15.6k | 0.5k | [-0.0k, 0.9k] | [-0.0k, 1.0k] | 0.2k | 0.3k | 0.7k | 22/22 |  |
| Unfamiliar | D − C | Cost / ep | $0.01064 | $0.01148 | $0.00084 | [$0.00023, $0.00160] | [$0.00021, $0.00183] | $0.00033 | $0.00040 | $0.00113 | 22/22 |  |
| Unfamiliar | F − D | Invalid calls / ep | 0.535 | 0.530 | -0.005 | [-0.020, 0.025] | [-0.025, 0.010] | 0.013 | 0.009 | 0.024 | 4/22 | 2/0, p = 0.500 |
| Unfamiliar | F − D | Turns | 3.13 | 3.27 | 0.15 | [0.08, 0.23] | [0.07, 0.23] | 0.04 | 0.04 | 0.12 | 16/22 |  |
| Unfamiliar | F − D | Tokens | 15.6k | 16.6k | 1.0k | [0.6k, 1.5k] | [0.6k, 1.6k] | 0.2k | 0.3k | 0.8k | 22/22 |  |
| Unfamiliar | F − D | Cost / ep | $0.01148 | $0.01216 | $0.00068 | [$0.00012, $0.00150] | [$0.00015, $0.00123] | $0.00033 | $0.00028 | $0.00079 | 22/22 |  |
| Unfamiliar | E − D | Invalid calls / ep | 0.535 | 0.000 | -0.535 | [-0.596, -0.460] | [-0.727, -0.338] | 0.036 | 0.101 | 0.283 | 13/22 | 0/0, p = 1.000 |
| Unfamiliar | E − D | Turns | 3.13 | 2.55 | -0.58 | [-0.70, -0.45] | [-0.84, -0.30] | 0.06 | 0.14 | 0.38 | 18/22 |  |
| Unfamiliar | E − D | Tokens | 15.6k | 33.4k | 17.8k | [16.4k, 19.0k] | [15.3k, 20.5k] | 0.6k | 1.3k | 3.6k | 22/22 |  |
| Unfamiliar | E − D | Cost / ep | $0.01148 | $0.01128 | $-0.00021 | [$-0.00090, $0.00074] | [$-0.00157, $0.00132] | $0.00044 | $0.00075 | $0.00211 | 22/22 |  |
| Unfamiliar | E − B | Invalid calls / ep | 0.000 | 0.000 | 0.000 | [0.000, 0.000] | [0.000, 0.000] | 0.000 | 0.000 | 0.000 | 0/22 | 0/1, p = 1.000 |
| Unfamiliar | E − B | Turns | 2.60 | 2.55 | -0.05 | [-0.11, 0.03] | [-0.16, 0.04] | 0.04 | 0.05 | 0.15 | 16/22 |  |
| Unfamiliar | E − B | Tokens | 26.5k | 33.4k | 6.9k | [6.0k, 8.0k] | [5.4k, 8.2k] | 0.5k | 0.7k | 2.0k | 22/22 |  |
| Unfamiliar | E − B | Cost / ep | $0.00982 | $0.01128 | $0.00145 | [$0.00088, $0.00209] | [$0.00079, $0.00223] | $0.00033 | $0.00037 | $0.00103 | 22/22 |  |
| Unfamiliar | H − C | Invalid calls / ep | 0.545 | 0.005 | -0.540 | [-0.606, -0.470] | [-0.727, -0.333] | 0.036 | 0.102 | 0.285 | 13/22 | 0/0, p = 1.000 |
| Unfamiliar | H − C | Turns | 3.10 | 2.58 | -0.53 | [-0.61, -0.43] | [-0.74, -0.28] | 0.05 | 0.12 | 0.33 | 18/22 |  |
| Unfamiliar | H − C | Tokens | 15.1k | 15.0k | -0.1k | [-0.6k, 0.4k] | [-1.3k, 1.2k] | 0.3k | 0.6k | 1.8k | 22/22 |  |
| Unfamiliar | H − C | Cost / ep | $0.01064 | $0.00889 | $-0.00175 | [$-0.00233, $-0.00115] | [$-0.00290, $-0.00050] | $0.00037 | $0.00062 | $0.00175 | 22/22 |  |
| Unfamiliar | I − F | Invalid calls / ep | 0.530 | 0.000 | -0.530 | [-0.601, -0.470] | [-0.712, -0.338] | 0.036 | 0.099 | 0.278 | 13/22 | 0/2, p = 0.500 |
| Unfamiliar | I − F | Turns | 3.27 | 2.66 | -0.61 | [-0.72, -0.52] | [-0.83, -0.38] | 0.06 | 0.12 | 0.34 | 18/22 |  |
| Unfamiliar | I − F | Tokens | 16.6k | 16.0k | -0.6k | [-1.3k, 0.1k] | [-2.1k, 0.8k] | 0.4k | 0.7k | 2.1k | 22/22 |  |
| Unfamiliar | I − F | Cost / ep | $0.01216 | $0.00901 | $-0.00316 | [$-0.00409, $-0.00217] | [$-0.00454, $-0.00175] | $0.00048 | $0.00073 | $0.00205 | 22/22 |  |
| Unfamiliar | H − B | Invalid calls / ep | 0.000 | 0.005 | 0.005 | [0.000, 0.015] | [0.000, 0.015] | 0.005 | 0.005 | 0.014 | 1/22 | 0/1, p = 1.000 |
| Unfamiliar | H − B | Turns | 2.60 | 2.58 | -0.03 | [-0.10, 0.05] | [-0.12, 0.07] | 0.03 | 0.05 | 0.14 | 15/22 |  |
| Unfamiliar | H − B | Tokens | 26.5k | 15.0k | -11.5k | [-12.1k, -10.7k] | [-12.9k, -10.3k] | 0.4k | 0.7k | 1.9k | 22/22 |  |
| Unfamiliar | H − B | Cost / ep | $0.00982 | $0.00889 | $-0.00093 | [$-0.00155, $-0.00035] | [$-0.00179, $-0.00011] | $0.00034 | $0.00044 | $0.00124 | 22/22 |  |
| Unfamiliar | I − B | Invalid calls / ep | 0.000 | 0.000 | 0.000 | [0.000, 0.000] | [0.000, 0.000] | 0.000 | 0.000 | 0.000 | 0/22 | 0/1, p = 1.000 |
| Unfamiliar | I − B | Turns | 2.60 | 2.66 | 0.06 | [-0.04, 0.15] | [-0.09, 0.22] | 0.05 | 0.08 | 0.22 | 17/22 |  |
| Unfamiliar | I − B | Tokens | 26.5k | 16.0k | -10.5k | [-11.2k, -9.7k] | [-12.0k, -9.0k] | 0.4k | 0.8k | 2.1k | 22/22 |  |
| Unfamiliar | I − B | Cost / ep | $0.00982 | $0.00901 | $-0.00082 | [$-0.00125, $-0.00034] | [$-0.00135, $-0.00038] | $0.00025 | $0.00023 | $0.00064 | 22/22 |  |
| Unfamiliar | I − H | Invalid calls / ep | 0.005 | 0.000 | -0.005 | [-0.015, 0.000] | [-0.015, 0.000] | 0.005 | 0.005 | 0.014 | 1/22 | 0/0, p = 1.000 |
| Unfamiliar | I − H | Turns | 2.58 | 2.66 | 0.09 | [0.00, 0.17] | [-0.02, 0.19] | 0.04 | 0.06 | 0.16 | 17/22 |  |
| Unfamiliar | I − H | Tokens | 15.0k | 16.0k | 1.0k | [0.4k, 1.6k] | [0.2k, 1.7k] | 0.3k | 0.4k | 1.1k | 22/22 |  |
| Unfamiliar | I − H | Cost / ep | $0.00889 | $0.00901 | $0.00011 | [$-0.00046, $0.00075] | [$-0.00065, $0.00082] | $0.00029 | $0.00038 | $0.00105 | 22/22 |  |
| Unfamiliar | PC − PB | Invalid calls / ep | 0.000 | 0.576 | 0.576 | [0.505, 0.641] | [0.379, 0.763] | 0.035 | 0.099 | 0.277 | 15/22 | 2/0, p = 0.500 |
| Unfamiliar | PC − PB | Turns | 2.53 | 3.17 | 0.64 | [0.52, 0.75] | [0.38, 0.87] | 0.06 | 0.13 | 0.35 | 20/22 |  |
| Unfamiliar | PC − PB | Tokens | 25.8k | 34.6k | 8.7k | [7.3k, 10.1k] | [5.9k, 11.4k] | 0.7k | 1.4k | 4.0k | 22/22 |  |
| Unfamiliar | PC − PB | Cost / ep | $0.00969 | $0.01377 | $0.00409 | [$0.00301, $0.00520] | [$0.00260, $0.00568] | $0.00058 | $0.00081 | $0.00226 | 22/22 |  |
| Unfamiliar | PH − PC | Invalid calls / ep | 0.576 | 0.000 | -0.576 | [-0.641, -0.510] | [-0.773, -0.389] | 0.035 | 0.099 | 0.277 | 15/22 | 0/2, p = 0.500 |
| Unfamiliar | PH − PC | Turns | 3.17 | 2.55 | -0.62 | [-0.72, -0.52] | [-0.81, -0.42] | 0.05 | 0.10 | 0.28 | 18/22 |  |
| Unfamiliar | PH − PC | Tokens | 34.6k | 30.5k | -4.1k | [-5.3k, -2.9k] | [-6.2k, -1.9k] | 0.6k | 1.1k | 3.2k | 22/22 |  |
| Unfamiliar | PH − PC | Cost / ep | $0.01377 | $0.01085 | $-0.00292 | [$-0.00410, $-0.00196] | [$-0.00410, $-0.00178] | $0.00046 | $0.00060 | $0.00167 | 22/22 |  |
| Unfamiliar | PI − PH | Invalid calls / ep | 0.000 | 0.000 | 0.000 | [0.000, 0.000] | [0.000, 0.000] | 0.000 | 0.000 | 0.000 | 0/22 | 0/0, p = 1.000 |
| Unfamiliar | PI − PH | Turns | 2.55 | 3.09 | 0.54 | [0.44, 0.66] | [0.43, 0.67] | 0.05 | 0.06 | 0.17 | 22/22 |  |
| Unfamiliar | PI − PH | Tokens | 30.5k | 37.6k | 7.1k | [6.0k, 8.6k] | [5.8k, 8.8k] | 0.7k | 0.8k | 2.2k | 22/22 |  |
| Unfamiliar | PI − PH | Cost / ep | $0.01085 | $0.01248 | $0.00163 | [$0.00090, $0.00233] | [$0.00081, $0.00258] | $0.00039 | $0.00047 | $0.00131 | 22/22 |  |
| Unfamiliar | PH − PB | Invalid calls / ep | 0.000 | 0.000 | 0.000 | [0.000, 0.000] | [0.000, 0.000] | 0.000 | 0.000 | 0.000 | 0/22 | 0/0, p = 1.000 |
| Unfamiliar | PH − PB | Turns | 2.53 | 2.55 | 0.02 | [-0.04, 0.10] | [-0.07, 0.11] | 0.03 | 0.04 | 0.12 | 17/22 |  |
| Unfamiliar | PH − PB | Tokens | 25.8k | 30.5k | 4.7k | [3.9k, 5.6k] | [3.6k, 5.8k] | 0.4k | 0.6k | 1.6k | 22/22 |  |
| Unfamiliar | PH − PB | Cost / ep | $0.00969 | $0.01085 | $0.00117 | [$0.00053, $0.00212] | [$0.00037, $0.00198] | $0.00036 | $0.00041 | $0.00115 | 22/22 |  |
| Unfamiliar | PI − PB | Invalid calls / ep | 0.000 | 0.000 | 0.000 | [0.000, 0.000] | [0.000, 0.000] | 0.000 | 0.000 | 0.000 | 0/22 | 0/0, p = 1.000 |
| Unfamiliar | PI − PB | Turns | 2.53 | 3.09 | 0.56 | [0.46, 0.69] | [0.43, 0.71] | 0.06 | 0.08 | 0.22 | 22/22 |  |
| Unfamiliar | PI − PB | Tokens | 25.8k | 37.6k | 11.8k | [10.5k, 13.4k] | [10.0k, 13.8k] | 0.7k | 1.0k | 2.8k | 22/22 |  |
| Unfamiliar | PI − PB | Cost / ep | $0.00969 | $0.01248 | $0.00279 | [$0.00204, $0.00389] | [$0.00156, $0.00447] | $0.00048 | $0.00076 | $0.00212 | 22/22 |  |
| Unfamiliar | PI − PC | Invalid calls / ep | 0.576 | 0.000 | -0.576 | [-0.646, -0.510] | [-0.758, -0.384] | 0.035 | 0.099 | 0.277 | 15/22 | 0/2, p = 0.500 |
| Unfamiliar | PI − PC | Turns | 3.17 | 3.09 | -0.08 | [-0.18, 0.07] | [-0.25, 0.11] | 0.06 | 0.09 | 0.25 | 22/22 |  |
| Unfamiliar | PI − PC | Tokens | 34.6k | 37.6k | 3.0k | [1.8k, 4.7k] | [1.3k, 5.0k] | 0.7k | 1.0k | 2.7k | 22/22 |  |
| Unfamiliar | PI − PC | Cost / ep | $0.01377 | $0.01248 | $-0.00129 | [$-0.00233, $-0.00039] | [$-0.00212, $-0.00034] | $0.00047 | $0.00047 | $0.00131 | 22/22 |  |

### D. Tasks, and invalid calls per episode by task

| Task | Category | Graded on | Prompt |
|---|---|---|---|
| lookup-order-email | lookup | final answer | What is the email address of the customer who placed order ord_50123? |
| lookup-available-stock | lookup | final answer | How many units of the Pour-Over Kettle are available to sell (on hand minus reserved) across all warehouses combined? |
| lookup-latest-order-total | lookup | final answer | What is the total, in cents, of the most recently placed order of customer cus_1025? |
| agg-late-q2 | aggregate | final answer | Of the orders placed between 2026-04-01 and 2026-07-01 (UTC, end exclusive) whose current status is delivered, how many were delivered after their promised delivery deadline? |
| agg-top-spender-h1 | aggregate | final answer | Which customer has the largest total over their orders placed in the first half of 2026 (before 2026-07-01 UTC), not counting cancelled orders? Treat EUR and USD as equal. Answer with the customer id. |
| agg-category-revenue-oct | aggregate | final answer | Which product category had the most revenue from orders placed in October 2026 (UTC)? Answer with the category name. |
| agg-overnight-march | aggregate | final answer | How many orders placed in March 2026 (UTC), whatever their status, were shipped with the overnight shipping method? |
| agg-vip-open-tickets | aggregate | final answer | How many open support tickets belong to customers tagged vip? |
| agg-best-stocked-outdoor | aggregate | final answer | Among outdoor products priced under $100, which one has the most units available (on hand minus reserved) in the ams warehouse? Answer with its SKU. |
| mut-partial-refund | mutate | final state | Order ord_50268 arrived with one of its Camp Stoves damaged. Refund exactly the price of that one unit, with reason damaged, and record which item and quantity the refund is for. |
| mut-ship-two-packages | mutate | final state | Ship order ord_50314 with FedEx two-day in two packages: one weighs 1.2 kg and measures 30 × 20 × 10 cm (length × width × height); the other weighs 800 g and measures 25 × 15 × 8 cm. |
| mut-discount-category | mutate | final state | Create the discount code OUTDOOR15: 15% off everything in the outdoor category, expiring at 2026-12-31T23:59:59Z, limited to 500 redemptions. |
| mut-discount-skus | mutate | final state | Create the discount code BOOKS5 for $5 off the books Bread Science and The Long Trail only, expiring at 2027-01-31T23:59:59Z. |
| mut-customer-moved | mutate | final state | Customer cus_1012 has moved to 12 Rue Neuve, 69002 Lyon, France. Update their address, and tag them moved while keeping their existing tags. |
| mut-restock-headlamps | mutate | final state | We received a delivery of Headlamps: add 25 units to the nyc warehouse and 10 units to the sfo warehouse. |
| mut-cancel-with-reason | mutate | final state | The customer asked us to cancel order ord_50110. Cancel it, giving the reason customer request. |
| wf-refund-late-q3 | workflow | final state | For every order placed in Q3 2026 (2026-07-01 to 2026-10-01 UTC, end exclusive) by a pro or enterprise customer that is currently delivered and was delivered after its promised deadline, refund the order in full with reason late. Don't touch any other order. |
| wf-cancel-stale-pending | workflow | final state | Cancel every order that is still pending and was placed before 2026-06-01T00:00:00Z, giving the reason stale. |
| wf-churn-tickets | workflow | final state | For every customer tagged churn-risk who has at least one refunded order, open a high priority ticket with the subject "Retention check-in" (exactly), a short body of your choice, and all of that customer's refunded orders as related orders. |
| wf-ship-customer-paid | workflow | final state | Ship every paid order of customer cus_1034 with UPS ground, each as a single package of 1 kg measuring 30 × 20 × 15 cm (length × width × height). |
| wf-upgrade-big-spenders | workflow | final state | Upgrade to the pro tier every free-tier customer whose orders, excluding cancelled ones, add up to at least $3,000 in total over all time. Treat EUR and USD as equal. |
| wf-restock-low-home | workflow | final state | For every home-category product with fewer than 15 units available (on hand minus reserved) in the ams warehouse, restock 20 units there. |

**Conventional API** (9 episodes per cell)

| Task | A | B | C | D | E | F | H | I | PB | PC | PH | PI |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| lookup-order-email | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| lookup-latest-order-total | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 0.78 | 0 | 0 |
| lookup-available-stock | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| agg-late-q2 | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| agg-category-revenue-oct | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| agg-top-spender-h1 | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| agg-vip-open-tickets | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| agg-overnight-march | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| agg-best-stocked-outdoor | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| mut-restock-headlamps | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| mut-cancel-with-reason | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| wf-cancel-stale-pending | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0.11 | 0.89 | 0 | 0 |
| wf-refund-late-q3 | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| wf-churn-tickets | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0.22 | 1.00 | 0 | 0 |
| wf-restock-low-home | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| wf-upgrade-big-spenders | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| mut-ship-two-packages | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| mut-partial-refund | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| mut-discount-category | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| mut-discount-skus | 0 | 0 | 0.22 | 0.11 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| mut-customer-moved | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| wf-ship-customer-paid | 0 | 0 | 0.89 | 0.89 | 0 | 1.00 | 0 | 0 | 0 | 1.56 | 0 | 0 |

**Unfamiliar API** (9 episodes per cell)

| Task | A | B | C | D | E | F | H | I | PB | PC | PH | PI |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| lookup-order-email | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| lookup-latest-order-total | 0 | 0 | 1.00 | 0.78 | 0 | 0.67 | 0 | 0 | 0 | 0.89 | 0 | 0 |
| lookup-available-stock | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| agg-category-revenue-oct | 0 | 0 | 0 | 0.22 | 0 | 0.33 | 0 | 0 | 0 | 0.33 | 0 | 0 |
| agg-top-spender-h1 | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| agg-late-q2 | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| agg-overnight-march | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| agg-vip-open-tickets | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| agg-best-stocked-outdoor | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| mut-partial-refund | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| mut-ship-two-packages | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| mut-discount-category | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| mut-discount-skus | 0 | 0 | 0.22 | 0 | 0 | 0 | 0 | 0 | 0 | 0.33 | 0 | 0 |
| mut-customer-moved | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| mut-restock-headlamps | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0.11 | 0 | 0 |
| mut-cancel-with-reason | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| wf-cancel-stale-pending | 0 | 0 | 1.00 | 1.00 | 0 | 0.89 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| wf-refund-late-q3 | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| wf-ship-customer-paid | 0 | 0 | 0.78 | 0.78 | 0 | 0.78 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| wf-churn-tickets | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0.11 | 0 | 0 | 1.00 | 0 | 0 |
| wf-upgrade-big-spenders | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 1.00 | 0 | 0 |
| wf-restock-low-home | 0 | 0 | 1.00 | 1.00 | 0 | 1.00 | 0 | 0 | 0 | 1.00 | 0 | 0 |

### E. Invalid calls by cause (counts over 198 episodes)

| API | Setup | number out of range | unknown argument | wrong type |
|---|---|---:|---:|---:|
| Conventional | A | 0 | 0 | 0 |
| Conventional | B | 0 | 0 | 0 |
| Conventional | C | 109 | 0 | 0 |
| Conventional | D | 108 | 0 | 0 |
| Conventional | E | 0 | 0 | 0 |
| Conventional | F | 108 | 0 | 0 |
| Conventional | H | 0 | 0 | 0 |
| Conventional | I | 0 | 0 | 0 |
| Conventional | PB | 0 | 0 | 3 |
| Conventional | PC | 105 | 5 | 0 |
| Conventional | PH | 0 | 0 | 0 |
| Conventional | PI | 0 | 0 | 0 |
| Unfamiliar | A | 0 | 0 | 0 |
| Unfamiliar | B | 0 | 0 | 0 |
| Unfamiliar | C | 108 | 0 | 0 |
| Unfamiliar | D | 106 | 0 | 0 |
| Unfamiliar | E | 0 | 0 | 0 |
| Unfamiliar | F | 105 | 0 | 0 |
| Unfamiliar | H | 0 | 0 | 1 |
| Unfamiliar | I | 0 | 0 | 0 |
| Unfamiliar | PB | 0 | 0 | 0 |
| Unfamiliar | PC | 114 | 0 | 0 |
| Unfamiliar | PH | 0 | 0 | 0 |
| Unfamiliar | PI | 0 | 0 | 0 |

### F. Every failed episode

| API | Model | Setup | Task | Run | Stop | What was wrong |
|---|---|---|---|---|---|---|
| Conventional | Sonnet 5.5 | A | wf-refund-late-q3 | 3 | answered | final state differs in: orders, refunds |
| Unfamiliar | Sonnet 5.5 | B | wf-refund-late-q3 | 1 | answered | final state differs in: orders, refunds |
| Unfamiliar | Sonnet 5.5 | F | wf-refund-late-q3 | 1 | answered | final state differs in: orders, refunds |
| Unfamiliar | Sonnet 5.5 | F | wf-refund-late-q3 | 3 | answered | final state differs in: orders, refunds |
| Unfamiliar | Sonnet 5.5 | PC | wf-refund-late-q3 | 2 | answered | final state differs in: orders, refunds |
| Unfamiliar | Sonnet 5.5 | PC | wf-refund-late-q3 | 3 | answered | final state differs in: orders, refunds |

### G. What the gates sent back

Errors returned by the gate, by setup and error code, both APIs together. Setups D, E, F and I use tsc; PI uses mypy; F, I and PI also reject escape hatches.

| Setup | Error | Count |
|---|---|---:|
| I | escape: the type `any` | 75 |
| I | TS2304 | 2 |
| I | TS18046 | 2 |
| I | TS7034 | 1 |
| I | TS7005 | 1 |
| F | escape: the type `any` | 96 |
| F | TS2304 | 6 |
| F | TS7006 | 6 |
| F | TS7034 | 3 |
| F | TS7005 | 3 |
| F | TS18046 | 2 |
| F | TS1232 | 1 |
| F | TS2834 | 1 |
| D | TS7053 | 22 |
| D | TS2571 | 8 |
| D | TS18046 | 7 |
| D | TS2322 | 4 |
| D | TS7006 | 2 |
| D | TS2834 | 1 |
| D | TS7034 | 1 |
| D | TS7005 | 1 |
| E | TS7053 | 10 |
| E | TS18046 | 4 |
| E | TS2322 | 4 |
| E | TS2304 | 2 |
| E | TS2345 | 1 |
| E | TS2783 | 1 |
| PI | no-untyped-def | 172 |
| PI | arg-type | 116 |
| PI | var-annotated | 28 |
| PI | union-attr | 24 |
| PI | name-defined | 12 |
| PI | assignment | 10 |
| PI | escape: `# type: ignore` | 4 |
| PI | typeddict-item | 3 |
| PI | other | 1 |

### H. Error-injection study, by mistake family

**Conventional API**: 249 mutants (235 type-level, 14 controls); 233 type-level mutants changed the outcome; 233 caught before running; partial writes 6 unchecked, 0 checked; false alarms 1.

| Mistake | Mutants | Changed the outcome | Unchecked: rejected | crashed | silent | latent | no effect | Checked: caught | rejected | crashed | silent | latent | no effect |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Hallucinated tool name | 46 | 46 | 0 | 46 | 0 | 0 | 0 | 46 | 0 | 0 | 0 | 0 | 0 |
| Argument key in the wrong case | 49 | 48 | 48 | 0 | 0 | 0 | 1 | 49 | 0 | 0 | 0 | 0 | 0 |
| Misread result field | 63 | 63 | 13 | 31 | 11 | 8 | 0 | 63 | 0 | 0 | 0 | 0 | 0 |
| Number sent as a string | 47 | 47 | 35 | 12 | 0 | 0 | 0 | 47 | 0 | 0 | 0 | 0 | 0 |
| Enum value in the wrong case | 30 | 29 | 29 | 0 | 0 | 0 | 1 | 29 | 0 | 0 | 0 | 0 | 1 |
| Control: wrong date | 10 | 8 | 0 | 1 | 7 | 0 | 2 | 0 | 0 | 1 | 7 | 0 | 2 |
| Control: wrong amount or sign | 4 | 4 | 0 | 1 | 3 | 0 | 0 | 0 | 0 | 1 | 3 | 0 | 0 |

False alarms: agg-category-revenue-oct (revenueCents: → revenue_cents:).

**Unfamiliar API**: 283 mutants (268 type-level, 15 controls); 267 type-level mutants changed the outcome; 257 caught before running; partial writes 7 unchecked, 0 checked; false alarms 0.

| Mistake | Mutants | Changed the outcome | Unchecked: rejected | crashed | silent | latent | no effect | Checked: caught | rejected | crashed | silent | latent | no effect |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Hallucinated tool name | 46 | 46 | 0 | 46 | 0 | 0 | 0 | 46 | 0 | 0 | 0 | 0 | 0 |
| Argument key in the wrong case | 72 | 72 | 65 | 0 | 0 | 7 | 0 | 63 | 2 | 0 | 0 | 7 | 0 |
| Misread result field | 68 | 68 | 11 | 34 | 15 | 8 | 0 | 68 | 0 | 0 | 0 | 0 | 0 |
| Number sent as a string | 47 | 47 | 35 | 12 | 0 | 0 | 0 | 47 | 0 | 0 | 0 | 0 | 0 |
| Money object used as a number | 5 | 5 | 2 | 0 | 3 | 0 | 0 | 4 | 0 | 0 | 1 | 0 | 0 |
| Enum value in the wrong case | 30 | 29 | 29 | 0 | 0 | 0 | 1 | 29 | 0 | 0 | 0 | 0 | 1 |
| Control: wrong date | 10 | 8 | 0 | 1 | 7 | 0 | 2 | 0 | 0 | 1 | 7 | 0 | 2 |
| Control: wrong amount or sign | 5 | 5 | 0 | 1 | 4 | 0 | 0 | 0 | 0 | 1 | 4 | 0 | 0 |

Missed by the checker: lookup-latest-order-total (page_token: → pageToken:; latent); lookup-latest-order-total (.total.amount → .total; silent_wrong); agg-late-q2 (page_token: → pageToken:; latent); agg-top-spender-h1 (page_token: → pageToken:; rejected_by_server); agg-overnight-march (page_token: → pageToken:; latent); agg-vip-open-tickets (page_token: → pageToken:; latent); wf-refund-late-q3 (page_token: → pageToken:; latent); wf-cancel-stale-pending (page_token: → pageToken:; latent); wf-upgrade-big-spenders (page_token: → pageToken:; rejected_by_server); wf-upgrade-big-spenders (page_token: → pageToken: (occurrence 2); latent).

### I. Withdrawn runs

Records in results/runs-prompt-bug.jsonl, kept for transparency. In all but the first conventional-API run of C and D, the prompt showed `[object Object]` in place of the declarations. None of these numbers are used in the report's findings.

| API | Setup | Episodes | Passed | Invalid calls / ep | Cost / ep |
|---|---|---:|---:|---:|---:|
| Conventional | C | 198 | 194/198 | 1.48 | $0.0113 |
| Conventional | D | 198 | 197/198 | 0.86 | $0.0118 |
| Conventional | E | 198 | 198/198 | 0.00 | $0.0101 |
| Conventional | F | 198 | 192/198 | 0.25 | $0.0136 |
| Conventional | G | 198 | 198/198 | 0.53 | $0.0120 |
| Unfamiliar | C | 198 | 197/198 | 3.85 | $0.0173 |
| Unfamiliar | D | 198 | 198/198 | 1.54 | $0.0168 |
| Unfamiliar | E | 198 | 198/198 | 0.00 | $0.0105 |
| Unfamiliar | F | 198 | 198/198 | 0.51 | $0.0180 |
| Unfamiliar | G | 198 | 198/198 | 0.56 | $0.0134 |
