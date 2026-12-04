# Hill-climbing flong on agent cost

Status: proposal. No model has been run for it yet. Every number below comes from the 4,752 recorded episodes, through [`src/turns.mts`](src/turns.mts) (`results/turns.json`) and the report's appendices.

**Objective.** Lower cost per successful task, with success no worse and no more silent errors. Turns, tokens by kind and latency are reported alongside.

## 1. What an episode costs

`src/turns.mts` labels each code-mode turn:

- **First program:** the episode's first program.
- **Recovery:** a turn after a failed program.
- **Exploration:** a turn after a program that succeeded and wrote nothing.
- **Answer:** the final turn.

It prices a turn by regressing episode cost on turns within each task.

| Setup | API | Cost / ep | Recovery turns | Exploration turns | Cost in recovery | Cost in exploration | Cache reads | Cache writes | Output | Result chars / ep |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| C (flong before) | conventional | $0.0106 | 0.55 | 0.43 | 24% | 22% | 13% | 26% | 61% | 703 |
| | unfamiliar | $0.0106 | 0.55 | 0.53 | 23% | 22% | 12% | 28% | 59% | 1,002 |
| H (flong documented) | conventional | $0.0082 | 0.00 | 0.42 | 0% | 28% | 18% | 27% | 55% | 679 |
| | unfamiliar | $0.0089 | 0.01 | 0.56 | 1% | 31% | 16% | 29% | 55% | 902 |
| B (JSON Schemas) | conventional | $0.0091 | 0.00 | 0.45 | 0% | 24% | 28% | 21% | 51% | 640 |
| | unfamiliar | $0.0098 | 0.00 | 0.57 | 0% | 26% | 26% | 25% | 49% | 954 |
| PH (Python documented) | conventional | $0.0091 | 0.00 | 0.34 | 0% | 14% | 32% | 19% | 49% | 565 |
| | unfamiliar | $0.0109 | 0.01 | 0.53 | 0% | 23% | 27% | 23% | 50% | 813 |

*Uncached input is under 1% of cost everywhere. Plain tool calling (A) returns 6,593 and 7,169 result characters per episode.*

Five findings follow:

1. **Turns are what cost money.** One more turn costs $0.00027 with Haiku, $0.0035 with Sonnet and $0.0102 with Opus: 32–58% of a mean episode for that model.

   Output is 45–62% of cost, and about half of output is thinking. That's an estimate: thinking isn't returned, so it's taken as the output not accounted for by visible text.

   Reading the cached API description is 12–32% of cost.
2. **Recovery was the documented client's whole win.** It was 21–24% of cost with the old clients and is under 1% with the documented ones, gated or not, except under `mypy --strict` (PI: 9–10%, all type-check round trips).
3. **What's left is exploration, and it isn't shape discovery.**
   - It's 0.34–0.57 extra turns per episode, 14–31% of cost.
   - 63–82% of exploration turns are programs that write: the model read the records it was about to change, then changed them in a second program.
   - 80–93% of exploration happens in write tasks.
   - The rate is the same whether the model sees JSON Schemas (B), the old declarations (C) or the documented ones (H).

   A better API description doesn't move it. It is the model checking before it mutates, which may not be worth removing.
4. **Results are small in code mode:** 0.5–1.0k characters per episode. Result shaping has nothing to win here.
5. **The description's size matters only in Python.** PH reads 28.4k and 28.9k cache tokens per episode, against 14.4k and 13.3k for H, at the same number of turns. The module shown to the model is 23,779 characters, against 10,073 for the TypeScript declarations:
   - The `_builtins.` and `_typing.` prefixes alone are 3,582 characters.
   - Most of the rest is `Union[Literal["a"], Literal["b"]]` spellings, functional `TypedDict`s, the `Inputs` and `Outputs` alias classes, and the implementation.

## 2. Can the shop benchmark steer a hill-climb?

Only for one candidate. A round is worth running only if the benchmark can detect its effect: the noise floor has to sit below both the headroom and the smallest win worth acting on.

