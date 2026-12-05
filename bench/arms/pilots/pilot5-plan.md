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
