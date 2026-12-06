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
- MCPMark, 51 tasks: native tools, raw JSON and flong, 3 runs each.
- MCP-Atlas held-out keyless set, all 19 servers, 25 tasks: raw JSON and flong 3 runs each; native tools 1 run (the first run of each task, done back to back with the other arms). In the Haiku and Sonnet cells above, both code-mode arms cost 68 to 90% less per run than native tools on this set. Two more native-tools runs would cost about $47 and leave that comparison unchanged. Comparisons with native tools on this set pair the first run only.
- Expected spend: about $120 with the judge, from the sizing run.
- These cells are a replication on a third model, not confirmatory.

Predictions:

- O1. MCPMark: flong costs less than raw JSON per successful run. The interval may include zero.
- O2. MCP-Atlas, all servers: flong costs less than raw JSON per successful run (Haiku -23%, Sonnet -27% above). The 10-job sizing run showed flong 10% dearer per run on this set. The prediction follows the 449 Haiku and Sonnet episodes, not the 10 sizing jobs.
- O3. Success: no detectable difference between flong and raw JSON in either set (McNemar p > 0.05).
- O4. Both code-mode arms cost at least 50% less than native tools per run in both sets.
- O5. flong programs read fewer description characters than raw JSON programs in both sets.
