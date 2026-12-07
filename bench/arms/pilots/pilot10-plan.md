# Pilot 10: why flong's client saves, one step at a time (written before any episode)

## Question

Pilots 7 and 9 found that flong's client costs less than raw JSON per successful run, and that shorter descriptions explain only part of the saving. This run asks what explains the rest. It adds flong's features to raw JSON one at a time, and it measures each feature's effect on cost and on the failures that the traces of pilots 7 and 9 showed (`analysis/why_fail.py`, `analysis/fail_taxonomy.py`).

## Arms: a ladder from raw JSON to flong

| Arm | What the agent gets | Added at this step |
| --- | --- | --- |
| `raw` | `callTool(name, args)`; `tools.json` is the server's tools/list result | (baseline: the MCP SDK's client) |
| `raw-compact` | as `raw`; `tools.json` lists one line per tool: name, first sentence, argument types and limits | shorter description |
| `raw-names` | as `raw-compact`, and `callTool` resolves near spellings and names the tools when a name is unknown | forgiving names |
| `flong` | flong's client at 41b74be (binary sha256 fcc006a5d24f, the build of pilots 7 and 9): `servers.<s>.<tool>(args)`, `index.d.mts` | typed client (declarations, named methods) |
| `flong-next` | flong's client at main e453404 (binary sha256 f71abc43d7d2) | MCP behaviour hints, and a declared result type for tools without an output schema |

Notes on the arms:
- **`raw-names` uses flong's own runtime, not a copy.** Names resolve exactly as in flong, and the unknown-name error has flong's exact text. The runtime file sits outside the workspace, so the agent sees only `tools.json`, as in `raw-compact`.
- **The result each arm returns:**
  - The raw arms return the MCP SDK's result as it is: its content blocks, and its structured content when the tool gives one.
  - flong's client returns a tool's structured content when the tool declares an output schema, and the MCP result otherwise.
  - An error result throws in every arm.
- **Index length.** Over the 20 servers of `fixtures/servers`, `flong-next`'s index is 52,026 characters against `flong`'s 38,060, which is 37% longer. About 45% of that growth is the hint tags. For servers that declare no hints, flong writes the MCP spec's defaults; for example, 93 Postgres and other tools are tagged `@destructiveHint` and `@openWorldHint`.

## Harness changes since pilot 9 (made before any pilot 10 episode)

Every change applies to every arm alike, unless it is part of an arm's client as described above. None of them touches a task, a grader, a limit or the judge.

1. **The raw arms return the SDK's full result** (`src/sandbox-child.mjs`). Pilots before 10 returned a tool's structured content alone when it had any. The instruction for the raw arms says so: "A call returns the tool's MCP result (its content blocks, and its structured content if it has any)". The flong arms keep their sentence.
2. **Three sandbox facts in the instructions, the same for every arm** (`src/agent.mts`). Each was checked in the sandbox:
   - how programs read the workspace (`const fs = await import("node:fs")`);
   - that programs run in Node.js with no network and no child processes;
   - that each program starts fresh.

   Pilots before 10 said only "and programs can too", and agents guessed Bun, Deno or `require` and reused variables from earlier programs.
3. **Unknown names on MCP-Atlas go to the server** (`src/bench-atlas.mts`). A name the server does not have now goes to the server, which answers in its own words. A real tool outside the task's set still gets "not enabled for this task". Before, every unknown name got "not enabled", a message of our own that only the raw arms saw.
4. **Arm order rotates across tasks** (`src/run.mts`): position = (task index + run) mod 5. Each arm holds each position about equally often within a run.
5. **Records carry the harness commit** (`harness`).

Absolute costs and failure counts are therefore not comparable with earlier pilots. Comparisons within pilot 10 are unaffected.

## Sets, models, runs

