# Pilot 12: flong with content blocks for one-string results and declared hints only (Sonnet, MCPMark)

Written and committed before any pilot 12 episode.

## Question

Pilot 11 found that the current flong (`e453404`) cost Sonnet more than raw JSON on MCPMark (+4.2% per successful run,
not detectable). Two mechanisms accounted for it:
- Sonnet's programs misread filesystem results: 0.07 envelope misreads per episode, against 0.00 with raw JSON. flong
  returned the structured `{content: string}` where Sonnet read `r.content[0].text`.
- Sonnet printed more and read a longer index:
  - program output 8,638 against 6,779 characters per episode;
  - JSON escapes 140 against 16;
  - its first action read the description in 34% of episodes, against 14%;
  - the index carries default-filled hint tags.

[holon-sh/flong#70](https://github.com/holon-sh/flong/pull/70) (commit `b0e6ef5`) changes both:
- a tool whose output schema is a single string field resolves to its content blocks;
- hint tags name only declared hints.

On MCPMark's servers:
- 13 of the filesystem server's 14 tools now return content blocks;
- the PostgreSQL index is 13% shorter (3,482 to 3,025 characters; its nine default-filled `@destructiveHint` tags go).

Does Sonnet still pay for the typed client?

## Design

| | |
| --- | --- |
| Arms | `raw` (the MCP SDK's result) and `flong-pr` (flong `b0e6ef5`) |
| Model | Claude Sonnet 5.5, effort medium |
| Set | MCPMark, the 51 tasks of pilots 7-11 |
| Runs | 2 per task and arm (204 episodes) |
| Harness | pilot 11's, plus the `flong-pr` arm; instructions as for `flong-next` |
| Budget | `BUDGET_USD=11`, results in `results/pilot-v12` (their own guard); estimate $9 |

**Stopping.** No stopping for a result. The runner stops early only for harness errors above 2% in the first 20
episodes.

**Reference, not a concurrent arm.** Pilot 11's Sonnet MCPMark records for `raw` and `flong-next`: same harness, tasks
and runs, a day earlier.

## Measures and analysis

**Primary.** `flong-pr` against `raw`:
- cost per successful run (billed);
- 95% interval over tasks;
- McNemar for success.

**Mechanisms** (classifier version 2, frozen in pilot 11):
- envelope misreads, wrong tool names and runtime guesses per episode;
- program output characters and JSON escapes per episode;
- the share of episodes whose first action reads the description;
- tokens per episode.

## Predictions

| | Prediction |
| --- | --- |
| E1 | Sonnet's envelope misreads with `flong-pr` are at most 0.02 per episode (pilot 11 `flong-next`: 0.07) |
| E2 | `flong-pr`'s program output per episode is below pilot 11 `flong-next`'s 8,638 characters |
| E3 | `flong-pr` against `raw`, cost per successful run: point estimate below pilot 11's +4.2% (not a test) |
| E4 | Wrong-tool-name failures per episode are lower with `flong-pr` than with `raw` |
| E5 | Success does not differ detectably (McNemar p >= 0.05) |

## Outcomes (7 December 2026)

**Episodes and spend.**
- **Scored episodes:** 204 of 204.
- **Harness errors:** two, in one job: a PostgreSQL task's setup crashed in both arms of the same run. Both were run
  again, as registered.
- **Agent spend:** $8.74.

**Primary.** `flong-pr` against `raw`, cost per successful run:
- -3.6% (-12.6, +6.4), p = 0.45;
- per run -4.6% (-11.5, +3.3), per-task geometric mean -2.8%;
- cheaper on 32 of 51 tasks;
- success 94 against 95 of 102 (McNemar p = 1.0).

| Sonnet, MCPMark, per episode | Pilot 11 `raw` | Pilot 11 `flong-next` | Pilot 12 `raw` | Pilot 12 `flong-pr` |
| --- | --- | --- | --- | --- |
| Envelope misreads | 0.00 | 0.07 | 0.00 | 0.00 |
| Wrong tool names | 0.30 | 0.19 | 0.31 | 0.17 |
| Runtime guesses | 0.31 | 0.01 | 0.31 | 0.05 |
| Program output (characters) | 6,779 | 8,638 | 7,773 | 7,811 |
| JSON escapes | 16 | 140 | 18 | 71 |
| First action reads the description | 14% | 34% | 12% | 34% |
| Tokens | 29,044 | 30,460 | 30,047 | 27,489 |

**Predictions:**

| | Outcome | Observed |
| --- | --- | --- |
| E1 | Met | 0.00 envelope misreads |
| E2 | Met | 7,811 characters, level with `raw` in the same run |
| E3 | Met | -3.6% against pilot 11's +4.2% (point estimates; the interval includes zero) |
| E4 | Met | 0.17 against 0.31 |
| E5 | Met | McNemar p = 1.0 |
