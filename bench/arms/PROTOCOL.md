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
| `raw-py` | `execute` (runs Python), `read_workspace_file`, `list_workspace` | `servers/<name>/tools.json`, as in `raw` |
| `flong-py` | `execute` (runs Python), `read_workspace_file`, `list_workspace` | `servers/<name>/__init__.pyi`: flong's Python declarations, with each tool's documentation (and `__init__.py`, the client) |

The Python arms repeat the two code-mode arms in another language, so that a difference between raw JSON and flong can be told apart from a difference between languages. Their environment paragraph and `execute` description are the TypeScript ones with Python's name and call syntax. `flong-py` runs flong built from main (`FLONG_PY`), whose Python client has the docstrings of PR #54; the TypeScript arms keep their build, and every record carries the build its arm used. The two primary comparisons below are unchanged.

**What the code-mode arms share.** In both, programs reach the servers through the same relay with the same result handling:

- an error result throws;
- a tool with an output schema returns its structured content;
- otherwise the call returns the raw result.

The only differences are the description the agent reads and the call syntax: `servers.x.callTool("t", args)` against `servers.x.t(args)`, and in Python `servers.x.call_tool("t", args)` against `servers.x.t(**args)`. The raw Python call behaves as the TypeScript one; flong's Python client behaves as generated (a `ToolError` for an error result).

**Nothing is pasted into context.** The agent decides what to read. No arm gets strategy hints such as "prefer one program".

**Programs run in a sandbox.** A TypeScript program runs in its own Node process, with no credentials in its environment and with Node's permission model on. It can read the workspace (in both code-mode arms) and nothing else, can't write files, can't start processes and has no network: the fetch-style globals are deleted and the network modules refuse to load. CPython has no permission model, so a Python program runs in its own container instead (`python:3.13.18-slim`, with `mcp` and its dependencies at the versions `tooling/uv.lock` pins: `mcp` 2.3.0), where the kernel enforces the same limits: no network (`--network none`), only `PATH` and `LANG` in its environment, none of the host's files (it sees the image, the workspace and the packages, all read-only, and nothing is writable), no other processes (`--pids-limit 1`), as user nobody with no capabilities. Either way, a program is the body of an async function with `servers` in scope, gets 120 seconds, and its output is cut at 50,000 characters; its tool calls leave only through the harness's relay. A Python program starts more slowly: about 0.2 seconds for the container, plus about 0.9 for `flong-py`'s client to import `mcp.types`. That adds to wall time per run, not to tokens or cost. `src/sandbox-check.mts` probes ten ways out for TypeScript and eleven for Python.

**Arm order** is balanced within each task: a task's runs take the cyclic rotations of the arm list (reversed for every other task), so over as many runs as there are arms (three for `tools`, `raw` and `flong`) each arm holds each position once.

## Benchmarks

- **MCPMark (standard suite, commit cd45b7f):** state-changing tasks on real MCP servers, graded by each task's verify.py. All 51 Filesystem and PostgreSQL tasks; the other 118 need GitHub, Notion, Supabase or Insforge accounts, or a browser.
- **MCP-Atlas (public set, dataset revision 8c563b55):** question-answering tasks across real MCP servers, graded by MCP-Atlas's claim judge (pass at coverage 0.75). The 35 tasks whose enabled tools need no API key (`atlas/prepare.py`); with a GitHub key, 62.

What is each benchmark's own and where the harness deviates is listed at the top of `src/bench-mcpmark.mts` and `src/bench-atlas.mts`. In short, for MCP-Atlas: servers are reached over MCP inside its sandbox image (its REST layer drops structured results), each episode gets a fresh container, and the judge is Claude Sonnet 5.5 (no Gemini access) at its default temperature.

## Models and settings