| Set | Tasks | Haiku 5.5 | Sonnet 5.5 |
| --- | --- | --- | --- |
| MCPMark, Filesystem and PostgreSQL | 51 (as pilots 7 and 9) | x 3 | x 2 |
| MCP-Atlas, all 19 keyless servers | 35: the 10 pilot and 25 held-out keyless tasks | x 3 | x 2 |

All five arms run in every cell, giving 2,150 episodes. Every task has been seen by earlier pilots, and flong's changes since 41b74be were informed by their traces. These cells are replications on seen tasks, not tests on unseen ones.

Opus is not part of this run. That was decided before any pilot 10 episode, for cost; a later run may add it.

## Stages and gates

| Stage | What | Estimate |
| --- | --- | --- |
| 0. Smoke test | 3 MCPMark and 3 MCP-Atlas tasks, Haiku, 1 run. Not analysed (`results/pilot-v10-smoke`). | ~$0.30 |
| 1. Haiku | Every task, x 3 | ~$7 agents |
| 2. Sonnet | Every task, x 2 | ~$34 agents |
| Judges | Sonnet 5.5 batched on every MCP-Atlas answer (~$7); Opus 5.5 batched on a 20% sample (seed 10, ~$3) | ~$10 |
| Gemini 3.1 Pro | Cross-family judge on every MCP-Atlas answer, only if Gemini credit is available | ~$10 |

Each stage starts only when the previous one passes its gate. A gate looks only at the following, never at which arm is cheaper or passes more:
1. The pipeline works:
   - every arm's workspace and instructions are as described (`/tmp` check script output kept in the stage log);
   - harness errors are under 2% of episodes;
   - MCP-Atlas answers grade in a batch.
2. The mean cost per episode is within 30% of the estimate for its model and set.

