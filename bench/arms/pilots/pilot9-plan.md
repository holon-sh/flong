# Pilot 9, the main run: a frozen flong, a 2x2 of description length and typing, more runs (written before it runs)

## Why this run

Pilots 1 to 8 each shaped the next flong build. This run freezes the build, harness and analysis before it starts. It separates the two things flong changes, and it runs each task often enough for the protocol's precision.

## What is tested

flong at main 41b74be, binary sha256 fcc006a5d24f (records carry 1178f60, the last commit that changed flong's source). Its TypeScript output is byte-identical to pilot 7's build (c098135) on all 20 servers in `fixtures/servers/`, so pilot 7's TypeScript results describe this build.

Four code-mode arms, in the same jobs, with the same task text, sandbox, relay, limits and environment paragraph except where noted:

| Arm | Client | What the workspace describes | Length, 20 servers |
| --- | --- | --- | --- |
| `raw` | `callTool(name, args)` | `tools.json`: the tools/list result | 130,475 characters (1.00) |
| `raw-compact` | `callTool(name, args)` | `tools.json`: one line per tool with its name, its description's first sentence, and its arguments' types and facts. These are the facts flong's index states, as JSON. | 30,231 (0.23) |
| `flong-full` | flong's client | `index.d.mts`: flong's index followed by `client.d.mts`'s full documentation | 144,415 (1.11) |
| `flong` | flong's client | `index.d.mts`: flong's compact index | 38,060 (0.29) |

The two factors:
- Description length: full (`raw`, `flong-full`) against short (`raw-compact`, `flong`).
- Typing: JSON and `callTool` (`raw`, `raw-compact`) against flong's client: declarations, named methods, name resolution, and errors that list the tools (`flong-full`, `flong`).

Native tools are not run again. Pilots 6 and 7 found code mode 51 to 90% cheaper per run in every cell, and those results stay in the report.

## Tasks, models and runs

| Set | Tasks | Status | Models and runs |
| --- | --- | --- | --- |
| MCPMark, Filesystem and PostgreSQL | 51 | No flong change was designed from MCPMark transcripts. Pilots ran these tasks, so they are not unseen. | Haiku 5.5 x 5; Sonnet 5.5 x 3; Opus 5.5 x 3 |
| MCP-Atlas held-out keyless set, all 19 servers | 25 | Replication: transcripts of these tasks shaped PRs #49 and #50 | Haiku x 5; Sonnet x 3; Opus x 3 |
| MCP-Atlas held-out keyless set, each task's tools | 25 | Replication, as above | Haiku x 5 |

3,844 episodes. Estimated spend about $180 with the judge, from pilot 7's per-episode costs: Haiku about $26, Sonnet about $42, Opus about $111.

## Settings

As pilot 7 and PROTOCOL.md: effort medium, summarized thinking, prompt caching, the benchmarks' limits and graders, and the MCP-Atlas judge (Claude Sonnet 5.5). Arm order rotates within each task. With four arms, five runs give each arm every position at least once; three runs do not. Two settings are new in this run:

- The call limit from pilot 8: at most 5,000 MCP calls per episode.
- Each record holds every request's token usage (`perTurn`) and its billed cost (`costUsdTiered`), which applies Haiku 5.5's fivefold price for prompts above 100,000 tokens.

## Measures and analysis

Code: `analysis/compare.py --cost costUsdTiered`, `bridge.py`, `failures.py` and `discovery.py` at the commit of this plan.

- Primary measure: cost per successful run, billed (`costUsdTiered`), flong against raw JSON, per set and model.
- Confirmatory cells: the three MCPMark cells, Holm-corrected across the three models. The MCP-Atlas cells are reported as replication.
- The 2x2, per set and model, each the mean over tasks of log cost ratios, with 95% intervals over tasks:
  - brevity (short against full, averaged over typing);
  - typing (flong's client against JSON, averaged over length);
  - their interaction.
- Also reported, as in pilot 7:
  - every pairwise comparison of the four arms;
  - cost per run and the geometric mean of per-task ratios;
  - tasks cheaper, and McNemar tests on success;
  - tokens, turns and time.
- Mechanism:
  - description characters read;
  - failed programs and their kinds;
  - tool-name errors;
  - reading before calling;
  - cost by turn, from `perTurn`.
- Sensitivity, specified now:
  - the primary comparison with each task left out in turn (range);
  - without episodes stopped by the call limit;
  - at the flat price (`costUsd`);
  - on the 9 MCP-Atlas tasks that `atlas/prepare.py` marks runnable: their reference trajectory uses no tool broken in this network (688ba1b3e95696e72dd93e8a, 68993ef3cf3e953b8ab83fd3, 6897a6002b64a8c831efa2fb, 686d2c79e1db37ea23ddd9fa, 689e0b1d9c8e2ac413c1f23b, 6897a6002b64a8c831efa317, 689e0b1d9c8e2ac413c1f202, 689cd6f8522029b7ad7b2026, 6896416f7b30e5d8ccd7c8c6).
- Judge:
  - Before the run, `src/judge-check.mts` runs on the 25 MCP-Atlas tasks with Sonnet 5.5 (the judge) and Opus 5.5.
  - After it, a random 20% of MCP-Atlas answers, drawn evenly from each arm, are graded again by Opus 5.5. Agreement (percent and Cohen's kappa) is reported, along with whether flong against raw JSON changes direction under the second judge.

## Predictions

- M1. MCPMark: flong costs less than raw JSON per successful run with Sonnet and with Opus, both intervals excluding zero after Holm correction. With Haiku there is no detectable difference.
- M2. MCP-Atlas with all servers: flong costs less than raw JSON per successful run with every model, and the Haiku and Sonnet intervals exclude zero.
- M3. Brevity: with all servers, the brevity effect is a saving for every model, with intervals excluding zero for Haiku and Sonnet.
- M4. Typing: with all servers, the typing effect is smaller in size than the brevity effect for every model.
- M5. On MCPMark, flong programs fail less often than raw-compact programs, per episode, with every model.
- M6. Success: no detectable difference between flong and raw JSON in any cell (McNemar p > 0.05).
- M7. The call limit refuses calls in under 1% of episodes.

## Judge check (run before any episode)

`src/judge-check.mts` on the 25 MCP-Atlas tasks, with Claude Sonnet 5.5 (the judge) and Claude Opus 5.5 (`results/judge-check-pilot9.json`, $3.02):
- Both judges passed every task's own claims (25 of 25) and failed every other task's claims (25 of 25).
- On claims with altered digits, Sonnet failed 18 of 21 and Opus 17 of 21. The misses are tasks whose claims rest mostly on words, not numbers.
- The two judges agreed on pass or fail for 70 of 71 items.

## Amendment 2: a smaller run, for budget (6 December 2026, before any analysis of this run's records)

The API account ran out of credit after these episodes were scored, all with Haiku 5.5:
- MCPMark: 519 of 1,020.
- MCP-Atlas, all servers: 142 of 500.
- MCP-Atlas, each task's tools: 194 of 500.

No analysis of this run's records had been run when the scope below was chosen. Only the runner's progress lines had been seen.

The run continues with less:

| Set | Models and runs | Change |
| --- | --- | --- |
| MCPMark | Haiku x 5 | Sonnet and Opus dropped |
| MCP-Atlas, all servers | Haiku x 5; Sonnet x 3 | Opus dropped |
| MCP-Atlas, each task's tools | Haiku x 5 | none |

The cells were chosen by cost. Sonnet runs on MCP-Atlas with all servers because that is where flong's index is shortest relative to the JSON, and where pilot 7's effect was largest. Estimated further spend is about $45: agents about $17, the judge about $16, and the second judge about $9.

What this changes:
- **Confirmatory cell.** The only one is MCPMark with Haiku, one test with no correction. M1 is tested for Haiku only ("no detectable difference"). Its Sonnet and Opus parts are not tested in this run, so pilot 7's MCPMark results for those models stay pilot results.
- **M2, M3 and M4** are tested for Haiku and Sonnet. Their Opus parts are not tested.
- **M5** is tested on MCPMark with Haiku only.
- **M6 and M7** apply to the cells that are run.
- **Records of dropped cells.** The 600 Sonnet and Opus records on MCP-Atlas with all servers that ended in harness errors during the Docker failure remain in `runs.jsonl` as harness errors. They are not analysed.
- **Judge failures.** A record is now a harness error when the judge could not grade a claim, for example when the account has no credit. MCP-Atlas counts such a claim as not fulfilled. One record had that happen when the credit ran out (Haiku, 689e0b1d9c8e2ac413c1f202, run 1, flong); it is marked and runs again. Pilots 1 to 8 had no such failures.
- **Second judge.** It runs as planned, with `src/judge-second.mts` (seed 9, share 0.2). For each set and model, every arm gets the same number of answers: 20% of the smallest arm's.
