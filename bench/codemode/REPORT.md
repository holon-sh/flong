# Do typed clients help AI agents use MCP tools?

**What we measured, what it means for flong, and what changed because of it**

holon-sh/flong · December 2026 · 5,544 agent runs and 532 planted mistakes · code, data and transcripts in [`bench/codemode`](.)

---

## In one minute

We asked whether AI agents that call MCP tools by writing code do better with a typed client, like the ones flong generates, than without one.

1. **On these tasks, types didn't decide whether the agent succeeded.** Claude Haiku, Sonnet and Opus 5.5 finished 196–198 of 198 runs in every setup. The tasks turned out too easy to show a difference in success.
2. **One fact the old clients left out did change how much work the agents did.** The client's types said `limit?: number` but not that the server rejects anything above 50. In about half of all runs, the agent asked for 100, got an error, and had to try again.
3. **Copying the schema's descriptions and limits into the client as comments fixed it.** Invalid calls dropped to zero and each run cost 16–26% less, in TypeScript and in Python. This change is now [flong PR #41](https://github.com/holon-sh/flong/pull/41).
4. **Type-checking the agent's program before running it bought nothing measurable.** It caught almost nothing, because the models rarely made type mistakes once they could see the types. In Python, `mypy --strict` made runs 15–27% more expensive.
5. **Type checking is still good insurance.** When we planted realistic mistakes in correct programs, the checker caught 490 of the 500 that mattered before anything ran. Without it, 52 of them gave wrong answers with no error at all.
6. **Writing code against a client ("code mode") cost less than half as much as calling tools one at a time.**
7. **An agent's cost is mostly its turns.** One extra round trip costs a third to a half of a typical run. After the fix, most of the remaining extra turns are the agent looking at records before changing them. Better types won't remove those.
8. **A smaller Python client cut Python runs' cost by 8.7%.** This was a follow-up experiment: a stub file with the types and documentation but no code, like TypeScript's `.d.mts`. It is now [flong PR #42](https://github.com/holon-sh/flong/pull/42).

What this benchmark can't show yet is whether types help agents *succeed* at harder tasks. Section 6 says what it would take to find out.

---

## 1. Background

### MCP, tool calling and code mode

The Model Context Protocol (MCP) is how AI applications connect to tools. A server lists its tools, each with a name, a description and a JSON Schema for its arguments (and sometimes for its result).

There are two ways an agent can use those tools.

- **Tool calling.** The model asks for one tool call, sees the result, then asks for the next. Every call is a round trip through the model.
- **Code mode.** The model writes a short program against a client library, and the program makes the calls. Loops, filters and joins happen in code, so intermediate results don't have to pass through the model. Cloudflare and Anthropic have both argued for this [2, 3]. Research on code as an action format found it more reliable than one call at a time [1].

### What flong adds

flong generates that client library from a server's tool list, in TypeScript, Python and Go. A wrong tool name or argument becomes a type error. For an `orders_list` tool, the TypeScript declaration looks like this:

```ts
export interface Inputs {
  "orders_list": { "cursor"?: string; "limit"?: number; "status"?: ("pending" | "paid" | "shipped"); };
}
```

Types could help an agent in two ways:

- **As documentation.** The model reads the types instead of raw JSON Schemas.
- **As a gate.** The program is type-checked before it runs, and any errors go back to the model instead of reaching the server.

### Words used in this report

| Term | Meaning |
|---|---|
| **Run** (or episode) | One model attempting one task once, from a fresh copy of the data |
| **Turn** | One model response. In code mode, a turn usually sends one program |
| **Invalid call** | A tool call whose arguments the tool's schema rules out, such as `limit: 100` when the maximum is 50 |
| **Cost** | What the run's tokens cost at published prices |
| **Setup** | One combination of language, how the API is shown to the model, and whether programs are checked first |

---

## 2. How we tested

### The test server

We built a small online-shop MCP server with 15 tools, covering customers, orders, products, stock, refunds, shipments, tickets and discounts. Its schemas use features real servers use:

- nested objects;
- enums;
- a "one of these shapes" argument;
- string patterns and formats;
- **pagination with a page-size limit of 50**;
- result schemas.

The server checks every argument strictly and logs every call.

We published it twice:

- **A conventional API**, with clear names and descriptions.
- **An unfamiliar API**, which does the same things under unusual names and shapes: snake_case, money as `{amount, currency}` objects, renamed concepts, and one-line descriptions.

The second version tests whether types help when the model can't lean on what it has seen before.

### The tasks

There are 22 tasks in four groups:

- **Lookups:** one or two calls, such as "what's the email of the customer who placed this order?"
- **Aggregations:** reading many pages, such as "how many orders were delivered late in Q2?"
- **Single writes** with nested arguments, such as "ship this order in two packages with these weights."
- **Workflows:** conditional writes over many records, such as "refund every late Q3 order from paying customers."

Grading is automatic. An answer task passes if the final answer matches. A write task passes if the shop's data ends up exactly as a reference solution leaves it, and nothing else changed.

We wrote a correct reference solution for every task, in both languages and for both APIs: 88 in all. We checked that each one passes every grader and every gate. Appendix D lists every task.

### The setups

| | Setup | What the model sees | Program checked first? |
|---|---|---|---|
| **Baselines** | A | Each tool as a native tool call (no code) | – |
| | B (TypeScript), PB (Python) | The raw JSON Schemas | No |
| **flong, before this work** | C (TypeScript), PC (Python) | flong's types, with no descriptions or limits | No |
| | D | As C | `tsc --strict` |
| | E | As D, plus the raw JSON Schemas | `tsc --strict` |
| | F | As D | `tsc --strict`, and no `any` or other escape hatches |
| **flong with documentation** (PR #41) | H (TypeScript), PH (Python) | flong's types with descriptions and limits as comments | No |
| | I | As H | As F |
| | PI | As PH | `mypy --strict`, and no `Any`, `cast` or `# type: ignore` |

Most comparisons are pairs of setups that differ in one thing:

- C → H and PC → PH: does documentation help?
- C → D: does a type check help?
- B → H: types against JSON Schemas as the description.

### Models and runs

- **Models:** Claude Haiku 5.5, Sonnet 5.5 and Opus 5.5, at medium effort, with prompt caching.
- **Runs:** every model ran every task three times in every setup, on both APIs. That's 198 runs per setup per API, and 4,752 in all, for $54.90.
- **Round 1:** the follow-up experiment in §3.8 added 792 runs for $7.53.

### How to read the numbers

We compare setups on the same model, task and attempt, so differences come from the setup rather than from luck in which tasks were drawn.

A range in brackets, such as −22% [−32%, −12%], is a 95% range. The true effect is very likely inside it. If the range doesn't include zero, the difference is real.

We compute these ranges by resampling whole tasks. Runs of the same task tend to go the same way, and treating them as independent would make the ranges look about three times narrower than they should be [8].

With 22 tasks, the smallest change in cost this benchmark can reliably detect is about 9–17%, depending on how evenly a change affects the tasks.

---

## 3. What we found

### 3.1 Every setup finishes almost every task

Every setup passed 196–198 of its 198 runs.

All six failures in 4,752 runs were the same slip: Sonnet, on the "refund every late Q3 order" task, also refunded one order that arrived on time. It happened in four different setups, so it isn't caused by any of them.

These tasks are within reach of all three models, however the API is described. So success can't tell the setups apart here. Everything below compares how much work and money each setup took to get there.

### 3.2 One missing fact caused all the wasted calls

<picture><source media="(prefers-color-scheme: dark)" srcset="report/figures/fig1-invalid-calls-dark.svg"><img src="report/figures/fig1-invalid-calls.svg" alt="Bar chart of invalid calls per run for each of twelve setups on two APIs: about 0.55 for setups C, D, F and PC, and zero or near zero for all others." width="720"></picture>

*Figure 1. Invalid calls per run, by setup. Lines show the 95% range.*

With flong's clients from before this work (C, D, F, PC), agents made about 0.55 invalid calls per run, on both APIs and in both languages.

They were nearly all the same mistake: asking for a page bigger than the maximum of 50. It happened once in roughly every other run, only on the 13–15 tasks that read more than one page, and the pattern was always the same:

```ts
// Sonnet 5.5, setup C, "count open tickets from VIP customers"
const r = await shop.customers_search({ tag: "vip", limit: 100, cursor: c });
// → error: arguments/limit must be <= 50
const r = await shop.customers_search({ tag: "vip", limit: 50, cursor: c });   // the next program
```

The type said `limit?: number`, and no TypeScript or Python type can say "at most 50". Setups that showed the raw JSON Schemas (B, PB, E), which do state the limit, made no such calls.

Everything else the types carried, the models got right: argument names, types and enum values, on both APIs. Even with the unfamiliar names and money objects, they made no naming or shape mistakes, apart from 5 unknown-argument calls in one Python setup (PC). **Types worked as documentation. The one fact they couldn't hold was the one that cost turns.**

<picture><source media="(prefers-color-scheme: dark)" srcset="report/figures/fig3-per-task-dark.svg"><img src="report/figures/fig3-per-task.svg" alt="Heatmap of invalid calls per run by task and setup, showing about one invalid call per run in the paginated tasks for setups C, D and PC, and none for the JSON Schema and documented setups." width="760"></picture>

*Figure 3. Invalid calls per run, by task. They appear only in the tasks that read several pages.*

### 3.3 Putting the documentation into the client fixed it

The documented clients (H, I, PH, PI) add each tool's description, plus a line for every argument with a description or a limit the type can't show:

```ts
/**
 * List orders, oldest first, filtered by customer, status and placement time.
 *
 * Arguments:
 * - limit: Page size, default 20, at most 50. (maximum 50, minimum 1)
 */
"orders_list": { ... };
```

With them, invalid calls went to zero, each paginated task saved a round trip, and runs got cheaper:

| Change | API | Invalid calls per run | Turns per run | Cost per run |
|---|---|---|---|---|
| TypeScript (C → H) | conventional | 0.55 → 0.00 | 3.03 → 2.42 | −22% [−32%, −12%] |
| | unfamiliar | 0.55 → 0.01 | 3.10 → 2.58 | −16% [−27%, −5%] |
| TypeScript, checked (F → I) | conventional | 0.55 → 0.00 | 3.11 → 2.46 | −21% [−32%, −10%] |
| | unfamiliar | 0.53 → 0.00 | 3.27 → 2.66 | −26% [−37%, −14%] |
| Python (PC → PH) | conventional | 0.56 → 0.00 | 2.98 → 2.35 | −25% [−38%, −14%] |
| | unfamiliar | 0.58 → 0.00 | 3.17 → 2.55 | −21% [−30%, −13%] |

*Table 1. The documentation change. Each row compares 198 matched runs.*

<picture><source media="(prefers-color-scheme: dark)" srcset="report/figures/fig4-paired-effects-dark.svg"><img src="report/figures/fig4-paired-effects.svg" alt="Forest plot of paired changes in invalid calls and in cost for eight comparisons on two APIs, with 95% ranges; the documentation comparisons cut invalid calls by about 0.55 and cost by 16 to 26 percent, the type-check gates change neither invalid calls nor, except mypy, cost." width="780"></picture>

*Figure 4. How much each change moved invalid calls (left) and cost (right).*

**The saving comes from turns, not from shorter text.** Every turn sends the whole conversation back to the model, so one avoided round trip saves far more than trimming the description.

### 3.4 Code mode is cheaper, and flong's TypeScript types are the cheapest description

<picture><source media="(prefers-color-scheme: dark)" srcset="report/figures/fig2-cost-vs-invalid-dark.svg"><img src="report/figures/fig2-cost-vs-invalid.svg" alt="Scatter plot of cost per run against invalid calls per run for twelve setups on two APIs; setup H has the lowest cost with no invalid calls, setup A the highest cost." width="780"></picture>

*Figure 2. Cost per run against invalid calls per run, for each setup.*

**Tool calling against code mode.** Calling tools one at a time (A) cost $0.023 per run, 2.2–2.8 times as much as code mode with a full API description (B, H, PB, PH). It also took about one more turn.

**TypeScript.** flong's documented TypeScript client (H) described the API as well as the raw JSON Schemas (B): it got the same number of invalid calls and turns. It did so in 38–43% fewer tokens, which made runs 9–10% cheaper. It was the cheapest setup we measured.

**Python.** The generated module was larger than the JSON Schemas it replaced, so PH cost 4–12% more than PB. §3.8 fixes that.

### 3.5 Type-checking the program first: little gain, some cost

- **`tsc --strict` before running (C → D)** changed no outcome. Invalid calls and turns stayed the same, and cost went up 3–8%. Once models could see the types, they made almost no type errors to catch, and the one systematic mistake (§3.2) is invisible to a type checker.
- **Models reach for escape hatches.** Even with full types in view, agents wrote `any` or `as unknown as` in about a third of runs under the TypeScript check. Banning them (F, I) made the agents write typed code instead, with no effect on success or invalid calls.
- **`mypy --strict` in Python (PH → PI)** added 0.5–0.6 turns per run and 15–27% to cost, for no gain: PH already had zero invalid calls. Most of the 370 errors mypy sent back were strictness rules rather than real bugs. The most common, 172 of them, was a helper function written without type annotations (Appendix G).

### 3.6 What a type checker catches when mistakes do happen

The models rarely made type mistakes, so the runs can't show what a checker does about them. To find out, we took each task's correct program and planted one realistic mistake at a time, such as:

- a misspelled field;
- reading `o.total` when the field is `o.totalCents`;
- reading the wrong cursor field.

We ran each altered program both without a check (as in C) and with one (as in D). No model is involved in this part.

| Of the 500 planted mistakes that changed the result | Without a check | With a check |
|---|---:|---:|
| Rejected by the server | 267 | – |
| Program crashed | 181 | – |
| **Wrong answer, no error** | 29 | – |
| **Wrong only once results run past the first page** | 23 | – |
| Left some writes done before failing | 13 | 0 |
| Caught before anything ran | – | 490 |
| Missed | – | 10 |

*Table 2. Planted mistakes, both APIs. Appendix H has every kind of mistake.*

<picture><source media="(prefers-color-scheme: dark)" srcset="report/figures/fig5-injected-mistakes-dark.svg"><img src="report/figures/fig5-injected-mistakes.svg" alt="Stacked bars for each kind of planted mistake, without and with a check; with a check almost all are caught before running, without one they split between server rejections, crashes and silent or latent errors; the two control families are silently wrong either way." width="760"></picture>

*Figure 5. Where planted mistakes surface.*

**The checker's real value is in the silent cases.** Reading a field that doesn't exist gives `undefined`. That turns into `NaN` in a sum, or an empty list in a filter, and nothing raises an error.

**What it missed.** All 10 misses were on the unfamiliar API.
- Nine were misspelled keys inside `...(token ? { pageToken: token } : {})`, a common pagination idiom where TypeScript doesn't check for unknown keys.
- The tenth was returning a money object where its amount was meant.

**One false alarm.** It refused one correct program.

**What it can't catch.** As expected, it caught none of 29 control mistakes that are about meaning rather than types, such as a wrong date range or a flipped sign.

So type checking is insurance against a risk these models rarely took. Its value should grow with weaker models, bigger and less familiar APIs, and longer programs, none of which this benchmark has.

### 3.7 Where an agent's money goes

To see what flong could still improve, we labelled every turn of every code-mode run:

- **The necessary turns:** the first program and the final answer. A perfect run needs only these two.
- **Recovery turns:** a turn after a program failed.
- **Exploration turns:** a turn after a program that succeeded and wrote nothing.

<picture><source media="(prefers-color-scheme: dark)" srcset="report/figures/fig6-cost-parts-dark.svg"><img src="report/figures/fig6-cost-parts.svg" alt="Stacked bars of cost per run for setups B, C, H, PC and PH on two APIs, split into the necessary turns, recovery turns and exploration turns; recovery is about a quarter of the cost for C and PC and absent for the documented setups; exploration is 14 to 31 percent everywhere." width="780"></picture>

*Figure 6. What each run's cost is spent on (computed by `src/turns.mts`).*

- **Turns are what cost money.** One extra turn costs $0.00027 with Haiku, $0.0035 with Sonnet and $0.010 with Opus: 32–58% of a typical run for that model. About half of each run's cost is the model's own output, roughly half of which is its thinking. Reading the API description is 12–32%.
- **Recovery was what the documentation fixed.** Recovery turns were 21–24% of cost with the old clients and are now under 1%.
- **What's left is exploration, and better types won't remove it.** It's 14–31% of cost. In 63–82% of these turns, the model looked at the records it was about to change, then changed them in a second program. This happened at the same rate whether the model saw JSON Schemas, the old types or the documented ones. It's caution, not confusion about the API.
- **Results are small in code mode.** Programs send back 0.5–1k characters per run, against about 7k for tool calling. Shaping results has nothing to win here.

So, on this benchmark, flong has removed the turns it could remove. The one cost left that the client controls is the size of the API description, and that matters mainly for Python.

### 3.8 Follow-up: a smaller Python client cut cost by 8.7%

The Python module shown to the model was 2.4 times the size of the TypeScript declarations. It included the client's code and long spellings like `_typing.Union[_typing.Literal["a"], _typing.Literal["b"]]`.

flong now also writes an `__init__.pyi` stub: the types, signatures and documentation without the code, spelled compactly. That made the Python prompt 30% shorter. We tested it as round 1 of a careful improvement loop ([HILLCLIMB.md](HILLCLIMB.md)). We wrote down the prediction and four pass/fail checks before running, then ran 396 matched pairs of runs. One arm showed the module (PH), the other the stub (PS).

| Check, fixed before the run | Predicted | Measured | |
|---|---|---|---|
| The description the model reads each turn shrinks | −20% to −32% | −29% | pass |
| Cost per turn falls | −6% to −10% | −9.1% [−12.7%, −5.4%] | pass |
| Turns don't go up | no change | +0.01 per run | pass |
| Success and invalid calls hold | no change | 395 = 395 passed, no invalid calls | pass |

**Cost per run fell 8.7% [−12.4%, −4.8%].** One thing we didn't predict: runs took 3.9% longer in wall time, with a range that only just excludes zero. Nothing in the change explains it, so it's recorded to watch. The details are in [hillclimb/r1/result.md](hillclimb/r1/result.md). The stub is [PR #42](https://github.com/holon-sh/flong/pull/42).

### 3.9 What real MCP servers look like

To check whether the shop is representative, we started 52 public MCP servers locally and analysed their tool lists ([census/](census/), per-server table in [census/summary.md](census/summary.md)). They include GitHub, Notion, Playwright, Atlassian, Azure and AWS Labs' servers: 1,516 tools in all.

| Question | What we found | What it means for flong |
|---|---|---|
| Do tools describe their results? | Only 15 of 52 servers declare structured result types; most return plain text | More precise result types would help only a minority of servers |
| Do arguments have limits types can't express? | 18% of tools state one in the schema, and many more state limits only in prose, like Twilio's "the maximum is 1000" | flong's comments already carry both, because they copy the descriptions |
| Is pagination done one way? | No: at least 12 different conventions, and only 12 of 122 paged tools say where the next page is | A generic "fetch all pages" helper can't be generated reliably |
| How big are tool lists? | The median server has 9 tools and about 5k tokens. 13 servers exceed 10k tokens, and Azure reaches 160k. Descriptions are 54.5% of the text | For large servers, the descriptions are the cost, and types don't shrink them |
| Does flong handle them? | 51 of 52 generate and type-check cleanly in TypeScript and Python | flong refuses GitLab, whose tools omit `"type": "object"`; one bad tool blocks the whole server. A fix is queued separately |

On real servers, the Python stub is 54% of the module's size, a bigger saving than on the shop.

---

## 4. What changed in flong

| Change | Why | Where |
|---|---|---|
| Generated clients carry each tool's description, and every argument's description and limits, as comments (TypeScript, Python, Go) | Removed every invalid call and cut cost 16–26% (§3.3) | [PR #41](https://github.com/holon-sh/flong/pull/41) |
| Python clients come with an `__init__.pyi` stub. Both Python files spell types compactly | Cut Python cost 8.7% (§3.8) | [PR #42](https://github.com/holon-sh/flong/pull/42), stacked on #41 |
| Dropped the client-side argument check that an earlier version added | It refused 1 call in 1,584 runs, and the server would have rejected that call anyway. It added a runtime dependency in both languages, and it could refuse calls a server would accept when the server's schema is sloppy | Not in #41 |

The argument check validated arguments against the schema inside the client, before calling. Its one possible benefit is protecting against servers that don't check their own arguments, and nothing measured so far shows that matters. If an experiment ever does, it can come back as an option.

---

## 5. What we did right, and where to be careful

| Practice | Status |
|---|---|
| Fresh data for every run | Yes |
| Grading checked against reference solutions | Yes: 88 solutions pass every grader and gate. A do-nothing agent fails every task |
| Write tasks graded on the whole final state | Yes, so changing anything extra fails the task |
| Paired comparisons, with ranges that respect task clustering | Yes |
| Programs isolated from the grader | **No.** Programs ran with the harness's permissions. We scanned all 7,743 programs and none tried to read files, the environment or the network |
| Baselines | A do-nothing agent, and plain tool calling (A) |
| All data, code and transcripts published | Yes |

**Two harness bugs were found and fixed during the work.**

1. **The grader compared objects by key order**, so it failed some correct answers. All 216 affected runs were rerun.
2. **Setups C–G showed `[object Object]` instead of flong's types** after the harness was extended to a second API. Conclusions an earlier draft drew from those runs were withdrawn, the setups were rerun, and the self-test now checks every prompt. The runs that weren't affected match the rerun exactly. Appendix I lists the withdrawn runs ($26.73).

---

## 6. What this can't tell us yet, and what's next

**Limits of this benchmark:**

- **It's at ceiling.** The question users care about most, whether types help agents succeed, can't be answered when every setup succeeds. The best model in MCPMark, a harder MCP benchmark, solves about half its tasks [6]. Ours are too easy.
- **One fact carries the main result.** The documentation effect rests on a single limit in 13–15 tasks. The survey (§3.9) shows real schemas carry many such facts, often in prose, but we haven't measured agents tripping on them.
- **The documentation fix was designed and tested on the same tasks.** It should be confirmed on servers and tasks it wasn't designed on [9].
- **It covers one server, one model family, one effort setting and one harness.** Prompt wording wasn't varied either.

**Next steps.** These are planned in [HILLCLIMB.md](HILLCLIMB.md), with a budget of $150 and no Opus runs:

1. **A harder benchmark,** where Sonnet succeeds 40–80% of the time:
   - longer shop workflows;
   - a server with about 100 tools, replaying a real tool list;
   - held-out tasks from MCPMark's PostgreSQL and Filesystem suites, never used for tuning.
2. **One change per round,** each with its prediction and pass/fail checks written down first, as in round 1. Every attempt goes in the log, including failures.
3. **Candidates, in order:**
   - showing large servers an index of their tools, with details loaded on demand (descriptions are most of a large server's cost);
   - clearer error messages;
   - distinct types for ids.

   Generic pagination helpers are dropped (§3.9).

---

## 7. Reproducing

```sh
cd bench/codemode && npm install && uv sync --project ../../tooling
npm run generate          # FLONG_BEFORE / FLONG_DOCS rebuild generated/ and generated-docs/
npm run selftest
node src/mutate.mts && node src/mutate.mts --hard
M=claude-haiku-5-5,claude-sonnet-5-5,claude-opus-5-5
ANTHROPIC_API_KEY=... node src/run.mts --models $M --setups A,B,C,D,E,F,H,I,PB,PC,PH,PI --reps 3
ANTHROPIC_API_KEY=... node src/run.mts --suite hard --models $M --setups A,B,C,D,E,F,H,I,PB,PC,PH,PI --reps 3
node src/analyze.mts && node src/report-tables.mts && node src/turns.mts
uv run --with matplotlib --with numpy python src/figures.py
# Round 1: --setups PH,PS --out results/hillclimb/r1/runs.jsonl, then src/compare.mts
```

| | |
|---|---|
| Models | `claude-haiku-5-5`, `claude-sonnet-5-5`, `claude-opus-5-5`; adaptive thinking, `effort: medium`, at most 24 turns, prompt caching |
| Prices ($ per million tokens: input / output / cache read; cache writes at 1.25× input) | Haiku 0.10 / 0.50 / 0.01 · Sonnet 2 / 10 / 0.10 · Opus 4 / 20 / 0.20 |
| Spend | $54.90 (main runs) + $7.53 (round 1) + $26.73 (withdrawn runs) |
| Software | MCP TypeScript SDK 1.32.2 · MCP Python SDK 2.3.0 · TypeScript 5.9.3 · mypy 2.4.1 · Node 22 · Python 3.13 |
| Clients tested | `generated/` (flong before), `generated-docs/` (with documentation), `generated-compact/` (with the Python stub) |
| Data | `results/runs*.jsonl` (one record per run), `results/summary.json`, `results/turns.json`, `results/mutants*.json`, `results/hillclimb/`, `census/` |
| Transcripts | `results/transcripts.tar.gz`, `results/hillclimb/r1/transcripts.tar.gz` |

---

## Glossary

| Term | Meaning |
|---|---|
| 95% range | The range the true effect very likely falls in. Ours resample whole tasks |
| Code mode | The agent writes a program that calls tools, instead of calling them one per turn |
| Escape hatch | A way to switch off type checking for one expression: `any` or `as unknown as` in TypeScript; `Any`, `cast` or `# type: ignore` in Python |
| Gate | A type check a program must pass before it runs |
| McNemar test | The test used to compare pass/fail between two setups on matched runs (Appendix C) |
| pass^3 | The share of (model, task) pairs where all three attempts passed [5] |
| Prompt caching | Reusing an already-processed prompt prefix at a tenth of the price, which is why description size matters less than turns |
| Stub (`.pyi`) | A Python file with types and signatures but no code, read by type checkers |

## References

1. X. Wang et al. *Executable Code Actions Elicit Better LLM Agents.* ICML 2024. https://arxiv.org/abs/2402.01030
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

Every number in Appendices A–I is generated from `results/` by `src/report-tables.mts`. They hold the full detail behind the sections above:

- **A:** each setup's totals, including tokens by kind.
- **B:** the same, split by model.
- **C:** every paired comparison, with its statistics.
- **D:** the tasks.
- **E:** invalid calls by cause.
- **F:** every failed run.
- **G:** what the type checkers sent back.
- **H:** the planted-mistake study, by kind of mistake.
- **I:** the withdrawn runs.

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
