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

## Outcome (added after the run)

600 episodes, all answered, no harness errors; spend $12.75 ($2.94 agent, $9.81 judge). Builds stamped on every
record: flong 0df5bea, flong-next 1ac3372. Per-task tools = `atlas`; all 19 servers = `atlas-all`.

| | per-task tools | all 19 servers |
| --- | --- | --- |
| Cost per run, flong-next vs flong | -12.8% [-21.2%, -4.2%] | -2.3% [-14.7%, +13.7%] |
| Cost per run, flong vs raw | +2.8% [-9.4%, +17.7%] | -19.5% [-28.8%, -7.2%] |
| Cost per run, flong-next vs raw | -10.4% [-21.0%, +3.8%] | -21.4% [-32.4%, -7.6%] |
| Cost per run, flong-next vs native tools | -66.3% [-78.7%, -28.8%] | -78.7% [-84.3%, -70.3%] |
| Passes of 75: tools / raw / flong / flong-next | 41 / 34 / 36 / 37 | 43 / 40 / 42 / 41 |
| Description characters read per episode: raw / flong / flong-next | 6,559 / 7,610 / 2,101 | 14,218 / 5,657 / 2,504 |
| Share of cost reading descriptions: raw / flong / flong-next | 12.9% / 14.3% / 4.4% | 20.5% / 10.8% / 4.9% |

95% intervals resample tasks. analysis/misses.py finds misses from the programs' code, so the
misses the old client hid are counted too.

- P1 holds. flong-next read 72% fewer description characters than flong with per-task tools and
  56% fewer with all servers.
- P2 holds. No flong-next episode opened client.d.mts (0 of 150).
- P3 holds for what it claimed. Programs whose `?.()` miss went unreported fell from 15 to 0 and from
  13 to 0, and after a miss flong-next read a description 0.00 and 0.01 times per episode (flong 0.11
  and 0.07). The number of misses did not fall: 32 calls against 35 and 50 against 51. Guessed
  names are as common as before; they now fail loudly and are corrected from the error. Miss turns
  cost 2 to 3.5% of an episode in every code-mode arm.
- P4 is mixed. With per-task tools the saving is larger than predicted (-12.8%) and its interval
  excludes zero; with all servers it is -2.3%, within noise. With all servers the old flong already
  read little (36 of 75 episodes opened an index, against 60 of 75 with per-task tools), so a
  smaller index had less to save.
- P5 holds. Pass rate: 36 to 37 and 42 to 41. Schema validation errors did not rise: they
  appeared in 7 flong-next episodes, against 7 for flong and 4 for raw. Path refusals ("Path not
  allowed", "path outside allowed directories") appeared in 13 flong-next, 8 flong and 16 raw
  episodes, spread over tasks; raw has the full descriptions and the most refusals, so they do not
  follow the notes the index drops. One error does trace to a dropped note: fetch's max_length
  bound (exclusiveMaximum 1000000), which old flong's @param stated.
- Not predicted: with all servers, both flong arms cost about 20% less than raw, and the interval
  excludes zero. Pilot 5 leaned the same way on its 10 tasks (-9.2% [-22.6%, +1.5%]). Raw read
  2.5 times as many description characters, mostly the full JSON schemas of osm, wikipedia and
  desktop-commander. With per-task tools, flong and raw are level.
- Native tools passed 4 to 7 more tasks of 75 than any code arm with per-task tools, and 1 to 3 more
  with all servers.
- Mean tool calls are driven by one task (…c1f23b) whose programs loop hundreds of calls; medians are 7 to 8 in
  every arm.

Pilot data are not confirmatory: these 25 tasks are now spent, and a confirmatory run needs new
held-out tasks and the sample sizes in PROTOCOL.md.
