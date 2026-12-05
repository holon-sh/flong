# Pilot 5: where flong should help (written before it runs)

## Why flong has not helped so far

Read from the pilot transcripts (analysis/turns.py, analysis/mechanism.py, Haiku):

1. flong's declarations and the raw tools.json carry the same information: names, descriptions,
   argument and result schemas. The model reads either in 1 to 3 turns and has a working program
   by turn 2 in both arms (first successful program: turn 1.9 to 2.5).
2. Reading the description is a sliver of the cost: about 1,100 to 1,900 tokens, written to the
   cache once. Most of an episode (about 5 of 8 turns, and the output tokens that are half the
   cost) is spent looking at and transforming the task's data, which flong does not touch.
3. flong's file is not consistently smaller: 10 to 37% smaller for big servers, up to 3x larger
   for one-tool servers (about 900 characters of fixed types per server), 6% smaller in total
   across MCP-Atlas's 19 keyless servers, 15% larger for postgres-mcp.
4. The failures that happen are not ones types prevent: paths outside the server's allowed
   directories, guessing a tool before reading the description, reading server data with the
   workspace tool, runtime guesses (Bun, require). Argument errors are near zero in both arms.
5. One mechanism does favour flong, rarely: on tools with output schemas the raw arm writes
   `result.content[0].text` (the usual MCP shape) where the result is `{content: string}`;
   7 of 101 raw episodes hit such an error against 1 of 101 flong episodes.

## Design

The setting that most raises the share of cost spent on descriptions inside one benchmark:
MCP-Atlas with every keyless server connected (`--bench atlas-all`: 19 servers, 132 tools, 124k
characters of tools/list JSON) instead of each task's enabled list (median 15 tools). Everything
else is MCP-Atlas's own.

- Tasks: the 10 pilot tasks. Model: Claude Haiku 5.5. Runs: 3 per task, arm order balanced.
- Both conditions run in this pilot with the same settings, so the condition effect is measured
  directly: `atlas` (task's tool list) and `atlas-all`. 180 episodes, about $6 with the judge.
- Thinking is returned summarized (`--thinking-display summarized`) in every arm and condition,
  so the reasons behind choices can be read; it is billed the same as omitted thinking.
- flong: main at 0df5bea.

## Predictions

- P1. Native tool calling costs far more with all servers connected (about 35k tokens of tool
  definitions in every request), so code mode's saving against it grows.
- P2. Both code-mode arms read more description with all servers connected.
- P3. flong against raw JSON with all servers: flong reads fewer description characters, and the
  cost difference is small, between -10% and +5%. A saving above 10% would surprise me.
- P4. Result-shape errors are rarer in the flong arm.

Pilot data are not confirmatory; this decides whether a many-servers condition belongs in the
main study.

## Outcome (added after the run)

180 episodes, Haiku, flong at 0df5bea, summarized thinking on; $4.09 of agent cost plus the judge.
No harness errors. (A first start of the task-list condition crashed before any episode: both
conditions named their containers `atlas-slot0-<ms>` and started in the same millisecond. Names now
carry the process id, and a setup failure is recorded as a harness error instead of ending the run.)

| Condition | flong vs raw, cost per run | per success | Passed: flong / raw / tools (of 30) | Code mode vs native, per run |
|---|---|---|---|---|
| Task's tool list | +0.6% [-19.3%, +14.7%] | +17.4% [-8.7%, +43.4%] | 24 / 28 / 24 | -75% |
| All 19 servers | -9.2% [-22.7%, +1.4%] | -1.6% [-19.4%, +17.3%] | 24 / 26 / 26 | -81% to -82% |

- P1, partly right. Native tool calling rose 36% ($0.0151 to $0.0205 per run) and code mode's saving
  against it grew from 75% to 81-82%, but far less than "far more": the 35k tokens of tool
  definitions are cached, so re-sending them is cheap.
- P2, wrong. Neither code-mode arm read more description with all servers connected (flong 6,557 to
  6,088 characters per episode; raw 8,746 to 8,665). With 19 servers the model picks servers by name
  and calls more of them without reading their description (1.3 per episode, from 0.4 to 0.7).
- P3, right. flong against raw with all servers: -9% [-23%, +1%], inside the predicted -10% to +5%;
  no saving above 10%.
- P4, not borne out. Result-shape errors: raw 0 of 60 episodes, flong 2 of 60, and those two were
  not result shapes at all but silent misses (below).

## What the traces show

- The model guesses before it reads. For servers it knows (filesystem, git) it often reads no
  description at all and calls tools by name from memory; it reads when a guess fails or a server
  is unfamiliar. Its thinking is overwhelmingly about the task: finding the file, parsing a column,
  deciding what "between 2017 and 2020" means, choosing which paper the user meant.
- flong already wins on everything it can touch: 25 to 30% fewer description characters read, and
  fewer calls to tool names that do not exist (0.17 against 0.43 per episode with task lists; 0.03
  against 0.20 with all servers). By analysis/ceiling.py those are worth about 3% of cost against
  raw, below what a 10-task pilot can see.
- The ceiling: descriptions are 9.5 to 12.6% of a code-mode episode's cost on MCP-Atlas and 3.5 to
  5.3% on MCPMark; turns lost to wrong tool names 0.2 to 3.5%. Even a client that made both free
  would save at most about 10 to 15% on MCP-Atlas.
- flong's success deficit on MCP-Atlas (55 of 70 against 62 of 70 over pilots 3 to 5) sits in three
  tasks and comes from the answer, not the tools: every arm computes the Coinbase total right, and
  the misses are which of two Meister papers the model names, or how it reads "between 2017 and 2020".
- One flong-specific flaw: about one in four flong episodes on MCP-Atlas call a method they are not
  sure exists with optional chaining (`servers.arxiv.get_paper?.(...)`). When it does not exist the
  call silently yields undefined and the program fails a line later with "Cannot read properties of
  undefined". The raw arm's equivalent (`callTool("get_paper")`) gets a clear "not enabled" error.