- Claude Haiku 5.5 and Claude Sonnet 5.5.
- Adaptive thinking, `effort: medium`, prompt caching on (identical for every arm). Output per turn is set in the limits below (32,768 tokens); the 16,000 first written here was replaced in pilot 2.
- The limits are the benchmark's own: MCPMark 100 turns; MCP-Atlas 256 turns and 100 tool calls, counted as the model's tool calls in every arm. Output per turn: 32,768 tokens (MCPMark's own; MCP-Atlas sets none). Each tool call: 60 seconds, after which the caller stops waiting without cancelling the request, as both benchmarks' runners do. From pilot 8, an episode makes at most 5,000 MCP calls in any arm; a call past that comes back as a tool error and is counted (`refusedCalls`). The benchmarks limit only the model's own tool uses, and some servers call public APIs.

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

The pilots (below) put nearly all the variation in the flong-against-raw cost ratio between runs of the same task (MCP-Atlas, 10 tasks x 3 runs: within-task variance 0.173 of the per-run log ratio, between-task 0.016), so runs buy almost as much precision as tasks. Scaling the MCPMark pilot's intervals (51 tasks, 1 run) under that split, flong against raw JSON on Haiku:

| Design | Smallest detectable change, cost per run | Cost per successful task |
|---|---|---|
| 86 keyless tasks, 3 runs | 9% | 14% |
| 86 keyless tasks, 5 runs | 7% | 10% |
| 113 tasks (MCP-Atlas with a GitHub key), 5 runs | 6% | 9% |

The main study runs every task 5 times on Haiku and 3 times on Sonnet (whose run-to-run spread is about half Haiku's). Where the interval includes changes smaller than these, the report says the study cannot rule them out.

## Validity checks

- **Grader.** Before any arm runs, each task's grader is run on the untouched initial state and must fail there (`src/precheck.mts`). The MCP-Atlas judge must pass each task's claims written out as an answer and fail the same with altered digits and another task's claims (`src/judge-check.mts`).
- **Sandbox.** `src/sandbox-check.mts` must report every probe blocked except reading the workspace. `src/python-check.mts` runs both Python arms against a stub relay with clients generated from stored real tool lists: a normal call, a tool error, a structured result, a misspelled and an unknown tool name, a tool timeout, the output limit and the time limit; each raw case must print the same in TypeScript.
- **State.** Every episode starts from fresh state: a database copied from its template, a fresh copy of the file tree, a fresh MCP-Atlas container.
- **Ground truth.** It is kept out of the workspace and the sandbox.
- **Transcripts.** Every pilot transcript is read for harness faults before the main run.
- **Faults.** A run that ends in a harness error, not a model failure, is rerun and logged, never scored.

## Changes after the pilot

Pilot data are never part of the confirmatory analysis. Pilots 1 to 3 ran flong at e15712a (before the review changes of PRs #41 and #42); pilot 4 and the main study run main at f72efb6, and every record carries the flong commit.

| Pilot | What ran | What it changed |
|---|---|---|
| 1 | MCPMark, 10 tasks, Haiku | Programs may read the workspace (4 of 10 flong episodes lost a turn trying); the environment paragraph says the workspace is separate from the servers' data; postgres-mcp containers are named and removed (22 had leaked); arm order rotates |
| — | MCP-Atlas set-up | Servers over MCP inside the sandbox image (its REST layer drops structured results); a fresh container per episode; judge at default temperature, controls built from claims |
| 2 | MCPMark, all 51 tasks; MCP-Atlas, 10 tasks; Haiku | The pilot widened from 10 hand-picked tasks (29 of 30 passed) to all 51 (73 to 86% passed); arm order balanced within each task (the three costliest tools-arm episodes all ran last, by task, not position); network removed inside the program process; the harness's workspace tools renamed read_workspace_file and list_workspace (8 of 20 code-mode episodes aimed read_file at a server path); output limit per turn is the benchmark's own (3 tools-arm episodes stopped at 16,000); a dropped server connection is a harness error, rerun |
| 3 | MCP-Atlas, 10 tasks x 3 runs, Haiku; Sonnet samples | Variance split above; position effect gone (mean log-cost deviation by position 0.043, -0.037, -0.007) |
| 4 | Both benchmarks, 10 tasks each, Haiku and Sonnet, flong at main | The dropped-connection check caught a second postgres-mcp crash: the MCP client's 60-second timeout sent the server a cancellation, which postgres-mcp 0.3.0 does not survive. The benchmarks' runners stop waiting after 60 seconds without telling the server (the Python MCP client sends no cancellation), and the harness now does the same; the rerun timed out once and passed. No other harness faults in 120 episodes |

## Amendment for the main run (pilot 9), written before it runs

- **Arms.** Native tools are not run again: pilots 6 and 7 found code mode 51 to 90% cheaper per run in every cell, and those results stay in the report. Two ablation arms join `raw` and `flong` in the same jobs. `raw-compact` lists each tool on one line with the facts flong's index states, as JSON, called with `callTool`. `flong-full` gives flong's client with its index and full documentation in one file. Together the four arms cross description length with typing (`pilots/pilot9-plan.md`).
- **Primary comparison.** One: `flong` against `raw`, cost per successful run, per benchmark and model. MCPMark's cells are confirmatory, Holm-corrected across models; MCP-Atlas's tasks shaped flong's index, so its cells are a replication.
- **Models.** Claude Opus 5.5 joins Haiku 5.5 and Sonnet 5.5 (3 runs per task, as Sonnet).
- **Cost.** Records keep each request's token usage. The primary measure prices each request as billed, including Haiku 5.5's fivefold price for prompts above 100,000 tokens (`costUsdTiered`); the flat price of earlier pilots is a sensitivity analysis.

