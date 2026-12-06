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

## Outcome of stage 1 (added after it ran)

1,062 scored episodes. Spend $31.77 ($24.41 agent, $7.37 judge). Two records ended in a harness error (an MCP server closed its connection at setup) and were run again. The call limit refused no call. Every flong-py record carries 468bdea.

flong-py against raw-py:

| | MCPMark, Haiku | MCPMark, Sonnet | Atlas all, Haiku | Atlas all, Sonnet | Atlas per-task, Haiku |
| --- | --- | --- | --- | --- | --- |
| Per success | -8.2% [-24.0%, +4.4%] | -1.5% [-10.5%, +8.9%] | -7.0% [-24.4%, +14.1%] | -11.4% [-33.2%, +13.1%] | +3.4% [-18.1%, +27.2%] |
| Per run | -8.9% [-21.5%, +1.1%] | -3.6% [-10.2%, +3.2%] | -4.8% [-15.6%, +9.2%] | -11.4% [-32.2%, +10.5%] | +15.6% [+3.1%, +30.6%] |
| Geometric mean of per-task ratios | -10.2% [-18.5%, -3.0%] | -4.1% [-10.4%, +2.6%] | -2.6% [-14.2%, +11.0%] | +3.6% [-11.5%, +20.8%] | +16.2% [+4.1%, +32.1%] |
| Tasks where flong-py is cheaper | 30 of 51 | 34 of 51 | 14 of 25 | 12 of 25 | 8 of 25 |
| Passes: raw-py / flong-py | 123 / 122 of 153 | 141 / 138 of 153 | 41 / 42 of 75 | 47 / 47 of 75 | 34 / 38 of 75 |
| McNemar p | 1.00 | 0.58 | 1.00 | 1.00 | 0.29 |
| Description characters read: raw-py / flong-py | 6,517 / 6,490 | 2,981 / 2,621 | 10,078 / 8,923 | 3,824 / 2,512 | 6,255 / 7,720 |
| Failed programs per episode: raw-py / flong-py | 3.08 / 2.20 | 1.74 / 1.41 | 2.80 / 1.84 | 1.12 / 0.93 | 3.00 / 2.29 |
| Missing tool names per episode (discovery.py): raw-py / flong-py | 0.16 / 0.11 | 0.33 / 0.18 | 0.39 / 0.08 | 0.05 / 0.07 | 0.40 / 0.17 |

- Q1 fails in one cell. flong-py read 88 to 123% as many description characters as raw-py in four cells. Sonnet with all servers read 66%: it read a description in 40% of flong-py episodes and 43% of raw-py episodes, and fewer files when it did.
- Q2 holds. With all servers, flong-py's change per successful run (Haiku -7.0%, Sonnet -11.4%) is smaller than TypeScript flong's in pilot 7 (-22.9%, -32.5%), and both intervals include zero.
- Q3 holds: -8.2% per successful run, interval including zero. The per-task mean, -10.2% [-18.5%, -3.0%], excludes zero.
- Q4 holds: McNemar p from 0.29 to 1.00.
- Q5 holds in the four cells where raw-py reports a missing name at least 0.1 times per episode.
- Q6 holds: no call was refused.

What the transcripts show:

- flong-py's declarations are about as long as the JSON, and agents read about as much of them. The reading saving that carried TypeScript flong is absent.
- flong-py programs failed less often in every cell, by 0.2 to 1.0 per episode. Agents read a description before calling more often (Haiku: 0.41 against 0.22 on MCPMark, 0.88 against 0.59 with all servers). They called fewer missing names, and after a failure they did not reread (0.00 to 0.01 description reads after a failure per episode, against up to 0.24 for raw-py).
- Python programs fail more than TypeScript programs did. With Haiku on MCPMark, raw-py programs failed 3.08 times per episode against 1.41 for raw JSON in TypeScript, many of them on SyntaxError and NameError.
- Across pilots (descriptive only), every Python arm cost more per run than its TypeScript counterpart in pilot 7: raw-py 6 to 25% more than raw JSON, flong-py 11 to 37% more than flong.

Stage 2 follows the plan's rule: flong-py shows no saving per successful run in any cell, so stage 2 tests a compact Python index in flong. Its addendum is written before it runs.

## Addendum: stage 2, a compact Python index (written before it runs)

Written on 2026-12-06, after stage 1. Stage 1 showed no saving for flong-py and traced it to the length of its declarations. Stage 2 tests whether making them compact brings the TypeScript saving to Python.

What is tested: flong PR #59 (head 1178f60; binary sha256 efb772525f5d), not merged. It makes `__init__.pyi` a compact index, keeping:
- the named types;
- each field's defaults and limits;
- each tool as a method with a one-sentence summary and its result type.

The full descriptions and per-field notes move to a new `client.pyi`, which `__init__.pyi` points to and re-exports. Runtime behaviour (`__init__.py`) and type checking are unchanged, and `src/python-check.mts` passes with it. Generated from the 20 servers' full tool lists (`fixtures/servers/`), the new `__init__.pyi` files total 53,808 characters: 0.41 times the JSON (130,585) and 1.41 times TypeScript's `index.d.mts` (38,060). Today's `__init__.pyi` totals 138,580, 1.06 times the JSON. Per server, the new file is 0.18 to 2.23 times the JSON.

Arms, in the same jobs:
- `raw-py`;
- `flong-py`: today's flong main, as in stage 1;
- `flong-next-py`: PR #59, built in its own worktree (`FLONG_PY_NEXT`).

Arm order rotates within each task, so over three runs each arm holds each position once.