A spend guard stops new jobs once agent spend since this plan reaches $60 (`BUDGET_USD=60`, `BUDGET_SINCE` set to this plan's commit time). The number of runs is fixed. No run is added or removed on the basis of results.

## Measures and analysis

Code, fixed at this plan's commit:
- `analysis/complete_groups.py` (only (task, run) groups in which all five arms finished);
- `analysis/compare.py --cost costUsdTiered`;
- `analysis/sensitivity.py`;
- `analysis/why_fail.py` with `analysis/fail_taxonomy.py`;
- `analysis/discovery.py`.

What is reported:
- **Primary.** Cost per successful run (billed), `flong-next` against `raw`, per set and model. The confirmatory cells are MCPMark with Haiku and with Sonnet, Holm-corrected across the two.
- **The ladder.** Each step (raw → compact → names → flong → flong-next) as the geometric mean over tasks of the per-task cost-per-run ratio, with 95% intervals over tasks, and as cost per successful run.
- **Behaviour, per arm and episode.** Failed calls by kind:
  - wrong tool name;
  - misread result;
  - loading from code;
  - bad arguments;
  - wrong path;
  - tool failed.

  Also: successful description reads before the first call, turns, and description characters read.
- **Success.** McNemar tests for each step.
- **Sensitivity:**
  - leave one task out;
  - flat price;
  - the 9 runnable MCP-Atlas tasks;
  - Sonnet and Haiku judged by Gemini, where it runs.

## Predictions

- N1. MCPMark: `flong-next` costs less than `raw` per successful run with Haiku and with Sonnet, both intervals excluding zero after Holm correction.
- N2. The shorter description (`raw` → `raw-compact`) saves cost per run in every cell.
- N3. Forgiving names (`raw-compact` → `raw-names`) lower wrong-tool-name failures per episode in every cell.
- N4. The typed client (`raw-names` → `flong`) lowers misread-result failures per episode with Sonnet in both sets.
- N5. With the instruction fix, failed attempts to load files from code stay under 0.05 per episode in every arm and cell. In pilots 7 and 9 they were 0.02 to 0.36.
- N6. `flong-next` against `flong`: no detectable difference in cost per run in any cell. The longer index and the clearer result types may offset each other; the direction is not predicted.
- N7. No step shows a detectable difference in success (McNemar p > 0.05) in any cell.

## Amendment 1: a sandbox fix from the smoke test (before stage 1)

The smoke test (stage 0, `results/pilot-v10-smoke`, not analysed) found that programs could not list the workspace folder, `fs.readdirSync(".")`, in any arm. They could read files inside it.

**Cause.** This plan's own change for `raw-names`. Its copy of flong's runtime sat beside the workspace as `<workspace>.runtime`, and its read grant was a plain prefix match of the workspace's (`slot0` and `slot0.runtime`). With that grant present, Node 22's permission model refused the workspace folder itself. Checked directly with `node --permission`: the workspace grant alone works, and adding the prefix-sharing grant breaks it.

**Fix.**
- The runtime moves to `<parent>/runtime-<slot>`, a name that is not a prefix of the workspace's (`runtimeDir` in `src/servers.mts`).
- The workspace folder itself is also granted.

A check in the sandbox now lists the workspace, reads its files, and still refuses paths outside it. The `raw-names` client still resolves names and words unknown-name errors as before.

The smoke test runs again on the fixed harness (`results/pilot-v10-smoke2`, also not analysed) before stage 1 starts.

## Amendment 2: the stage 0 gate, and a measure split (before stage 1)

**The repeat smoke test** (`results/pilot-v10-smoke2`, not analysed) passed the gate:
- 30 episodes with no harness errors;
- every arm's client behaved as described;
- programs listed the workspace;
- MCP-Atlas answers graded in a batch (`results/pilot-v10-smoke`, $0.09);
- cost per episode matched expectations: on MCPMark, 0.95 times pilot 9's Haiku cost on the same three tasks; on MCP-Atlas, $0.0027 against the $0.0031 estimate.

**The measure split.** It holds two behaviours that the smoke test showed to be different, and it is decided before stage 1. The smoke test prompted the split; no outcome of the stages does.

The "loading from code" failures are now reported as two kinds:
- (a) **runtime guesses:** Bun, Deno, `require`, or the harness's own tools called from a program;
- (b) **reads outside the workspace:** a program opens the task's own files by absolute path, though the instructions say the servers manage them.

N5 applies to (a). Kind (b) is reported per arm without a prediction. In the repeat smoke test there were no runtime guesses, and 11 reads outside the workspace, 1 to 3 in each arm.

**Operational note (21:10 UTC, during stage 1).** To save time, stage 2 starts on each set as soon as that set's stage 1 ends and passes the gate. The gate checks are the same: harness errors under 2%, and cost per episode within 30% of the estimate. Their outcomes go to the stage log. Nothing about the order of results is looked at.

**Interim look (recorded before it was taken).** At the author's request, interim results of stage 1 (Haiku) were looked at during the run:
- MCPMark, close to complete;
- MCP-Atlas, cost per run only, since its answers were not yet graded.

Nothing in the plan changes because of it: the stages, runs, budget, analysis and predictions stay as written, and stage 2 continues as scheduled. The final analysis uses every run.

## Amendment 3: Sonnet runs four arms (before any Sonnet episode)

At the author's request, the Sonnet stage drops `flong`, the old build (41b74be). The study's interest is the current flong, `flong-next`. The decision came after the interim look above.

The comparisons it removes are not primary:
- old against new flong;
- forgiving names against the old flong.

Everything else stands:
- The primary comparison (`flong-next` against `raw`) is unchanged.
- So are the rungs raw → compact → names.
- For Sonnet, the last rung is names → `flong-next`. It combines the typed client with the new build's hints and result types.

Changes to the analysis and estimates:
- Sonnet's analysis uses complete groups of its four arms.
- Haiku keeps all five arms.
- The Sonnet estimate falls to about $27.

Before each set's gate, any Haiku episode that ended in a harness error runs again; there was one, on MCPMark.

## Outcomes (6 December 2026, after all episodes and grading)

Every planned episode was scored:
- MCPMark: Haiku 765, Sonnet 408;
- MCP-Atlas: Haiku 525, Sonnet 280.

One harness error, a Postgres server that lost its connection, was run again. Agent spend was $33.13, including the smoke tests; Sonnet grading of every MCP-Atlas answer cost $6.36 batched. Outputs are in `results/pilot-v10/analysis/`.

**Primary.** `flong-next` against `raw`, cost per successful run (billed), 95% intervals over tasks:

| Set | Haiku | Sonnet |
| --- | --- | --- |
| MCPMark (confirmatory) | -11.6% (-20.5, -3.6), Holm p = 0.004 | +7.6% (-0.9, +18.2), p = 0.08 |
| MCP-Atlas, all servers | -14.2% (-27.7, +2.8) | -4.7% (-18.2, +12.1) |

Success did not differ in any cell (McNemar p from 0.39 to 1.0).

**The ladder.** Cost per run, geometric mean over tasks. Haiku has five arms, Sonnet four.

| Step | MCPMark Haiku | MCPMark Sonnet | Atlas Haiku | Atlas Sonnet |
| --- | --- | --- | --- | --- |
| raw → compact | -6.6% (-14.7, +0.3) | -4.0% (-8.4, +0.5) | -14.5% (-23.0, -5.2) | -8.4% (-18.7, +3.1) |
| compact → names | -2.0% | -7.6% (-11.7, -3.0) | +6.5% | -11.1% (-19.3, -2.3) |
| names → flong | +1.8% | n/a | -8.4% (-16.9, +0.9) | n/a |
| flong → flong-next | -1.4% | n/a | +2.5% | n/a |
| names → flong-next | +0.4% | +21.2% (+14.9, +27.9) | -6.1% | +20.5% (+6.9, +35.1) |

**Added check (after the data): the shared prompt cache.**
- **The artifact.** `raw-compact` and `raw-names` get identical instructions, so they share cached prompt prefixes across episodes. They paid less for the first request's prefix: Sonnet on MCPMark wrote 1,409 and 593 tokens of it on the first turn, against 1,990 for `raw` and 1,986 for `flong-next`.
- **The same holds for `flong` and `flong-next`** (Haiku), which share the typed instructions: 1,659 and 345 tokens written.
- **The fix.** `analysis/prefix_sensitivity.py` leaves the first request's input side out.
- **What changes.** compact → names becomes -1.5% (MCPMark Sonnet) and -4.5% (Atlas Sonnet), not detectable. names → flong-next for Sonnet shrinks to +11.1% (+4.9, +17.5) and +9.1% (-4.4, +23.7).
- **The primary comparison, corrected.** Cost per successful run, MCPMark: Sonnet +8.5% (-0.5, +19.5), uncorrected +7.6%; Haiku -9.1% (-18.5, -0.5), uncorrected -11.6%. Atlas: Haiku -12.0%, Sonnet -5.2%. Per run (geometric mean), MCPMark Sonnet +8.4% (+2.6, +14.7) and Haiku -5.1% (-9.6, -0.4). With Sonnet `raw` and `flong-next` each have instructions of their own, so the estimate barely moves; with Haiku part of `flong-next`'s saving came from sharing with `flong`.

**Judges.**
- **Opus 5.5** (`results/pilot-v10/judge-second.jsonl`, $2.61 batched) graded the planned 20% sample, 161 answers (21 per arm with Haiku, 14 with Sonnet). It agreed with the Sonnet judge on 158 pass/fail calls (98.1%, kappa 0.96); `flong-next` against `raw` kept its direction with both models. Its batch finished after a container restart and was collected from the API without sending it again.
- **Gemini 3.1 Pro** (`results/pilot-v10/judge-gemini.jsonl`, $7.71 in all) graded the sample and then all 805 answers. A container restart stopped its first run after 7 batches; a resume (`--resume-batch`) collected those without sending them again, and sent only the rest ($1.93). On the sample it agreed with the Sonnet judge on 156 of 161 pass/fail calls (96.9%, kappa 0.93). With its grades for every answer (`analysis/judge_sensitivity.py`), `flong-next` against `raw`, cost per successful run, is -19.2% (-31.1, -5.5) with Haiku and -4.8% (-17.5, +10.8) with Sonnet, against -14.2% and -4.7% with the Sonnet judge: same direction, and Haiku's interval now excludes zero.

**Sensitivity (as planned).** Leave one task out never changes a sign: MCPMark Sonnet +4.7 to +9.2%, Haiku -12.4 to -7.9%. At the flat price (no long-prompt tier) Haiku's MCPMark estimate is -12.6%; the others are unchanged. On the 9 runnable MCP-Atlas tasks: Haiku -6.3%, Sonnet +11.3%, both intervals spanning zero.

**Predictions:**
- **N1: not met.** MCPMark with Haiku is met (-11.6%, p_H = 0.004). With Sonnet `flong-next` costs more, +7.6%.
- **N2: met in direction in all four cells.** Intervals exclude zero on MCP-Atlas with Haiku (-14.5%), and nearly so on MCPMark with Sonnet.
- **N3: not met.** Forgiving names lowered wrong-tool-name failures in 1 of 4 cells: MCP-Atlas with Haiku, 0.26 to 0.04 per episode, where wrong names are near spellings. On MCPMark the usual wrong name is a guess (`query`), not a near spelling.
- **N4: not met.** With Sonnet, misread results rose from `raw-names` to `flong-next`: MCPMark 0.01 to 0.08, Atlas 0.03 to 0.11. They are programs reading `r.content[0].text` from a filesystem tool whose structured result flong returns (`{content: string}`). The raw arms now return the SDK's full result, in which that code works.
- **N5: not met.** Runtime guesses stayed under 0.05 per episode for every flong arm and in most Haiku cells. Sonnet's raw arms did not: 0.22 to 0.31 per episode on MCPMark, mostly a probe added to a working program (`+ require?.name`) that makes it fail.
- **N6: met (Haiku).** `flong-next` against `flong`: -2.3% per run on MCPMark and +1.3% on MCP-Atlas (geometric mean -1.4% and +2.5%), neither detectable.
- **N7: met.** No step changed success detectably.

What the runs show, exploratory:
- **Raw JSON's misreads came from our old baseline.** With the raw arms returning the SDK's full result, Sonnet's raw JSON misreads fell to zero (pilot 7: 0.20 per episode), and flong's Sonnet advantage on MCPMark went with them.
- **flong still lowers wrong tool names** (Sonnet MCPMark 0.33 to 0.09), and Sonnet's runtime probes.
- **Sonnet reads flong's index more often.** Its first action read the description file in 43 of 102 MCPMark episodes with `flong-next`, against 7 with `raw`, 20 with `raw-compact` and 25 with `raw-names`. A first read returned about 3,400 characters with flong or raw JSON, 1,600 with the compact listings. Sonnet's `flong-next` episodes used 11% more tokens than its `raw` ones (30,355 against 27,255). That the reading outweighs the failures flong prevents is a likely reading, not a measured one: there is no Sonnet run of the old flong.

**Corrections (6 December, while writing the paper).** Three statements above were wrong in the first version of these outcomes and are corrected in place:
- It said the prompt-cache check leaves the primary comparison unaffected. That holds for Sonnet, not for Haiku, whose two flong arms share instructions.
- It said the flat price gives the same estimates. Haiku's MCPMark estimate moves from -11.6% to -12.6%.
- It said Sonnet opened 34 of 102 `flong-next` episodes, and 4 of 102 `raw` episodes, by reading the index. That count could not be reproduced from the transcripts. The counts above use a stated definition: the episode's first action reads the description file.