| | Value | Source |
|---|---|---|
| Noise floor on cost, 22 tasks (minimum detectable effect at 80% power, tasks resampled) | 9–13% for an effect spread over all tasks (H − B, PH − PB); 12–17% for one concentrated in half of them (H − C, PH − PC) | Report, Appendix C |
| Cost flong could still remove from H | about 9%: the exploration turns that don't write (a third of 28–31%) | Table above |
| Cost compact Python could remove from PH | 10–16%, if its description shrinks to the TypeScript size | Finding 5 |
| Success headroom | 0–2 of 198 episodes per setup | Report, §3.1 |

Compact Python rendering is detectable on this benchmark. Nothing else is. And because success is at ceiling, the quality guard can't fail here, which means it isn't tested.

## 3. The benchmark to build before round 2

1. **Get off the ceiling.** Use tasks where Sonnet 5.5 at medium effort succeeds 40–80% of the time:
   - MCPMark's PostgreSQL and Filesystem tasks: 51 tasks, with programmatic verifiers. The best model in the MCPMark paper solves 52.6% of its tasks.
   - Longer shop workflows.

   Run Haiku 5.5 at low effort as the model most likely to make mistakes.
2. **Split by server.**
   - Train, which we tune on: the shop on both APIs, grown from 22 to about 40 tasks; a FastMCP/pydantic-style server, whose schemas use `anyOf` with `null`, `$defs` and titles; and a server with about 100 tools.
   - Held out: the MCPMark tasks. Their transcripts are never read, and nothing is designed against them.
3. **Size it.** The noise floor shrinks with the square root of the task count. At about 100 train tasks it falls to 4–6% for an effect spread over tasks, and to 6–8% for a concentrated one.
4. **Record turn labels and token kinds on every episode.** Move the `src/turns.mts` logic into the runner.
5. **Use what real servers carry (§4).** The 100-tool train server can replay a real tool list, such as Atlassian's 98 tools, against a mock backend.

## 4. What 52 real servers carry

[`census/`](census/) started 52 public MCP servers locally, without credentials, and analysed their tool lists: 1,516 tools and about 700k tokens. Stripe was skipped because it needs a real key just to list its tools. `census/summary.md` has the per-server table.

| Question | Answer | What it means for flong |
|---|---|---|
| Do results have types? | 425 of 1,516 tools declare an `outputSchema`, but only 183 describe structured data. Another 185 wrap a single string or untyped value, and 57 have no properties. 15 of 52 servers have any structured result; the median server has none. | Precise output types can help only a minority of servers. |
| Do arguments carry limits that types can't express? | 17.7% of tools have a constraint keyword other than `default`; the median server, 11%. 155 properties in 16 servers state numeric bounds only in prose, and 869 mention defaults only in prose. | flong already copies descriptions into doc comments, so the model sees both. Turning prose into types would be guesswork. |
| Is pagination uniform? | 122 paged tools in 15 servers use at least 12 conventions. Only 12 of them declare a next-cursor or has-more field in their output schema. 53 tools take a limit with no way to fetch the next page. | A generic pagination helper can't be derived from schemas. |
| How large are tool lists? | The median server has 9 tools and about 5.4k tokens. 13 servers exceed 10k tokens and 6 exceed 25k; Azure has 160k with all 407 tools. Descriptions are 54.5% of the characters. | For large servers, descriptions are the cost, and types don't shrink them: TypeScript declarations are 82.5% of the raw JSON, the Python stub 98.6%, and the Python module 182%. |
| Does flong handle them? | 51 of 52 servers generate in TypeScript and Python, and type-check under `tsc --strict` and `mypy --strict` (stubs and modules). flong refuses GitLab, whose 9 tools have input schemas with no `type`; one bad tool blocks the whole server. | A robustness fix, not a hill-climb change. |

The survey also tests round 1's change beyond the shop. Across real servers, the Python stub is 54% the size of the module, a larger cut than the shop's 67%.

## 5. Candidates, as hypotheses

Each candidate names the part of the cost it targets and the measurement that must move (gate 3 in §6). It is kept only if that measurement moves.

