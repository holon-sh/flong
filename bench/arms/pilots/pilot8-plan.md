# Pilot 8: flong's Python client against raw JSON in Python (written before it runs)

## What is tested

Python code mode (PR #58): the agent runs Python programs, and each program gets one client per server.

- `raw-py`: programs call `await servers.<s>.call_tool(<name>, <args>)`; the workspace holds `servers/<s>/tools.json`, as in `raw`.
- `flong-py`: programs call `await servers.<s>.<tool>(**<args>)`; the workspace holds flong's Python package, `servers/<s>/__init__.pyi` (declarations) and `__init__.py` (the client).

flong is built from main at d8fa986 (`FLONG_PY`; binary sha256 febedd0d29e0). Records carry 468bdea, the last commit that changed flong's source. Its Python client:

- documents each argument on its own TypedDict field (PR #54);
- calls the one tool a name spells, ignoring case and separators or dropping the server's name (PR #50);
- raises a ToolError listing the server's tools for any other unknown name.

Unlike the TypeScript client, it has no compact index. `__init__.pyi` carries each tool's full description, its TypedDicts and some fixed declarations. Generated from the 20 keyless MCP-Atlas and MCPMark servers' tool lists, the `__init__.pyi` files total 138,580 characters, against 130,585 for the `tools.json` files and 38,060 for TypeScript's `index.d.mts` files. Per server, the Python file is 0.52 to 2.96 times the JSON.

## Arms

`raw-py` and `flong-py`. Native tools and the TypeScript arms are not run again; pilot 7 ran them on the same tasks and models.

## Benchmarks, models and runs

As pilot 7, in two stages:

- Stage 1, written here:
  - MCPMark, 51 tasks: Haiku 5.5 and Sonnet 5.5, 3 runs each.
  - MCP-Atlas held-out keyless set with all 19 servers, 25 tasks: Haiku 5.5 and Sonnet 5.5, 3 runs each.
  - MCP-Atlas with each task's tools, 25 tasks: Haiku 5.5, 3 runs.
  - About 1,050 episodes, about $30 with the judge.
- Stage 2, after stage 1 and before it runs: Opus 5.5 on the same two sets, or, if flong-py shows no saving, a compact Python index in flong tested the same way. Stage 2 gets its own written addendum.

## Settings

As in pilot 7 and PROTOCOL.md: effort medium, summarized thinking, prompt caching, the benchmarks' limits and graders, arm order rotated within each task. One addition applies to every arm from this pilot on: an episode makes at most 5,000 MCP calls, and calls past that come back as tool errors (`refusedCalls` in the record). In pilot 7, one episode of 2,125 passed 1,212 calls: a raw JSON run that made 418,309 calls to a museum's public API.

## Measures and analysis

- Primary: cost per successful run, flong-py against raw-py, per set and model. There is one primary comparison per cell, so no correction.
- Also reported, as in pilot 7:
  - cost per run;
  - the geometric mean of per-task cost ratios;
  - tasks cheaper;
  - exact McNemar tests on discordant runs;
  - tokens, turns and time.
  - Intervals: 95%, from 10,000 bootstrap draws of whole tasks.
- Mechanism measures, as in pilot 7, with Python's file names and call syntax:
  - description characters read;
  - results reporting a missing tool name;
  - failed programs and their kinds;
  - cost shares by part.
- Python against TypeScript is compared across pilots 7 and 8 for description only. The two ran on different days with different flong builds, so no test is made.

## Predictions

- Q1. Reading: in every cell, flong-py episodes read at least 75% as many description characters as raw-py episodes. (In TypeScript, flong read 25 to 50% as many.)
- Q2. MCP-Atlas with all servers: flong-py's change in cost per successful run against raw-py is smaller in size than TypeScript flong's against raw JSON in pilot 7 (Haiku -23%, Sonnet -33%). Its interval includes zero for at least one model.
- Q3. MCPMark with Haiku: no detectable difference in cost per successful run (the interval includes zero).
- Q4. Success: no detectable difference between flong-py and raw-py in any cell (McNemar p > 0.05).
- Q5. In each cell where raw-py programs report a missing tool name at least 0.1 times per episode, flong-py programs report fewer.
- Q6. The call limit refuses calls in at most 1% of episodes.
