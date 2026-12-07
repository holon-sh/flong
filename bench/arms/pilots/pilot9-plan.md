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

## Amendment 3: the run stops here (6 December 2026)

The account stayed without credit, and the run ended with the Haiku episodes listed in amendment 2. No Sonnet or Opus episode ran, and the second judge did not run. The stop was set by the budget, not by any result: no analysis of this run's records had been run when it was decided.

What was analysed, and how it departs from the plan:
- **Complete groups only.** Only (task, run) groups in which all four arms were scored are analysed (`analysis/complete_groups.py`), so the arms see the same tasks and runs:

  | Set | Complete groups | Tasks | Runs per task | Scored records left out |
  | --- | --- | --- | --- | --- |
  | MCPMark | 128 | 51 | 2 to 3 | 7 |
  | MCP-Atlas, all servers | 34 | 25 | 1 to 2 | 6 |
  | MCP-Atlas, each task's tools | 48 | 25 | 1 to 2 | 2 |

- **Arm positions are not balanced.** Rotation within a task balances positions only over complete sets of runs.
- **Sensitivity checks.** `analysis/sensitivity.py` was written after the plan but before any analysis. It was also run on pilot 7 (`results/pilot-v7*/sensitivity.json`).

Outputs: `results/pilot-v9/analysis/` (compare, sensitivity, bridge, failures).

## Outcomes (Haiku 5.5 only)

Cost per successful run, flong against raw JSON (billed price, 95% intervals over tasks):

| Set | Change | p | Brevity | Typing | Interaction |
| --- | --- | --- | --- | --- | --- |
| MCPMark | -3.0% (-13.1, +9.3) | 0.60 | -3.2% (-6.6, +0.6) | -6.1% (-9.7, -2.5) | -5.3% (-17.8, +5.4) |
| MCP-Atlas, all servers | -12.7% (-43.1, +45.3) | 0.56 | -6.2% (-18.9, +8.4) | -4.1% (-18.0, +10.5) | +23.4% (-9.3, +67.3) |
| MCP-Atlas, each task's tools | -18.2% (-33.6, -2.4) | 0.02 | -14.9% (-22.6, -6.8) | +4.9% (-2.5, +15.3) | -11.8% (-25.6, +3.4) |

The brevity, typing and interaction columns are the 2x2 effects, each the geometric mean over tasks of the per-run cost ratio.

Predictions:
- **M1 (Haiku part): supported.** On MCPMark there is no detectable difference: -3.0%, p = 0.60. The Sonnet and Opus parts were not tested.
- **M2 (Haiku part): not supported.** The point estimate is a saving (-12.7%), but the interval spans zero with 34 groups. The Sonnet and Opus parts were not tested.
- **M3 (Haiku part): not supported.** Brevity with all servers is -6.2%, with an interval spanning zero. Brevity is a saving with each task's tools (-14.9%, interval excludes zero), which M3 did not predict.
- **M4 (Haiku part): consistent but not established.** With all servers, the typing estimate (-4.1%) is smaller than the brevity estimate (-6.2%), but neither is distinguishable from zero. On MCPMark, typing (-6.1%, interval excludes zero) is larger than brevity (-3.2%).
- **M5 (Haiku): supported.** On MCPMark, flong programs failed 1.04 times per episode and raw-compact programs 1.34 times.
- **M6: supported.** No cell shows a detectable difference in success between flong and raw JSON: McNemar p = 0.24, 1.0 and 0.69.
- **M7: supported.** The call limit refused a call in 1 of 855 scored episodes (0.12%).

