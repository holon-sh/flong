# Pilot 6: the two flong changes on held-out tasks (written before it runs)

## What changed in flong

- PR #45 (branch claude/flong-ts-tool-index, merged at a971d93): `index.d.mts` is a compact index:
  - one line per tool with its argument and result types and a one-sentence summary;
  - full docs and the client plumbing moved to `client.d.mts`.
  Across the 19 keyless MCP-Atlas servers the file read first falls from 116,930 to 33,486
  characters (-71%; raw tools/list JSON is 124,114).
- PR #44 (branch claude/flong-ts-unknown-tool-error, merged at 1ac3372): reading a tool name the server
  does not have, including under `?.()`, throws a ToolError listing the real tools and their arguments.
- flong-next = main after both PRs merged (5e1a08d; generator source 1ac3372). PR #44 also gained a
  Python `__getattr__` with the same message before merging; the benchmark uses only TypeScript.
  flong = main before them (f72efb6; generator source 0df5bea). Both changes were designed on the
  pilot tasks only.

## Design

- Tasks: the 25 held-out keyless MCP-Atlas tasks (`HELDOUT` in src/bench-atlas.mts), fixed before
  any of them ran. 9 avoid the tools this network breaks; the rest stay in, the same for every arm.
- Conditions: each task's tool list (`--bench atlas`) and all 19 keyless servers (`--bench atlas-all`).
- Arms: native tools, raw JSON, flong (before the PRs), flong-next (after). The environment paragraph is the same
  for both flong arms; only flong's output differs.
- Claude Haiku 5.5, effort medium, summarized thinking, 3 runs per task, arm order rotated within
  each task (four arms: each arm holds a different position in each of the three runs).
- 600 episodes; about $13 with the judge at pilot prices.

## Primary outcomes (mechanism), flong-next against flong

- Characters of API description read per episode (analysis/mechanism.py, counting index.d.mts,
  client.d.mts and tools.json).
- Calls to a tool name that does not exist, and turns lost to them (analysis/discovery.py,
  analysis/ceiling.py).

## Predictions

- P1. flong-next reads at least 40% fewer description characters than flong, in both conditions.
- P2. Fewer than a quarter of flong-next episodes open client.d.mts.
- P3. Silent misses disappear in flong-next: no "Cannot read properties of undefined" after a `?.()`
  guess, and a wrong name is corrected on the next call without a description read.
- P4. Cost per run: flong-next 3 to 8% below flong; with 25 tasks the interval will include zero.
- P5. Pass rate: no difference beyond noise. Risk to watch: the index drops per-argument notes
  (defaults, formats), which could raise argument errors.

Pilot data are not confirmatory.
