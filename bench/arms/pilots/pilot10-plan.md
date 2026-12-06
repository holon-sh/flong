# Pilot 10: the improved flong (draft; to be completed and committed before any episode)

## Harness

The harness stays as pilots 7 and 9 ran it, so pilot 10 is comparable with them. The failure analysis (`analysis/why_fail.py`, `analysis/fail_taxonomy.py`) found harness-caused failures in every code-mode arm. These quirks stay, and the report states them as known properties of the harness:

- **Workspace reads.** The instructions say programs can read the workspace but not how, so agents guess Bun, Deno or `require`. The sandbox allows `await import("node:fs")`.
- **The runtime.** The instructions do not say that programs have no network and no child processes.
- **State.** The instructions do not say that each program starts fresh. Programs that used a variable from an earlier program failed 19 to 28 times per arm in pilots 7 and 9.

An instruction fix for these three was written and then reverted before any episode (commits 892daf3 and the revert after it). No episode ran with it.

Two harness changes since pilot 9 change nothing an agent sees:
- Each record names the harness commit (`harness`, marked `+changes` when the source differs from that commit).
- The episode spend guard and the batched judge (pilot 9, amendment 4).

**Undecided.** On MCP-Atlas, a tool name the server does not have reaches only the raw JSON arm's adapter, which reports "Tool <server>_<name> is not enabled for this task", as if the tool existed. flong's client stops unknown names before they reach the adapter. Pilot 9's code now says "Unknown tool: <name>" for a name the server lacks (commit 892daf3) and keeps "not enabled" for a real tool outside the task's set. Neither message lists the tools. Keep or revert this before the run.

## Still to fix before the run

- The flong build: main with the tool hints (PR #64) and typed results for tools without an output schema (in progress).
- The arms, sets, models, runs, predictions, budget and stopping rule.