Sensitivity (`analysis/sensitivity.py`):
- **Leave one task out.** No task changes the direction of any estimate. The ranges are -5.8 to -1.1% (MCPMark), -23.4 to -4.9% (all servers) and -21.3 to -13.8% (each task's tools).
- **Flat price.** The flat price gives the same estimates.
- **The call limit.** Removing the one episode it stopped changes nothing.
- **The 9 runnable MCP-Atlas tasks.** The estimates are -31.7% (-65.8, +16.8) with all servers and -16.1% (-38.3, +12.9) with each task's tools.
- **Pilot 7 on the 9 runnable tasks.** The MCP-Atlas savings shrink from -22.9% to -10.5% (Haiku) and from -32.5% to -10.4% (Sonnet). Both intervals then include zero. Opus is -11.7% (-19.3, -1.5) on these tasks, against -8.9% on all 25.

## Amendment 4: the run resumes (6 December 2026, 2026-12-06T17:20:20Z, before any further episode)

New credit ($200) arrived after amendment 3. The run resumes with the plan's original cells, and nothing else changes in what is measured:

| Set | Models and runs |
| --- | --- |
| MCPMark | Haiku x 5; Sonnet x 3; Opus x 3 |
| MCP-Atlas, all servers | Haiku x 5; Sonnet x 3; Opus x 3 |
| MCP-Atlas, each task's tools | Haiku x 5 |

Scored episodes are kept, and harness errors run again.

**The interim look.** The Haiku analysis in amendment 3 was run and reported before this decision. The decision follows the credit, not that result: the cells are those the plan fixed, and the Haiku cells run to the planned five runs. The final analysis uses every run. The interim numbers stay on record.

**Confirmatory cells.** They are again the three MCPMark cells, Holm-corrected across the three models, as the plan had them before amendment 2. Predictions M1 to M7 apply as written.

**Cost measures, which change no measurement:**
- **Batched judge.** MCP-Atlas answers are graded after their episodes, through the Message Batches API. The model (Sonnet 5.5), prompt and schema are unchanged; the price is half. The runner leaves records ungraded (`ATLAS_DEFER_JUDGE=1`), and `src/judge-batch.mts` grades them. A claim still ungraded after three tries leaves its record pending, not failed. The second judge (`src/judge-second.mts`) is batched the same way. A check regraded 4 answers through a batch and matched all 4 earlier grades.
- **Spend guard.** No new (model, task, run) job starts once the agent cost recorded since this amendment reaches $180 (`BUDGET_USD`, `BUDGET_SINCE=2026-12-06T17:20:20Z`). That leaves about $20 for the judges. If the guard stops a set early, the analysis keeps to complete groups and the report names the cells that are incomplete.
- **Order.** Sonnet and Opus are interleaved by run (run 1 of both, then run 2, then run 3). A stop for budget would then cut the last run, not a whole model.

**Corrections to the analysis, from a review of amendment 3:**
- **Failed programs.** `failed_programs` was added to `analysis/failures.py` after this run's first episodes (commit 4ff1045, 14:14 UTC, against the first record at 13:57). M5 and the failure tables therefore use the registered measure, `failed`. `failed_programs` is reported only as an added measure.
- **Arm positions.** In the interim MCP-Atlas groups, raw JSON and flong never ran second, and the two new arms never ran last. The interaction contrast splits the arms the same way, so it cannot be separated from position there. Five Haiku runs give every arm every position. With three runs (Sonnet, Opus) they do not, so the report states the position balance of every cell whose 2x2 it reports.

## Amendment 5: a cross-family judge (6 December 2026, before any answer is graded for analysis)

Sonnet 5.5 remains the primary judge, as the plan fixed. The planned second judge, Opus 5.5, is the same model family, so it measures judge noise but not a family bias. A second check is added: Gemini 3.1 Pro (`gemini-3.1-pro-preview`), the judge MCP-Atlas itself uses.

How it runs:
- **Settings.** The prompt and schema are the Claude judge's. Generation settings are the default, with JSON output.
- **Batches.** Requests go through the Gemini API's batch mode (`src/judge-gemini.mts`), at half price.
- **What is graded, in order:**
  1. The 20% sample drawn for the second judge (seed 9, share 0.2, `src/judge-second.mts`).
  2. Every other MCP-Atlas answer of this run (`--then-all`), within a $22 spend limit (`--cap 22`). The estimate is about $18 at $0.003 per claim.

  The sample comes first, so a limit cuts only the extra answers.

Reported, in addition to the plan's second-judge measures:
- Pass/fail agreement with Sonnet and with Opus on the sample (percent and Cohen's kappa).
- The primary comparison and the 2x2 recomputed with Gemini's grades for every answer it graded, as a sensitivity analysis.

**Code test.** Before this amendment, 3 interim answers were graded with Gemini to test the code ($0.03). All three matched Sonnet's grades. They are graded again in the run above, and the test is not analysed.

## Amendment 6: the run stops at the end of the current round (6 December 2026, before any analysis of Sonnet or Opus records)

The traces suggest changes to flong (see `analysis/why_fail.py` and `analysis/fail_taxonomy.py`, exploratory). The remaining budget goes to developing and testing those changes, and then to a new pre-registered run of the changed flong on tasks it was not developed on.

This run therefore stops when the round in progress is complete:

| Set | Ends with |
| --- | --- |
| MCPMark | Haiku x 5; Sonnet x 1; Opus x 1 |
| MCP-Atlas, all servers | Haiku x 5 |
| MCP-Atlas, each task's tools | Haiku x 5 (already complete) |

MCP-Atlas runs no Sonnet or Opus.

**What decided it.** The redirected budget, not a result. No Sonnet or Opus record of this run has been analysed. The Haiku records were analysed in amendment 3 (interim) and in the exploratory failure analysis.

**Episodes left out.** Any started after a set's last complete round are not analysed, and the report counts them.

**What changes in the analysis:**
- With one run of Sonnet and Opus, those cells are reported as exploratory, with intervals over the 51 tasks.
- The confirmatory test stays the three MCPMark cells, flong against raw JSON in cost per successful run, Holm-corrected across the three models, now with one run for Sonnet and Opus.
- Haiku has all five runs on every set, so every arm held every position.

**Judges.** Unchanged: the Sonnet judge, the Opus second judge on the 20% sample, and Gemini 3.1 Pro on the sample and then the rest. They apply to the Haiku MCP-Atlas answers, the only MCP-Atlas answers this run has.

**Analysis correction (from the review).** `analysis/compare.py` counted only turn and tool-call limits in its limit column, not episodes stopped by the per-turn output-token limit (`max_tokens`). It now counts all three. Across every run, five scored episodes stopped that way, all in the native-tools arm (two in pilot 7, three in pilot 2). No code-mode episode reached any limit, so no comparison in this run changes. `analysis/paper.py` had the same omission and is fixed the same way.

## Final outcomes (all runs up to amendment 6's stopping point)

Complete groups:
- MCPMark: Haiku 255 (51 tasks x 5 runs), Sonnet 51 and Opus 51 (1 run each);
- MCP-Atlas: 125 Haiku groups on each set (25 tasks x 5 runs).

No harness error remains. Outputs: `analysis/compare.py --cost costUsdTiered` and `analysis/sensitivity.py`, run on `analysis/complete_groups.py` output.

**Primary.** flong against raw JSON, cost per successful run (billed):

| Set | Model | Change | Holm-corrected p |
| --- | --- | --- | --- |
| MCPMark | Haiku | -10.4% (-16.2, -3.7) | 0.006 |
| MCPMark | Sonnet, 1 run | -9.5% (-19.5, +4.1) | 0.15 |
| MCPMark | Opus, 1 run | -15.2% (-19.3, -10.7) | < 0.001 |
| MCP-Atlas, all servers | Haiku | -22.5% (-36.6, -7.7) | |
| MCP-Atlas, each task's tools | Haiku | -11.7% (-21.3, -4.2) | |

**The 2x2.** Cost per run, geometric mean over tasks:

| Set | Model | Brevity | Typing | Interaction |
| --- | --- | --- | --- | --- |
| MCPMark | Haiku | -4.2% (-6.9, -1.3) | -5.9% (-9.2, -2.9) | -0.6% |
| MCPMark | Sonnet | -6.9% (-13.7, -0.2) | -2.7% (-7.8, +3.0) | |
| MCPMark | Opus | -13.7% (-17.2, -10.0) | -5.2% (-8.1, -2.2) | -7.9% (-14.3, -1.2) |
| All servers | Haiku | -13.5% (-20.1, -6.6) | -9.4% (-15.1, -3.4) | +23.5% (+6.8, +44.8) |
| Each task's tools | Haiku | -12.4% (-19.1, -5.2) | +5.9% (-1.2, +14.3) | |

**Sensitivity:**
- Leave one task out changes no sign.
- The flat price gives the same estimates.
- On the 9 runnable tasks: all servers -21.3% (-34.2, -7.8); each task's tools -10.8% (-20.8, -0.8).
- Haiku MCPMark by run: no difference in runs 1 and 2, -9% to -25% in runs 3 to 5. The swing comes from pass counts and a few costly episodes; turns, tokens and cache use did not change between the periods before and after the credit stop.

**Judges.**
- **Gemini 3.1 Pro** (cross-family, `results/pilot-v9/judge-gemini.jsonl`) graded all 1,000 MCP-Atlas answers for $10.02. On the pre-registered 20% sample it agreed with the Sonnet judge on 196 of 200 pass/fail calls (98%, kappa 0.96). With Gemini's grades for every answer (`analysis/judge_sensitivity.py`), flong against raw JSON, cost per successful run, is -20.2% (-30.4, -7.9) on all servers and -15.8% (-26.1, -7.6) with each task's tools, against -22.5% and -11.7% with the Sonnet judge.
- **Opus 5.5** (`results/pilot-v9/judge-second.jsonl`, $3.27 batched) graded the same sample: 193 of 200 pass/fail calls agree (96.5%, kappa 0.93), and flong against raw JSON keeps its direction in both sets. Its batch finished after the first write-up and was collected from the API without sending it again.

**Added check (after the data, while writing the paper): the shared prompt cache.** `flong` and `flong-full` get identical instructions, so they shared cached prompt prefixes across episodes; each JSON arm had its own. On the first request, MCPMark `flong` wrote 700 to 860 tokens of the prefix to the cache, `flong-full` about 1,100, `raw` and `raw-compact` about 1,900 (MCP-Atlas: about 500 against 1,000). Pilot 10 found the same artifact; `analysis/prefix_sensitivity.py` leaves the first request's input side, which holds no descriptions, out. Corrected (`--json`, complete groups):

| Set | Model | flong vs raw, per success | Brevity | Typing | Interaction |
| --- | --- | --- | --- | --- | --- |
| MCPMark | Haiku | -8.9% (-15.1, -1.9) | -4.3% (-7.0, -1.4) | -3.9% (-7.5, -0.7) | -0.3% |
| MCPMark | Sonnet | -3.9% (-14.7, +10.9) | -6.7% (-13.8, +0.6) | +3.7% (-2.2, +10.3) | +5.3% |
| MCPMark | Opus | -11.7% (-16.4, -7.0) | -14.2% (-17.9, -10.3) | -0.9% (-4.2, +2.5) | -7.1% (-13.6, -0.2) |
| All servers | Haiku | -21.7% (-35.9, -6.7) | -14.4% (-21.0, -7.6) | -7.2% (-13.0, -1.0) | +23.4% (+5.3, +46.9) |
| Each task's tools | Haiku | -10.2% (-19.8, -2.5) | -13.1% (-20.0, -5.5) | +9.5% (+2.0, +18.3) | -2.3% |

Brevity barely changes. Typing shrinks: it saves with Haiku on MCPMark and all servers, nothing detectable with Sonnet or Opus, and costs more with each task's own tools. No prediction's outcome changes.

**Predictions:**
- **M1.** Opus met (-15.2%, p_H < 0.001). Sonnet not met (-9.5%, 1 run, p_H = 0.15). Haiku not met: the prediction was no difference, and flong cost 10.4% less (p_H = 0.006).
- **M2 (Haiku): met,** -22.5% (-36.6, -7.7).
- **M3 (Haiku): met,** brevity -13.5% (-20.1, -6.6).
- **M4 (Haiku): met,** typing -9.4% against brevity -13.5%.
- **M5: met for Haiku and Sonnet, not for Opus.** On the registered measure, failed calls per episode, flong against compact JSON were 1.27 / 1.51 for Haiku, 0.67 / 0.86 for Sonnet and 0.12 / 0.04 for Opus.
- **M6: met,** McNemar p from 0.58 to 1.0.
- **M7: met,** 3 of 2,463 scored episodes (0.12%).
