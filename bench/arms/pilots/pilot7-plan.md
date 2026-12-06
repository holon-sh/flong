# Pilot 7: flong after PRs #49 and #50, against raw JSON and native tools (written before it runs)

## What is tested

flong at main c098135, with PRs #44, #45, #49 and #50 merged:

- `index.d.mts` is a compact index (PR #45). Each argument carries its defaults and limits as TSDoc tags on the input type's property (PR #49).
- A name the server lacks throws an error listing the real tools (PR #44).
- A name that spells exactly one tool calls it (PR #50). The spelling ignores case and separators, or drops the server's own name. An ambiguous name throws.

The flong arm's binary is built from this branch at 237b5e4, which contains c098135; every record carries its build.

## Arms

Native tools, raw JSON, flong. The earlier flong builds are not run.

## Benchmarks and conditions

| Set | Tasks | Status for this flong | Models and runs |
| --- | --- | --- | --- |
| MCPMark, Filesystem and PostgreSQL (standard suite) | 51 | Fresh. No flong change was designed from MCPMark transcripts. Earlier flong builds ran these tasks in pilots 1 to 4. | Haiku 5.5 x 3; Sonnet 5.5 x 3 |
| MCP-Atlas held-out keyless set, all 19 servers | 25 | Replication. Transcripts of these tasks shaped PRs #49 and #50, so they are not held out for this build. | Haiku 5.5 x 3; Sonnet 5.5 x 3 |
| MCP-Atlas held-out keyless set, each task's tools | 25 | Replication, as above | Haiku 5.5 x 3 |

MCPMark is graded by each task's verify.py; MCP-Atlas by its claim judge (Claude Sonnet 5.5, pass at coverage 0.75). Settings, limits, sandbox and arm rotation are as in PROTOCOL.md and pilot 6. About 1,800 episodes; about $90 with the judge.

## Measures and analysis (PROTOCOL.md)

- Primary measure: cost per successful run. Primary comparisons: flong against raw JSON and flong against native tools, Holm-corrected within each model and set.
- The confirmatory cells are MCPMark on Haiku and on Sonnet. The MCP-Atlas cells test whether pilot 6 replicates and are reported as such.
- Also reported:
  - cost per run;
  - the geometric mean over tasks of the per-task cost ratio;
  - tasks on which each arm is cheaper;
  - exact McNemar tests on discordant runs;
  - tokens by kind;
  - turns and wall time.
- Intervals: 95%, 10,000 bootstrap draws of whole tasks.
- Mechanism measures:
  - description characters read;
  - calls to a missing tool name, from program code;
  - programs failing on a tool-name error;
  - argument errors classified by text (schema validation messages; path refusals);
  - cost shares by part.
- Every arm, model and set is reported.

## Predictions

- P1. MCPMark, Haiku: flong costs 5 to 15% less than raw JSON per successful run. The interval may include zero.
- P2. MCP-Atlas all servers, Haiku: flong costs 15 to 30% less than raw JSON per successful run, and the interval excludes zero (pilot 6: -23%).
- P3. Sonnet: same direction as Haiku in each set it runs; no prediction of size.
- P4. Success: no detectable difference between flong and raw JSON in any cell (McNemar p > 0.05).
- P5. On MCP-Atlas, flong programs fail on a tool-name error fewer than 0.3 times per episode in each condition (pilot 6: 0.51 and 0.76), because names that spell one tool now resolve.
- P6. No flong argument error traces to a default or limit the index leaves out.
- P7. Both code-mode arms cost at least 50% less than native tools per run on MCPMark and on MCP-Atlas with all servers.

Pilot data are not confirmatory under PROTOCOL.md; the MCPMark cells are the closest to a fresh test this pilot offers.

## Addendum: Claude Opus 5.5 (written before it runs)

Written on 2026-12-06, after pilot 7's Haiku and Sonnet runs and a sizing run of 10 Opus jobs per set (results/pilot-v7-opus-sizing). The sizing run measured cost only; its records are not part of this analysis.

- Build, arms, tasks, settings and analysis: as above. Records go to results/pilot-v7-opus.
- MCPMark, 51 tasks: raw JSON and flong 3 runs each; native tools 1 run (the first run of each task, done back to back with the other arms). Amended on 2026-12-06 before any Opus episode ran, to save about $30: both code-mode arms cost 51 to 66% less per run than native tools on MCPMark with Haiku and Sonnet, so two more native-tools runs would leave that comparison's direction unchanged. Comparisons with native tools on MCPMark pair the first run only, and their intervals will be wider than for Haiku and Sonnet.
- MCP-Atlas held-out keyless set, all 19 servers, 25 tasks: raw JSON and flong 3 runs each; native tools 1 run (the first run of each task, done back to back with the other arms). In the Haiku and Sonnet cells above, both code-mode arms cost 68 to 90% less per run than native tools on this set. Two more native-tools runs would cost about $47 and leave that comparison unchanged. Comparisons with native tools on this set pair the first run only.
- Expected spend: about $90 with the judge, from the sizing run (about $120 before the MCPMark amendment).
- These cells are a replication on a third model, not confirmatory.

Predictions:

- O1. MCPMark: flong costs less than raw JSON per successful run. The interval may include zero.
- O2. MCP-Atlas, all servers: flong costs less than raw JSON per successful run (Haiku -23%, Sonnet -27% above). The 10-job sizing run showed flong 10% dearer per run on this set. The prediction follows the 449 Haiku and Sonnet episodes, not the 10 sizing jobs.
- O3. Success: no detectable difference between flong and raw JSON in either set (McNemar p > 0.05).
- O4. Both code-mode arms cost at least 50% less than native tools per run in both sets.
- O5. flong programs read fewer description characters than raw JSON programs in both sets.

## Outcome of the Haiku and Sonnet runs (added after they ran)

1,593 scored episodes; spend $76.57 ($65.49 agent, $11.09 judge). 307 records ended in a harness error and were run again: 302 when an API key ran out of credit (7 of them partway through an episode, after $0.17 of spending), 5 when an MCP server closed its connection at setup. Every scored record carries flong c098135. Per-task tools = `atlas`; all 19 servers = `atlas-all`.

flong against raw JSON, cost per successful run unless stated:

| | MCPMark, Haiku | MCPMark, Sonnet | Atlas all, Haiku | Atlas all, Sonnet | Atlas per-task, Haiku |
| --- | --- | --- | --- | --- | --- |
| Per success | +1.3% [-8.5%, +12.7%] | -10.1% [-16.5%, -3.2%] | -22.9% [-31.4%, -12.0%] | -32.5% [-46.8%, -13.9%] | -8.3% [-22.0%, +8.7%] |
| Holm-adjusted p | 0.83 | 0.006 | 0.0004 | 0.0002 | 0.31 |
| Per run | +2.9% [-4.0%, +11.0%] | -6.2% [-10.2%, -2.4%] | -24.9% [-32.3%, -15.5%] | -29.5% [-44.4%, -9.4%] | -5.7% [-16.7%, +7.3%] |
| Geometric mean of per-task ratios | -0.5% [-4.8%, +4.3%] | -8.3% [-11.8%, -4.7%] | -21.5% [-29.9%, -11.3%] | -18.6% [-28.9%, -7.7%] | -6.0% [-14.6%, +4.0%] |
| Tasks where flong is cheaper | 29 of 51 | 41 of 51 | 18 of 25 | 16 of 25 | 15 of 25 |
| Passes: tools / raw / flong | 115 / 127 / 129 of 153 | 133 / 138 / 144 of 153 | 46 / 40 / 39 of 75 | 49 / 45 / 47 of 75 | 36 / 35 / 36 of 75 |
| McNemar p, flong vs raw | 0.82 | 0.15 | 1.00 | 0.69 | 1.00 |
| Description characters read per episode: raw / flong | 5,793 / 1,834 | 2,549 / 1,312 | 11,024 / 2,798 | 3,973 / 1,003 | 7,182 / 2,386 |
| Cost per run vs native tools: raw / flong | -52.1% / -50.7% | -63.3% / -65.5% | -68.1% / -76.1% | -85.6% / -89.8% | -65.0% / -67.0% |

95% intervals resample whole tasks (10,000 draws). Description characters are read with the workspace tool or by programs that open a description file (analysis/mechanism.py, per model).

- P1 fails. On MCPMark with Haiku, flong and raw JSON cost the same: +1.3% per successful run, the geometric mean -0.5%, flong cheaper on 29 of 51 tasks.
- P2 holds: -22.9% [-31.4%, -12.0%] on MCP-Atlas with all servers (pilot 6: -19.5% per run for the earlier build, -21.4% for its successor).
- P3 holds on MCP-Atlas with all servers (Sonnet -32.5%). On MCPMark, flong is cheaper with Sonnet (-10.1%, Holm p = 0.006) and level with Haiku, so as written the directions differ there.
- P3's Sonnet figure leans on one task (`68993ef3cf3e953b8ab83fbb`). Raw JSON's three runs there cost $0.08, $0.24 and $0.37, flong's $0.06 to $0.09. The dearest raw run took 44 turns and 44 minutes: after the Met Museum's search failed, its programs called `get-museum-object` 418,309 times, scanning object numbers. Without that task, flong against raw JSON with Sonnet is -22.6% [-33.4%, -11.1%].
- P4 holds. No cell shows a success difference between flong and raw JSON (McNemar p from 0.15 to 1.00). flong passed as many runs or more in four of five cells.
- P5 fails for Haiku and holds for Sonnet. analysis/discovery.py counts results reporting a missing tool name (including errors a program caught) in flong episodes at 0.33 per episode with per-task tools and 0.35 with all servers for Haiku, and 0.17 for Sonnet with all servers. The same script now gives 0.53 and 0.80 for pilot 6's flong-next; the plan quoted 0.51 and 0.76. The remaining misses are names chosen by meaning that spell no tool: `search`, `search_collection`, `search_articles`, `fetch_content`, `whois`. Each error lists the server's tools, and Haiku read no description after a miss (0.00 per episode in both conditions). Counting only errors that failed a program (analysis/failures.py), flong's rate with each task's tools is 0.31 against raw JSON's 0.23; raw JSON programs often caught the error for a tool the task does not enable.
- P6 holds. flong programs met seven schema validation errors in 531 episodes: a required argument left out (`path` twice, `q`, `title`, `latitude`), a number given as null, and an object given for a path string. None concerns a default or a limit. Fetch results cut at the server's length limit: 13 for flong and 20 for raw JSON, over both MCP-Atlas conditions.
- P7 holds for the point estimates in every cell. On MCPMark with Haiku the intervals reach -33.5% (flong) and -34.9% (raw JSON), so 50% is not assured there.

Why MCPMark with Haiku shows no saving:

- MCPMark tasks use one server. Its description is a small part of an episode: with raw JSON, 5,800 characters, roughly 1,500 to 2,000 tokens, of the 19,000 tokens written to the cache.
- Output is half the cost of a Haiku MCPMark episode (50% raw, 51% flong), and flong did not change it (6,567 against 6,280 output tokens).
- Characters re-read by later turns: on the median task flong re-read 14,400 fewer than raw JSON and fewer on 33 of 51 tasks. The mean went the other way (+9,500) because of a few long searches. In one run of `filesystem/votenet/debugging`, Haiku with flong read every file of a 50-file codebase over 35 turns and never found the bug; a raw JSON run of the same task searched for 18 turns. These searches follow the task, not the client.
- With Sonnet on MCPMark, flong episodes took fewer turns (5.1 against 5.8; PostgreSQL 4.7 against 5.7), and output and cache writes fell with them.

Other observations:

- Reading before calling (analysis/discovery.py): with raw JSON, Sonnet read `tools.json` before its first call in 5% of MCPMark episodes and read it after a failure instead (0.35 per episode); with flong it read the index first in 47% and almost never after a failure. Haiku on MCPMark: 33% against 54%. With all MCP-Atlas servers the arms read before calling at similar rates.
- Failed programs: with Sonnet on MCPMark, raw JSON programs failed 1.22 times per episode and flong programs 0.66 times. Raw JSON programs failed on a PostgreSQL tool `query`, which does not exist, 53 times in the 63 PostgreSQL episodes (flong 11); tried to load `tools.json` from code with `require`, `Deno` or `Bun` 28 times (flong 3); and failed on "Cannot read properties of undefined" 29 times (flong 12).
- Haiku's long-prompt tier: Haiku 5.5 costs five times as much for prompts above 100K tokens, which the harness does not apply. analysis/longctx.py estimates that 5 to 8% of Haiku's native-tools requests cross it, against 2 of 4,930 code-mode requests (one flong MCPMark episode, +1.9% for that arm). Priced at that tier, native tools would cost 1.9 to 3.9 times as much on Haiku; flong against raw JSON moves by at most 2 points.
- Program calls are not limited: the benchmarks' limits count the model's own tool uses. The 418,309-call run above is the only one over 1,212.

- Native tools passed more runs than either code-mode arm on MCP-Atlas with all servers (Haiku 46 against 40 and 39; Sonnet 49 against 45 and 47), and fewer on MCPMark (Haiku 115 against 127 and 129; Sonnet 133 against 138 and 144). McNemar p for flong against native tools: 0.020 and 0.027 on MCPMark (flong passes more), 0.12 and 0.50 on MCP-Atlas.
- No episode hit the turn or tool-call limit.

Pilot data are not confirmatory. MCPMark's 51 tasks were fresh for this build, and they confirm a saving with Sonnet only. The 25 MCP-Atlas tasks shaped PRs #49 and #50 and are now spent; a confirmatory run needs new held-out tasks and the sample sizes in PROTOCOL.md.

## Outcome of the Opus runs (added after they ran)

532 scored episodes: MCPMark 357, MCP-Atlas with all servers 175. Spend $86.86 ($83.84 agent, $3.03 judge). One record ended in a harness error and was run again: the PostgreSQL MCP server closed its connection ("permission denied") during `postgres/lego/database_security_policies`, a task that changes roles and permissions. Every scored record carries flong c098135. Native tools ran once per task, so comparisons with it pair the first run only.

| | MCPMark | MCP-Atlas, all servers |
| --- | --- | --- |
| Per success, flong vs raw JSON | -11.8% [-17.0%, -6.3%] | -8.9% [-18.0%, +1.2%] |
| Holm-adjusted p | < 0.001 | 0.083 |
| Per run | -13.7% [-18.1%, -8.9%] | -14.0% [-21.4%, -6.7%] |
| Geometric mean of per-task ratios | -16.4% [-20.4%, -12.4%] | -14.6% [-21.7%, -7.2%] |
| Tasks where flong is cheaper | 44 of 51 | 18 of 25 |
| Passes: tools (1 run) / raw / flong | 50 of 51 / 144 / 141 of 153 | 19 of 25 / 54 / 51 of 75 |
| McNemar p, flong vs raw | 0.45 | 0.38 |
| Description characters read per episode: raw / flong | 7,205 / 2,406 | 5,766 / 2,448 |
| Cost per run vs native tools, first runs: raw / flong | -58.5% / -65.3% | -80.2% / -83.3% |

- O1 holds: -11.8% [-17.0%, -6.3%], Holm p < 0.001.
- O2 holds in direction only: -8.9% per successful run, with an interval reaching +1.2% (p = 0.08). Per run (-14.0%) and per task (-14.6%) the intervals exclude zero. flong passed 3 fewer runs (51 against 54, McNemar p = 0.38), which shrinks the per-success saving.
- O3 holds: McNemar p = 0.45 and 0.38.
- O4 holds for the point estimates. On MCPMark the intervals reach -25.1% (raw JSON) and -37.8% (flong).
- O5 holds in both sets.

Mechanism (analysis/bridge.py, analysis/failures.py, analysis/discovery.py):

- Opus read a description before its first call to a server in most episodes (MCPMark: 82% raw JSON, 90% flong) and almost never called a tool name the server lacks (MCPMark 0 in both arms; MCP-Atlas 0.05 and 0.01 per episode).
- Reading descriptions fell from 9.6% to 3.7% of cost on MCPMark and from 9.5% to 4.6% on MCP-Atlas: 47% and 40% of the saving.
- Failed programs fell from 0.19 to 0.07 per episode on MCPMark and from 1.19 to 1.08 on MCP-Atlas. Programs failing on "Cannot read properties of undefined" fell from 0.05 to 0 and from 0.17 to 0.01; programs trying to read a file from code, on MCP-Atlas, from 0.15 to 0.05.
- Native tools passed 50 of 51 MCPMark tasks in its single run, against 48 (raw JSON) and 45 (flong) in their first runs; McNemar p = 0.06 for flong against native tools.
