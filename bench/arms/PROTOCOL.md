# Protocol: do generated typed clients make MCP agents cheaper or more successful?

Draft, December 2026. Fixed before the main runs; changes after the pilot are listed at the end.

## Question

When an agent works through MCP servers by writing code, does giving it a generated, typed and documented client (flong) instead of the servers' raw tool lists change:

- its cost per successful task;
- its success rate;
- the tokens it uses?

Each comparison is against the same agent calling the tools natively, and against the same agent writing code without flong.

## Arms

All arms use the same model, settings, task text, system prompt from the benchmark, turn limit and grader. They differ only in how the agent reaches the tools, and in one paragraph of the system prompt that describes that.

| Arm | Tools offered to the model | What the agent can read |
|---|---|---|
| `tools` | The servers' MCP tools as native tools | Their names, descriptions and input schemas, sent with every request, as tool calling works |
| `raw` | `execute` (runs TypeScript), `read_file`, `list_files` | `servers/<name>/tools.json`: the tools/list result, exactly as served |
| `flong` | `execute`, `read_file`, `list_files` | `servers/<name>/index.d.mts`: flong's declarations, with each tool's documentation |

**What the code-mode arms share.** In both, programs reach the servers through the same relay with the same result handling:

- an error result throws;
- a tool with an output schema returns its structured content;
- otherwise the call returns the raw result.

The only differences are the description the agent reads and the call syntax: `servers.x.callTool("t", args)` against `servers.x.t(args)`.

**Nothing is pasted into context.** The agent decides what to read. No arm gets strategy hints such as "prefer one program".

**Programs run in a sandbox.** Each runs in its own Node process, with no credentials in its environment and with Node's permission model on. It can't read files other than flong's client module, can't write files, and can't start processes. Its tool calls leave only through the harness's relay.

## Benchmarks

- **MCPMark (verified set):** state-changing tasks on real MCP servers, graded by the benchmark's verification scripts.
- **MCP-Atlas (public set):** question-answering tasks across many real MCP servers, graded by the benchmark's claim-level LLM judge.

The task subsets are those runnable here without third-party accounts; they're listed after the pilot.

## Models and settings

- Claude Haiku 5.5 and Claude Sonnet 5.5.
- Adaptive thinking, `effort: medium`, `max_tokens` 16,000, prompt caching on (identical for every arm).
- The turn limit is the benchmark's own.

## Measures

- **Primary:** cost per successful task, the sum of an arm's cost over its runs divided by its successes, computed per model.
- **Secondary:**
  - success rate;
  - tokens per run by kind (uncached input, cache reads, cache writes, output);
  - turns;
  - MCP calls;
  - programs and file reads;
  - wall time.
- **Mechanism measures** (to explain an effect, not to claim one):
  - tokens spent reading the API description;
  - turns that follow a failed call;
  - invalid-argument errors.

## Analysis

- **Pairing.** Arms are compared pair by pair on the same (model, task, run).
- **Intervals.** 95% intervals come from 10,000 bootstrap draws that resample whole tasks.
- **Success.** Differences in success use an exact McNemar test on the discordant pairs.
- **Two primary comparisons, Holm-corrected:** `flong` against `raw`, and `flong` against `tools`.
- **Reporting.** Every arm, model and benchmark is reported, including those where flong loses.

## Sample size

Set from the pilot's variance, to detect a 10% difference in cost per successful task with 80% power. With fewer tasks than that needs, the report says the study can't rule out smaller effects.

## Validity checks

- **Grader.** Before any arm runs, each task's grader is run on the untouched initial state. It must fail there, unless the task is a pure question.
- **Ground truth.** It is kept out of the workspace and the sandbox.
- **Transcripts.** Every pilot transcript is read for harness faults before the main run.
- **Faults.** A run that ends in a harness error, not a model failure, is rerun and logged, never scored.

## Changes after the pilot

(Filled in when the pilot is done.)