Sets, models and runs: as stage 1 (MCPMark and MCP-Atlas with all servers on Haiku and Sonnet, MCP-Atlas with each task's tools on Haiku; 3 runs each). About 1,600 episodes, about $48 with the judge. Settings as stage 1, including the call limit.

Analysis:
- Primary: cost per successful run, flong-next-py against raw-py, per cell.
- Second: flong-next-py against flong-py, which isolates the index.
- The two are Holm-corrected within each cell.
- Also reported, as in stage 1: flong-py against raw-py, the other cost measures, McNemar tests and the mechanism measures.

Predictions:

- R1. In every cell, flong-next-py episodes read fewer description characters than both raw-py and flong-py episodes.
- R2. MCP-Atlas with all servers: flong-next-py costs less than raw-py per successful run with both models, and the interval excludes zero for at least one.
- R3. In every cell, flong-next-py costs less than flong-py per run (direction only).
- R4. Success: no detectable difference between flong-next-py and either other arm in any cell (McNemar p > 0.05).
- R5. flong-next-py programs fail no more often than flong-py programs, within 0.2 per episode, in every cell. The compact index keeps the client's other effects.

## Outcome of stage 2 (added after it ran)

1,593 scored episodes, no harness errors. Spend $45.15 ($34.15 agent, $11.00 judge). flong-py records carry 468bdea and flong-next-py records 1178f60.

The call limit stopped two episodes, both Sonnet on MCP-Atlas with all servers on task `68993ef3cf3e953b8ab83fbb`, the museum task of pilot 7's outlier. The raw-py episode (run 1) and the flong-py episode (run 2) each made 5,000 calls scanning museum object numbers; 145,349 and 24,672 further calls were refused.

Cost per successful run; Holm-adjusted p over the two comparisons of each cell:

| | MCPMark, Haiku | MCPMark, Sonnet | Atlas all, Haiku | Atlas all, Sonnet | Atlas per-task, Haiku |
| --- | --- | --- | --- | --- | --- |
| flong-next-py vs raw-py | -5.7% [-14.8%, +4.0%], p = 0.49 | -11.4% [-18.4%, -4.4%], p = 0.003 | -27.5% [-38.9%, -11.8%], p = 0.007 | -6.9% [-19.9%, +8.3%], p = 0.66 | -21.3% [-41.0%, -1.1%], p = 0.08 |
| flong-next-py vs flong-py | +3.3% [-4.7%, +12.5%], p = 0.49 | -1.2% [-6.7%, +5.5%], p = 0.70 | -13.8% [-30.1%, +9.3%], p = 0.20 | -3.5% [-18.3%, +17.0%], p = 0.72 | -13.2% [-32.8%, +10.5%], p = 0.26 |
| flong-py vs raw-py | -8.7% [-16.9%, -0.4%] | -10.3% [-17.9%, -3.2%] | -15.8% [-30.7%, +1.8%] | -3.6% [-15.9%, +6.6%] | -9.3% [-25.9%, +8.6%] |
| Per run: next vs raw / next vs flong-py | -4.1% / +0.1% | -12.7% / -2.6% | -29.3% / -18.1% | -2.9% / +0.7% | -11.7% / -13.2% |
| Tasks where next is cheaper than raw-py | 35 of 51 | 41 of 51 | 24 of 25 | 16 of 25 | 13 of 25 |
| Passes: raw-py / flong-py / next | 123 / 129 / 125 | 139 / 139 / 137 | 40 / 41 / 39 | 46 / 46 / 48 | 33 / 37 / 37 |
| Description characters read: raw-py / flong-py / next | 5,483 / 5,146 / 2,805 | 2,950 / 2,641 / 1,814 | 13,139 / 8,880 / 3,394 | 2,893 / 2,610 / 1,758 | 6,382 / 6,579 / 2,753 |
| Failed programs per episode: raw-py / flong-py / next | 2.67 / 2.14 / 2.12 | 1.56 / 1.44 / 1.48 | 2.91 / 1.64 / 1.64 | 0.85 / 0.96 / 1.11 | 2.88 / 1.88 / 1.71 |

- R1 holds. In every cell flong-next-py read fewer description characters than both other arms: 26 to 62% of raw-py's and 38 to 69% of flong-py's.
- R2 holds. With all servers flong-next-py costs less than raw-py per successful run with both models (Haiku -27.5%, Sonnet -6.9%), and Haiku's interval excludes zero (Holm p = 0.007).
- R3 fails in two cells. flong-next-py cost less per run than flong-py in three cells (-2.6%, -18.1%, -13.2%). It cost about the same in two: +0.1% on MCPMark with Haiku and +0.7% on MCP-Atlas with Sonnet.
- R4 holds: McNemar p from 0.39 to 1.00 for flong-next-py against either arm.
- R5 holds. flong-next-py programs failed within 0.15 per episode of flong-py's in every cell, fewer in two.

What this shows:

- The compact index does in Python what the compact index does in TypeScript, where reading is costly. With Haiku on MCP-Atlas with all servers, flong-next-py cut reading to 26% of raw-py's (3,394 against 13,139 characters) and cost 27.5% less per successful run. TypeScript flong saved 22.9% in pilot 7. Against today's flong-py, the index alone saved 18.1% per run [-29.3%, -6.4%].
- Where reading is cheap, the index adds little. That covers MCPMark, with one server per task, and Sonnet with all servers, which read a description in 40 to 43% of episodes. There, flong-py and flong-next-py save about the same against raw-py, through fewer failed programs.
- Without the museum task, Sonnet with all servers gives flong-next-py against raw-py -6.5% [-21.2%, +10.4%] and flong-py against raw-py -8.6% [-18.2%, -0.0%].
- Run-to-run variation is large. flong-py against raw-py repeats stage 1 on the same tasks, and moved between stages by up to 9 points per cell (Sonnet on MCPMark: -1.5% in stage 1, -10.3% here).
