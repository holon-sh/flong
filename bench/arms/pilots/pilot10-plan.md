# Pilot 10: the improved flong (draft; to be completed and committed before any episode)

## Harness changes (made 6 December 2026, before any pilot 10 episode)

The failure analysis of pilots 7 and 9 (`analysis/why_fail.py`, `analysis/fail_taxonomy.py`) found failures that came from the harness, not from either client, in every code-mode arm. These changes fix them. Every code-mode arm gets the same change, and the native-tools arm is unchanged. None of them touches a task, a grader, a limit or the judge.

1. **The environment paragraph** (`src/agent.mts`, `environment()`) now states three facts about the sandbox. Each was checked in the sandbox before it was written.
   - **How programs read the workspace.** "…and so can programs, with Node's fs module (`const fs = await import("node:fs")`)". Pilots before 10 said only "and programs can too", and agents guessed Bun, Deno or `require`, which Node does not have.
   - **What the runtime lacks.** "Programs run in Node.js (not Bun or Deno) with no network and no child processes". Programs had reached for `fetch` and `child_process`.
   - **That programs share no state.** "…each starts fresh: nothing a program defines is kept for the next." Programs had used variables from an earlier program and failed with `ReferenceError`: 19 to 28 times per arm in pilots 7 and 9.

   The Python arms get the Python form of the same facts (`open()`, no network, each starts fresh).
2. **Unknown tool names on MCP-Atlas** (`src/bench-atlas.mts`).
   - A real tool outside the task's set keeps "Tool <server>_<name> is not enabled for this task".
   - A name the server does not have now gets "Unknown tool: <name>", the words MCPMark's servers use. Before, every unknown name got "not enabled", which misled when the tool did not exist.
   - Neither message lists the tools, because listing them is part of what flong's client adds.
3. **Records name the harness.** Every record carries `harness`, the bench/arms commit, marked `+changes` when the source differs from it.

Because these change what every arm is told, absolute costs and failure counts from pilot 10 are not comparable with earlier pilots. Comparisons within pilot 10 are unaffected.

## Still to fix before the run

- The flong build: main with the tool hints (PR #64) and typed results for tools without an output schema (in progress).
- The arms, sets, models, runs, predictions, budget and stopping rule.
