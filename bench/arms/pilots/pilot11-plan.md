# Pilot 11: the whole design on one harness

Written and committed before any pilot 11 episode. Its purpose is to close the paper's limitations that a run can
close (all but "seen tasks", which needs new tasks). Each change below names the limitation it answers.

## Question

On the current harness (pilot 10's), with no prompt-cache sharing between arms and no broken tools:
1. Does flong's typed client cost less than raw JSON per successful run, for each of Haiku, Sonnet and Opus?
2. How much of any difference is a shorter description (brevity) and how much the typed client (typing)?
3. What do agents fail at in each arm, measured with a failure classifier checked by hand?
4. Does code mode still cost less than native tools on this harness (Haiku)?
5. Does flong's effect hold for a model outside the Claude family (Gemini 3.8 Flash, MCPMark)?

## What changes since pilot 10, and why

| Limitation in the paper | Change |
| --- | --- |
| Partial designs: the main run's Sonnet and Opus ran MCPMark only, once; pilot 10 had no Opus and no 2x2 | All three models run the full 2x2 on both sets |
| Harness versions: the 2x2 and the native-tools comparison ran on older harnesses | Everything runs on pilot 10's harness, including native tools (Haiku) |
| Prompt caching: arms with identical instructions shared cached prompt prefixes | Every arm's instructions differ: `flong-next-full` says its file holds each tool's documentation in full. A gate checks that no arm's first request reads a cached prefix |
| Broken tools: 16 of 35 keyless MCP-Atlas tasks reference a tool that fails in this network | MCP-Atlas uses the 19 tasks whose reference trajectory uses no broken tool |
| Exploratory mechanisms: failures sorted by an unchecked regex classifier | The classifier was checked by hand, revised once and checked again on a fresh sample (below); this plan freezes it and registers predictions about failure kinds |
| One model family | Gemini 3.8 Flash runs raw JSON against flong on MCPMark |
| Variance | Haiku runs five times; Sonnet twice, three times if the budget allows; Opus once |

### The broken tools, checked on 7 December

`src/probe-atlas-tools.mts` calls each tool `atlas/prepare.py` lists as broken, in this network (now unrestricted):
- DuckDuckGo search answers that its bot detection blocked the query.
- Wikipedia search gets HTTP 429 from Wikipedia, inside the container and from the host, with the server's own
  User-Agent or another, through the proxy or not: Wikipedia rate-limits this network's shared address.
- whois needs TCP port 43, which the network refuses.
- The weather server does not start.

None can be repaired from here, so the run uses the 19 tasks that need none of them:
689e0b1d9c8e2ac413c1f25c, 688ba1b3e95696e72dd93e8a, 689f4d693e212e8ef339071f, 68993ef3cf3e953b8ab83fa9,
68993ef3cf3e953b8ab83fd3, 686bdf0ca7f3bf48518a1738, 6897a6002b64a8c831efa2fb, 686d2c79e1db37ea23ddd9fa,
688ba1b3e95696e72dd93eaf, 689e0b1d9c8e2ac413c1f23b, 689f4d693e212e8ef3390740, 6897a6002b64a8c831efa317,
689e0b1d9c8e2ac413c1f202, 689cd6f8522029b7ad7b2017, 6897a6002b64a8c831efa30c, 689cd6f8522029b7ad7b2026,
6896416f7b30e5d8ccd7c8c6, 686d2c79e1db37ea23ddda26, 688706e2ca6b330849710721.

### The failure classifier, checked by hand

- **Version 1** (pilots 7 to 10): a seeded sample of pilot 10's failed calls, up to 10 per category (seed 11, 90 calls),
  read by the author against the error and the program (`results/pilot-v10/analysis/classifier-check-v1.jsonl`).
  76 of 90 agreed. Wrong tool name, bad arguments, runtime guess, outside workspace, wrong path and tool failed were
  10 of 10 each. Misread result was 6 of 10 (four were the program's own logic), syntax 6 of 10 (four were JSON
  parse failures on a tool's text), other 4 of 10.
- **Version 2** (`analysis/fail_taxonomy.py` as committed with this plan; `--v1` gives version 1):
  - a JSON parse failure is a misread result;
  - other TypeErrors count as misreads only when the program reads a result's envelope or parses JSON, and the
    rest are a new category, program error;
  - pydantic errors are bad arguments;
  - the harness's read tool refusing a path counts as outside workspace;
  - the harness's "unknown tool" counts as a wrong tool name;
  - a sub-count, envelope misreads, is a misread whose program reads `.content[0]` or maps over `.content`.
- **Version 2, checked on a fresh sample:** up to 8 per category (seed 12, 75 calls, disjoint from the first),
  shown in random order with the labels hidden, read the same way (`classifier-check-v2.jsonl`). 66 of 75 agreed
  (88%). Six categories were 8 of 8; misread result was 5 of 8; other 3 of 8, mostly git path errors. Of the 13
  envelope misreads in the two samples, the reader called 10 misreads.
- Version 2 is frozen for this pilot.

## Arms

| Arm | Models |
| --- | --- |
| `raw`: the server's `tools/list` JSON, `callTool`, the MCP SDK's result | all |
| `raw-compact`: one line per tool, `callTool` | Haiku, Sonnet, Opus |
| `flong-next-full`: flong's client (e453404) with every tool's full documentation in `index.d.mts` | Haiku, Sonnet, Opus |
| `flong-next`: flong's client (e453404) | all |
| `tools`: every tool as a native tool | Haiku |

flong is the e453404 build (binary sha256 f71abc43d7d2), as in pilot 10. The harness is pilot 10's, plus the
`flong-next-full` arm and the Gemini client below; every record carries the harness commit. Arm order rotates as in
pilot 10.

**Gemini.** `src/gemini-agent.mts` puts Gemini behind the one call the harness makes, so the episode loop, sandbox,
limits and grading are unchanged. Thinking level medium (Claude runs at effort medium). Price: the introductory
$0.75 / $3.75 per million input / output tokens, $0.075 cached, through 31 December 2026.

## Sets, models, runs

| Stage | Model | Sets | Arms | Runs |
| --- | --- | --- | --- | --- |
| 0, smoke | Haiku; Gemini | 2 MCPMark + 2 MCP-Atlas tasks; Gemini 2 MCPMark tasks | all of the model's | 1 |
| 1 | Haiku | MCPMark (51), MCP-Atlas runnable (19), all servers | 5 | 5 |
| 2 | Sonnet | both | 4 | 2 |
| 3 | Opus | both | 4 | 1 |
| 4 | Gemini 3.8 Flash | MCPMark | raw, flong-next | as the Gemini budget allows, up to 3 |
| 5 | Sonnet | both | 4 | a third run, only under the budget rule below |

MCP-Atlas runs every keyless server (the `atlas-all` variant) as in pilots 9 and 10.

## Budget and stopping

- **Claude agents:** `BUDGET_USD=70`, counted from this plan's commit time. Estimated: Haiku $13, Sonnet $23,
  Opus $32.
- **Judging:** batched Sonnet on every MCP-Atlas answer, about $6. An Opus second judge on a 20% sample
  (seed 11), about $1.
- **Stage 5** starts only if the recorded agent spend after stage 3 is at most $58, so that the pilot stays within
  $70.
- **Gemini agent:** at most $5. After the smoke test, the number of full MCPMark runs is
  floor(5 / (1.2 x the smoke test's cost per run)), at most 3. If that is 0, one run on 26 tasks drawn with seed 11.
- **Rule:** no stage stops, starts or changes for a result. Gates check only the pipeline and cost.

**Gates** (after stage 0, and after each stage's first 20 episodes):
- harness errors under 2%;
- cost per episode within 40% of the estimate;
- in every arm, the first request's cache reads average under 5% of its prompt (the prompt-cache design).

## Measures and analysis

As in pilot 10 unless stated otherwise.
- **Groups:** complete groups only.
- **Cost:** cost per successful run, as billed (`costUsdTiered`). 95% intervals over tasks, 10,000 bootstrap draws.
- **Primary:** `flong-next` against `raw` on MCPMark, Holm over the three Claude models.
- **The 2x2** (`raw`, `raw-compact`, `flong-next-full`, `flong-next`) for each model and set: brevity, typing and
  interaction, as geometric means of per-task cost ratios.
- **Native tools (Haiku):** `raw` and `flong-next` against `tools`, cost per successful run.
- **Success:** McNemar for each comparison.
- **Failure kinds:** classifier version 2, per episode, by arm, with envelope misreads.
- **Sensitivity:**
  - leave one task out;
  - flat price;
  - without the first request's input side (`analysis/prefix_sensitivity.py`), which should now change little;
  - the Opus second judge's agreement and kappa, and whether `flong-next` against `raw` keeps its direction.
- **Gemini:** `flong-next` against `raw`, cost per successful run and per run, and failure kinds. Exploratory: one
  model, few runs.

## Predictions

| | Prediction | From |
| --- | --- | --- |
| L1 | MCPMark, Haiku: `flong-next` costs less than `raw` per successful run, Holm p < 0.05 | pilot 10, -11.6% (corrected -9.1%) |
| L2 | MCPMark, Sonnet: `flong-next` does not cost less than `raw`; point estimate at or above zero | pilot 10, +7.6% |
| L3 | MCPMark, Opus: `flong-next` costs less than `raw`; point estimate below zero | main run, -11.7% corrected (old build) |
| L4 | Brevity saves in all six model-by-set cells (point estimate below zero); interval excludes zero on MCP-Atlas with Haiku | main run |
| L5 | Typing is smaller than brevity in at least four of six cells; typing's interval includes zero for Sonnet and Opus on MCPMark | main run, corrected |
| L6 | MCPMark: `flong-next` has fewer wrong-tool-name failures per episode than `raw` with each of the three models | pilots 7 to 10 |
| L7 | MCPMark, Sonnet: envelope misreads per episode are higher with `flong-next` than with `raw` | pilot 10, 0.08 against 0.00 |
| L8 | MCPMark, Sonnet: runtime guesses per episode are higher with `raw` than with `flong-next` | pilot 10, 0.30 against 0.03 |
| L9 | Haiku: `raw` and `flong-next` each cost less per successful run than native tools on both sets, interval excluding zero | pilot 7 |
| L10 | No comparison above changes success detectably (McNemar p at least 0.05) | all studies |
| L11 | In every arm the first request's cache reads average under 5% of its prompt | this design |
| G1 | Gemini, MCPMark: `flong-next` has fewer wrong-tool-name failures per episode than `raw` | pilots 7 to 10 |
| G2 | Gemini, MCPMark: `flong-next`'s cost per successful run is below `raw`'s (point estimate; not a test) | Haiku in pilots 7 to 10 |

## Amendment 1: the Gemini stage, on cost (7 December, before any stage 4 episode)

The Gemini smoke test (`results/pilot-v11-gemini-smoke`, not analysed) cost $0.11 per episode on a filesystem task and
$1.27 on a PostgreSQL task (50 turns, with no cached input: Gemini's implicit cache never hit). The registered
fallback, one run on 26 tasks drawn from all of MCPMark, would give about four complete pairs under the $5 cap.
That is too few to read, so the stage changes, on cost alone:
- **Tasks:** stage 4 runs only MCPMark's 30 filesystem tasks, in this order, drawn with seed 11:
  filesystem/papers/find_math_paper, filesystem/file_context/pattern_matching, filesystem/folder_structure/structure_analysis, filesystem/file_property/time_classification, filesystem/student_database/english_talent, filesystem/file_property/size_classification, filesystem/votenet/debugging, filesystem/file_context/file_merging, filesystem/student_database/duplicate_name, filesystem/desktop/music_report, filesystem/file_context/uppercase, filesystem/file_context/file_splitting, filesystem/desktop/project_management, filesystem/desktop/timeline_extraction, filesystem/desktop_template/contact_information, filesystem/threestudio/requirements_completion, filesystem/desktop_template/budget_computation, filesystem/papers/organize_legacy_papers, filesystem/legal_document/dispute_review, filesystem/student_database/gradebased_score, filesystem/desktop_template/file_arrangement, filesystem/file_context/duplicates_searching, filesystem/papers/author_folders, filesystem/legal_document/individual_comments, filesystem/threestudio/output_analysis, filesystem/votenet/requirements_writing, filesystem/threestudio/code_locating, filesystem/legal_document/solution_tracing, filesystem/votenet/dataset_comparison, filesystem/folder_structure/structure_mirror.
- **Arms and runs:** `raw` and `flong-next`, one run, both arms of a task back to back, as registered.
- **Cap:** $4.50, lower than registered, because about $5 of Gemini credit remains.
- **Analysis:** complete pairs only, as registered. G1 and G2 apply to these tasks.
- **Smoke test:** its second PostgreSQL episode was stopped to save credit. The smoke test is not analysed.

Nothing about any outcome has been seen: no stage 4 episode has run.

## Gate log

- **Stage 0** (smoke test, after the restart fixes): no harness errors in 19 episodes; every first request read no cached prefix, except one `flong-next` episode that met the prompt of an episode stopped mid-request when the first attempt was stopped; cost within 15% of pilot 10 on the same tasks. Passed.
- **Stage 1** (Haiku, first 17-19 episodes per arm on MCPMark, 4-5 on MCP-Atlas): no harness errors; no first-request cache reads in any arm. Cost: code-mode arms 32-34% under the estimate on MCPMark and within 25% on MCP-Atlas. `tools` on MCPMark was 61% over its billed estimate. The estimate came from pilot 7, which recorded the flat price. At the flat price the arm is 25% under it ($0.0098). The excess is Haiku's long-prompt tier: 3 of 19 native-tools episodes sent a request over 100,000 prompt tokens. This is not a pipeline fault, so the stage continues. Passed.

## Amendment 2: the agent budget, on cost (7 December, during stage 1, before any Sonnet or Opus episode)

Stage 1's native-tools arm costs far more than its estimate, which used pilot 7's flat price. Billed with Haiku's
long-prompt tier, it averages $0.031 per MCPMark episode and $0.052 per MCP-Atlas episode, where every one of
132 tools is sent. The four code-mode arms are on their estimates. Projected agent spend:
- Haiku: $20 (estimate $13);
- Sonnet: $23;
- Opus: $32;
- total: $75, over the registered $70 cap. The guard would stop stage 3 part-way and leave Opus incomplete.

The cap for stages 2, 3 and 5 rises to $78, keeping about $20 of the key's balance in reserve. Stage 5's rule is
unchanged: it starts only if agent spend after stage 3 is at most $58, so on this projection it will not run.
Nothing about outcomes was looked at: the decision uses cost per episode by arm only.

## Amendment 3: no Gemini stage (7 December, during stage 1, before any stage 4 episode)

The author dropped stage 4. Gemini 3.8 Flash does not run, so G1 and G2 are not tested, and the study's agents
are Claude models only. No stage 4 episode ran, and the Gemini smoke test is not analysed.

Without the Gemini stage, each benchmark's stages run in sequence on their own: Sonnet starts on a benchmark when
Haiku's runner for it ends, and Opus when Sonnet's ends. Runners on different benchmarks never shared state, so this
changes only the timing. Stage 5's rule is unchanged.

## Amendment 4: one grader for the whole study (7 December, before any pilot 11 answer is graded)

The study's MCP-Atlas answers are graded the way MCP-Atlas's own scorer grades them
(`services/scoring/score_claims.py`): Gemini 3.1 Pro (`gemini-3.1-pro-preview`) at temperature 0, with MCP-Atlas's
prompt and schema, passing at coverage 0.75. This applies to every answer of pilots 7, 9, 10 and 11, so one grader
is used throughout (`src/judge-gemini.mts`; outputs in `results/pilot-v*/judge-mcpatlas.jsonl`).
- **Second judge:** Claude Sonnet 5.5, the judge the earlier plans registered, grades every answer as well and is
  reported as the second judge.
- **Dropped:** the Opus 5.5 second judge on a 20% sample is dropped.
- **Superseded:** the earlier Gemini grades at Gemini's default temperature (`judge-gemini.jsonl`) are kept but
  superseded.
- **Why:** this was decided to grade MCP-Atlas as its authors do. Pilot 11's grade-dependent outcomes have not been
  seen.
- **Already known:** the earlier pilots' outcomes are known under both Sonnet and Gemini at default temperature, with
  the same direction everywhere.
- **Reporting:** the paper reports both judges for every comparison.

## Amendment 5: the agent budget for stage 3, on cost (7 December, during stage 2, before any Opus episode)

Stage 2's gate passed:
- no harness errors;
- no first-request cache reads;
- MCPMark within 6% of its estimate;
- MCP-Atlas 18-40% over its estimate, because the 19 working tasks cost more than the 35-task average the estimate
  used.

Projected agent spend:
- Haiku: $22.7 (actual);
- Sonnet: $24.4;
- Opus: $32.2;
- total: $79.3, just over the $78 cap. The guard would stop stage 3's last jobs and leave Opus incomplete.

The cap for stages 3 and 5 rises to $84, keeping about $18 of the key's balance in reserve. Nothing about outcomes
was looked at.

## Interim look (recorded before it was taken, 7 December, during stage 2)

At the author's request, a one-page summary reports stage 1's MCPMark results (Haiku: complete and graded by
MCPMark's scripts). Nothing that remains can change for a result:
- stages 2 and 3 run as registered;
- stage 5 depends only on spend;
- the grading rule is fixed (amendment 4).

No MCP-Atlas result of pilot 11 exists yet (its answers are ungraded), and no Sonnet or Opus result is looked at.
- **Stage 2** (Sonnet, first 5-9 episodes per arm on each set): no harness errors; no first-request cache reads; MCPMark within 6% of its estimate, MCP-Atlas 18-40% over (the 19 working tasks cost more than the 35-task average; amendment 5). Passed.
- **Stage 3** (Opus, first 4-7 episodes per arm on MCPMark): no harness errors; no first-request cache reads; cost 4-23% under the estimate. Agent spend at the check: $48.26, projected about $76 against the $84 cap. Passed.

## Outcomes (7 December 2026, after all episodes and grading)

**Episodes and spend.**
- **Scored episodes:** 2,590, all complete, with no harness errors.
  - MCPMark: Haiku 1,275, Sonnet 408, Opus 204.
  - MCP-Atlas: Haiku 475, Sonnet 152, Opus 76.
- **Agent spend:** $78.54. Stage 5 was skipped by its budget rule.
- **Grading:**
  - MCP-Atlas's own judge (Gemini 3.1 Pro, temperature 0) graded all 703 MCP-Atlas answers for $5.56.
  - The Sonnet judge graded them too, for $4.97.
  - They agree on 674 of 703 (95.9%, kappa 0.875), and no comparison changes direction between them.
- **Outputs:** `analysis/final.sh` (e4-*).

**Primary.** `flong-next` against `raw`, cost per successful run (billed), MCP-Atlas under MCP-Atlas's own grader:

| Set | Haiku | Sonnet | Opus |
| --- | --- | --- | --- |
| MCPMark | -13.4% (-31.4, +1.8), p_H 0.23 | +4.2% (-2.6, +12.3), p_H 0.23 | -12.8% (-20.9, -5.2), p_H 0.005 |
| MCP-Atlas (19 working tasks) | -13.9% (-25.9, -1.5) | -2.7% (-15.9, +11.6) | +0.1% (-22.7, +29.1) |

**The 2x2** (geometric mean per task; brevity / typing):

| Set | Haiku | Sonnet | Opus |
| --- | --- | --- | --- |
| MCPMark | -7.0% / -3.2% | -5.1% / +8.4% | -10.7% / +5.2% |
| MCP-Atlas | -0.2% / -6.6% | -4.8% / +1.1% | +4.2% / +4.9% |

**Predictions:**

| | Outcome | Observed |
| --- | --- | --- |
| H1 | Not met | -13.4%, p_H 0.23 per successful run; -10.0% (-17.6, -4.0) as the per-task geometric mean |
| H2 | Met | +4.2% |
| H3 | Met | -12.8%, p_H 0.005 |
| H4 | Not met | Brevity below zero in 5 of 6 cells; MCP-Atlas Haiku -0.2% (-8.9, +8.3); Opus MCP-Atlas +4.2% |
| H5 | Not met | Typing smaller than brevity in 3 of 6 cells; Sonnet +8.4% and Opus +5.2% on MCPMark, intervals above zero |
| H6 | Partly met | Haiku 0.33 to 0.16, Sonnet 0.30 to 0.19; Opus no wrong names in either arm |
| H7 | Met | Sonnet envelope misreads 0.00 to 0.07 |
| H8 | Met | Sonnet runtime guesses 0.31 against 0.01 |
| H9 | Met | MCPMark -81.3% and -83.8%; MCP-Atlas -92.5% and -93.5% |
| H10 | Not met | Code mode passed more runs than native tools on MCPMark (p < 0.001); typed against raw p >= 0.25 everywhere |
| H11 | Met | No first-request cache reads in any arm |

**Exploratory.**
- On MCP-Atlas, `flong-next`'s programs failed on a tool name more often than raw JSON's: Haiku 0.15 against 0.03, Sonnet 0.24 against 0.13.
- Sonnet's MCP-Atlas envelope misreads were 0.18 with `flong-next`, against 0.08 with raw JSON.