Ranked by expected value after the survey:

| | Change | Targets | Must move | Predicted effect | Testable on | Evidence so far |
|---|---|---|---|---|---|---|
| 1 | **Python stub** (round 1: kept; cost −8.7% per episode, [hillclimb/r1](hillclimb/r1/result.md)): `__init__.pyi` with types, signatures and docs but no code; `Literal["a", "b"]`; bare names where nothing shadows them | Description | Cache-read tokens per turn fall 20–32%; turns unchanged | PS cost per turn −6% to −10% | Current benchmark | Finding 5. On real servers the stub is 54% the size of the module |
| 2 | Progressive disclosure for large servers: an index in the prompt, details on demand | Description | Cache reads fall on the large train server, with no extra turns | Pays only when the description cost it saves exceeds a turn (32–58% of an episode) | 100-tool train server | 13 of 52 servers exceed 10k tokens; descriptions are 54.5% of them |
| 3 | Error messages that name the fix ("limit is at most 50") | Recovery | At most one recovery turn per failure | Small, unless the held-out baseline shows recovery above 10% of cost | New benchmark | Recovery is ~0 on the shop with documented clients |
| 4 | ~~Remove the client-side argument check~~ Done without a round, as a simplification: it is not in PR #41 | Nothing | | | | It refused one call in 1,584 episodes, and the server would have rejected that call too |
| 5 | Per-server types for ids | Silent errors | Fewer silent wrong answers | Unknown: no id mix-ups in 4,752 episodes | New benchmark | 99 id names recur across tools of one server; money is rare (18 properties), so no money type |
| 6 | Output types precise enough to skip inspection, plus an example result per tool | Exploration | Exploration turns without a write fall | Small: exploration doesn't vary with the API description | Servers with structured results | Finding 3; only 15 of 52 servers declare structured results |
| 7 | Generated pagination helper | Output tokens, first-page-only bugs | Paginated loops disappear from programs | Small on cost | Dropped | 12 or more conventions; only 12 of 122 paged tools say where the next page is |

## 6. Protocol, fixed before round 1

A change is kept only if all three gates pass. The gates were set before any round runs.

1. **Quality.** Success on train and held-out is within 2 points of the incumbent, and silent wrong answers are no more frequent.
2. **Cost.** Cost per successful task on train is lower, with a 95% interval, resampling tasks, that excludes zero.
3. **Mechanism.** The measurement the table predicts moves. A cost win without it is rejected as an unexplained confound.

Each round follows the same procedure:

- **One change per round**, compared pair by pair against a control run of the incumbent made the same day.
- **Only train transcripts are read** when proposing changes.
- **Held-out results are scored every round.** A change is kept only if held-out points the same way. The headline is a final confirmation run on held-out, with Sonnet and Haiku; there are no Opus runs on the new benchmark (§7).
- **Every attempt is logged, including losers,** in `hillclimb/log.md`, with a `vN/` directory per round: `change.md`, `change.patch`, `results.jsonl` and a summary.
- **After two failed rounds in a row, stop and diagnose.** Re-run the cost breakdown and sort what's left into buckets before trying more changes.

## 7. Budget and what needs a decision

Estimates come from the recorded per-episode costs, and from MCPMark's average of about 16 turns per task. A pilot measures the real figure before any round.

1. **Round 1: compact Python on the current benchmark,** about $8. It reruns PH as a control and runs the candidate: 22 tasks × 2 APIs × 3 models × 3 runs × 2 arms, or 792 episodes.
2. **Survey of real servers:** done, with no model cost (§4).
3. **New benchmark:**
   - A pilot of 10 tasks × 2 models: $3–5.
   - Each round (about 150 tasks × Sonnet and low-effort Haiku × 2 runs, plus the control): $15–40.
   - The baseline and the rounds within the $150 ceiling, run on Sonnet and Haiku only.

Runs need an API key. The one used earlier should be rotated.

**Decided on 2026-12-04:**

- Round 1 runs as described.
- The server survey runs.
- The new benchmark has a $150 ceiling, for fewer rounds and no Opus runs at all.
