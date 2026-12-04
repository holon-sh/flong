# Does type-checking help MCP code mode?

**Status (2026-12-04):** the error-interception study has run. The model
benchmark is built and self-tested but has not run yet, because it needs an
`ANTHROPIC_API_KEY`.

## Finding

When every code-mode program ran through `tsc --strict` against the
flong-generated client, the checker caught all 233 real mistakes among 235
type-level mutants before anything reached the server. Without the check:

- 19 gave a wrong answer or hid a latent bug with no error anywhere (11
  silently wrong, 8 latent).
- 111 sent bad calls to the server.
- 6 left partial writes behind.

The checker raised one false alarm: a field renamed only inside the program's
own type annotation.

Types don't help with mistakes that change meaning but not type. All 14
control mutants (wrong dates, wrong amounts or signs) passed the checker, and
most were silently wrong.

## Error interception (249 mutants, 235 type-level, 14 controls)

| Mistake | n | Unchecked: rejected by server | crashed | silent wrong | latent | Checked: caught before run |
|---|---|---|---|---|---|---|
| Hallucinated tool name | 46 | 0 | 46 | 0 | 0 | 46 |
| Argument key in wrong case | 49 | 48 | 0 | 0 | 0 | 49 |
| Number sent as string | 47 | 35 | 12 | 0 | 0 | 47 |
| Enum value in wrong case | 30 | 29 | 0 | 0 | 0 | 29 |
| Misread result field | 63 | 13 | 31 | 11 | 8 | 63 |
| Control: wrong date | 10 | 0 | 1 | 7 | 0 | 0 |
| Control: wrong amount or sign | 4 | 0 | 1 | 3 | 0 | 0 |

Real bugs among type-level mutants: 233; caught before running: 233. False positives: 1. Missed: 0.

"Latent" means the run came out right only because a result fit on one page:
misreading `nextCursor` stops pagination after 50 rows.

## What this does and doesn't show

The mutations are synthetic. They show *where* each kind of mistake surfaces,
not *how often* a model makes it. The model benchmark (`src/run.mts`)
measures that: 22 tasks × 4 setups × 3 repetitions per model, compared with
paired McNemar tests. See README.md to run it.
