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
| `raw` | `execute` (runs TypeScript), `read_workspace_file`, `list_workspace` | `servers/<name>/tools.json`: the tools/list result, exactly as served |
| `flong` | `execute`, `read_workspace_file`, `list_workspace` | `servers/<name>/index.d.mts`: flong's declarations, with each tool's documentation |

**What the code-mode arms share.** In both, programs reach the servers through the same relay with the same result handling:

- an error result throws;
- a tool with an output schema returns its structured content;
- otherwise the call returns the raw result.

The only differences are the description the agent reads and the call syntax: `servers.x.callTool("t", args)` against `servers.x.t(args)`.

**Nothing is pasted into context.** The agent decides what to read. No arm gets strategy hints such as "prefer one program".

**Programs run in a sandbox.** Each runs in its own Node process, with no credentials in its environment and with Node's permission model on. It can read the workspace (in both code-mode arms) and nothing else, can't write files, can't start processes and has no network: the fetch-style globals are deleted and the network modules refuse to load. Its tool calls leave only through the harness's relay. `src/sandbox-check.mts` probes ten ways out.

**Arm order** is balanced within each task: a task's runs take the cyclic rotations of the arm list (reversed for every other task), so over three runs each arm holds each position once.

## Benchmarks

- **MCPMark (standard suite, commit cd45b7f):** state-changing tasks on real MCP servers, graded by each task's verify.py. All 51 Filesystem and PostgreSQL tasks; the other 118 need GitHub, Notion, Supabase or Insforge accounts, or a browser.
- **MCP-Atlas (public set, dataset revision 8c563b55):** question-answering tasks across real MCP servers, graded by MCP-Atlas's claim judge (pass at coverage 0.75). The 35 tasks whose enabled tools need no API key (`atlas/prepare.py`); with a GitHub key, 62.

What is each benchmark's own and where the harness deviates is listed at the top of `src/bench-mcpmark.mts` and `src/bench-atlas.mts`. In short, for MCP-Atlas: servers are reached over MCP inside its sandbox image (its REST layer drops structured results), each episode gets a fresh container, and the judge is Claude Sonnet 5.5 (no Gemini access) at its default temperature.

## Models and settings

- Claude Haiku 5.5 and Claude Sonnet 5.5.
- Adaptive thinking, `effort: medium`, `max_tokens` 16,000, prompt caching on (identical for every arm).
- The limits are the benchmark's own: MCPMark 100 turns; MCP-Atlas 256 turns and 100 tool calls, counted as the model's tool calls in every arm.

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

- **Grader.** Before any arm runs, each task's grader is run on the untouched initial state and must fail there (`src/precheck.mts`). The MCP-Atlas judge must pass each task's claims written out as an answer and fail the same with altered digits and another task's claims (`src/judge-check.mts`).
- **Sandbox.** `src/sandbox-check.mts` must report every probe blocked except reading the workspace.
- **State.** Every episode starts from fresh state: a database copied from its template, a fresh copy of the file tree, a fresh MCP-Atlas container.
- **Ground truth.** It is kept out of the workspace and the sandbox.
- **Transcripts.** Every pilot transcript is read for harness faults before the main run.
- **Faults.** A run that ends in a harness error, not a model failure, is rerun and logged, never scored.

## Changes after the pilot

(Filled in when the pilot is done.)
