# Round 1 result: kept

On 2026-12-04, PS (stub shown) ran against PH (module shown) with 396 episode pairs in 44 (API, task) clusters. Both arms ran the same day, interleaved task by task, and spent $7.53 between them. Each pair is the same (API, model, task, run). The 95% intervals come from 2,000 bootstrap draws over clusters (`src/compare.mts`; numbers in `results/hillclimb/r1/compare.json`).

| Gate | Fixed before the run | Result | |
|---|---|---|---|
| 1. Mechanism | Cache-read tokens per turn fall; the interval's upper bound is below −10% | −29.3% [−29.7%, −29.1%] | pass |
| 2. Cost | Cost per turn falls; the interval's upper bound is below 0 | −9.1% [−12.7%, −5.4%] | pass |
| 3. Turns | The upper bound of the change is at most +0.15 per episode | +0.013 [−0.030, +0.053] | pass |
| 4. Quality | PS passes at least as many episodes as PH minus two, McNemar not significant, invalid calls not higher | 395 and 395 passed, one failure each in different runs (p = 1.000); invalid calls +0.000 | pass |

Other measures:

| Measure | PS against PH |
|---|---|
| Cost per episode | −8.7% [−12.4%, −4.8%] |
| Conventional API | −9.9% [−13.2%, −6.7%] |
| Unfamiliar API | −7.7% [−13.9%, −0.4%] |
| Cost per turn: Haiku / Sonnet / Opus | −12.7% / −13.0% / −9.2% |
| Output tokens per episode | +0.2% [−2.2%, +3.0%] |
| Seconds per episode | +3.9% [+0.2%, +7.5%] |

The changes came in as predicted:

| Measure | Predicted | Measured |
|---|---|---|
| System-prompt tokens | −29.9% / −31.9% (from the free counting endpoint) | |
| Cache-read tokens per turn | −20% to −32% | −29.3% |
| Cost per turn | −6% to −10% | −9.1% |
| Turns, output and success | Unchanged | Unchanged |

What wasn't predicted: wall time rose 3.9%, with an interval that only just excludes zero. Fewer input tokens should make a turn faster, not slower, and nothing in the change explains it. It was not a gate. It is reported here rather than dropped, and it should be watched in later rounds.

Both failures are the same known slip: Sonnet on `wf-refund-late-q3`, on the unfamiliar API. It refunded one order that was delivered on time, as in the main runs (REPORT.md §3.1).

**Decision: kept.** The stub ships in flong, and Python setups show it from now on. Transcripts are in `results/hillclimb/r1/transcripts.tar.gz`.
