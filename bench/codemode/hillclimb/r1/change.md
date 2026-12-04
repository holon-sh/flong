# Round 1: show Python agents a stub, not the module

Written before the run. Nothing below may change after results exist.

## Change

flong now writes `__init__.pyi` next to each Python client's `__init__.py`. The stub has the module's types and method signatures, with the same documentation, but none of its code. Two changes apply to both files:

- Unions of literals are written as one `Literal["a", "b"]`.
- Types use bare names (`str`, `Literal`) unless a method or field name would shadow one. In that case they keep today's `_builtins.` and `_typing.` prefixes.

Setup PS shows the model the stub. It is otherwise identical to PH, which shows the module without its embedded schemas: the same rules, the same tool descriptions, the same runtime client behaviour.

## Why

[HILLCLIMB.md](../../HILLCLIMB.md), finding 5. With the same number of turns, PH reads twice the cache tokens of the TypeScript setup H. The Python module it shows is 2.4–2.5 times the size of the TypeScript declarations, and much of that is code and fully qualified names the model doesn't need.

## Prediction

| Measure | PS against PH | Basis |
|---|---|---|
| System prompt characters | −29% (conventional), −32% (unfamiliar) | Measured on the prompts |
| Cache-read tokens per turn | −20% to −32% | The system prompt is most of each turn's cached read |
| Cost per turn | −6% to −10% | Cache reads are 27–32% of PH's cost |
| Turns per episode | No change | The types and documentation are the same |
| Output tokens per episode | No change | |
| Success, invalid calls | No change | |

## Gates

The change is kept only if all four gates pass. Each compares the same (API, model, task, run) across the two arms, with 95% intervals from 2,000 bootstrap draws that resample the 44 (API, task) clusters.

1. **Mechanism.** Cache-read tokens per turn fall, with the upper bound of the interval below −10%.
2. **Cost.** Cost per turn falls, with the upper bound of the interval below 0.
3. **Turns don't rise.** The upper bound of the interval for the change in turns per episode is at most +0.15, about 6%.
4. **Quality.**
   - PS passes at least as many episodes as PH, minus two.
   - The exact McNemar test on pass/fail is not significant against PS.
   - Invalid calls per episode are not higher, with the interval's lower bound at most 0.

Cost per episode is reported with its interval. It is not a gate, because the variance in turns (one turn is 32–58% of an episode) hides a change this size at 22 tasks.

## Run

- Arms: the PH control and the PS candidate, run interleaved on the same day.
- Scope: both APIs × Haiku, Sonnet and Opus 5.5 × 22 tasks × 3 runs, which is 396 episodes per arm.
- Expected cost: about $8.
