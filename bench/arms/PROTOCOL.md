# Protocol: do generated typed clients make MCP agents cheaper or more successful?

Draft, December 2026. Fixed before the main runs; changes after the pilot are listed at the end.

## Question

When an agent works through MCP servers by writing code, does giving it a generated, typed and documented client (flong) instead of the servers' raw tool lists change:

- its cost per successful task;
- its success rate;
- the tokens it uses?

Each comparison is against the same agent calling the tools natively, and against the same agent writing code without flong.

## Arms

All arms use the same model, settings, task text, system prompt from the benchmark, turn limit and grader. They differ only in how the agent reaches the tools, and in one paragraph of the system prompt that describes that.

| Arm | Tools offered to the model | What the agent can read |
|---|---|---|
| `tools` | The servers' MCP tools as native tools | Their names, descriptions and input schemas, sent with every request, as tool calling works |
| `raw` | `execute` (runs TypeScript), `read_workspace_file`, `list_workspace` | `servers/<name>/tools.json`: the tools/list result, exactly as served |
| `flong` | `execute`, `read_workspace_file`, `list_workspace` | `servers/<name>/index.d.mts`: flong's declarations, with each tool's documentation |
| `raw-py` | `execute` (runs Python), `read_workspace_file`, `list_workspace` | `servers/<name>/tools.json`, as in `raw` |
| `flong-py` | `execute` (runs Python), `read_workspace_file`, `list_workspace` | `servers/<name>/__init__.pyi`: flong's Python declarations, with each tool's documentation (and `__init__.py`, the client) |

The Python arms repeat the two code-mode arms in another language, so that a difference between raw JSON and flong can be told apart from a difference between languages. Their environment paragraph and `execute` description are the TypeScript ones with Python's name and call syntax. `flong-py` runs flong built from main (`FLONG_PY`), whose Python client has the docstrings of PR #54; the TypeScript arms keep their build, and every record carries the build its arm used. The two primary comparisons below are unchanged.

**What the code-mode arms share.** In both, programs reach the servers through the same relay with the same result handling:

- an error result throws;
- a tool with an output schema returns its structured content;
- otherwise the call returns the raw result.

The only differences are the description the agent reads and the call syntax: `servers.x.callTool("t", args)` against `servers.x.t(args)`, and in Python `servers.x.call_tool("t", args)` against `servers.x.t(**args)`. The raw Python call behaves as the TypeScript one; flong's Python client behaves as generated (a `ToolError` for an error result).

**Nothing is pasted into context.** The agent decides what to read. No arm gets strategy hints such as "prefer one program".

**Programs run in a sandbox.** A TypeScript program runs in its own Node process, with no credentials in its environment and with Node's permission model on. It can read the workspace (in both code-mode arms) and nothing else, can't write files, can't start processes and has no network: the fetch-style globals are deleted and the network modules refuse to load. CPython has no permission model, so a Python program runs in its own container instead (`python:3.13.18-slim`, with `mcp` and its dependencies at the versions `tooling/uv.lock` pins: `mcp` 2.3.0), where the kernel enforces the same limits: no network (`--network none`), only `PATH` and `LANG` in its environment, none of the host's files (it sees the image, the workspace and the packages, all read-only, and nothing is writable), no other processes (`--pids-limit 1`), as user nobody with no capabilities. Either way, a program is the body of an async function with `servers` in scope, gets 120 seconds, and its output is cut at 50,000 characters; its tool calls leave only through the harness's relay. A Python program starts more slowly: about 0.2 seconds for the container, plus about 0.9 for `flong-py`'s client to import `mcp.types`. That adds to wall time per run, not to tokens or cost. `src/sandbox-check.mts` probes ten ways out for TypeScript and eleven for Python.

**Arm order** is balanced within each task: a task's runs take the cyclic rotations of the arm list (reversed for every other task), so over as many runs as there are arms (three for `tools`, `raw` and `flong`) each arm holds each position once.

## Benchmarks

- **MCPMark (standard suite, commit cd45b7f):** state-changing tasks on real MCP servers, graded by each task's verify.py. All 51 Filesystem and PostgreSQL tasks; the other 118 need GitHub, Notion, Supabase or Insforge accounts, or a browser.
- **MCP-Atlas (public set, dataset revision 8c563b55):** question-answering tasks across real MCP servers, graded by MCP-Atlas's claim judge (pass at coverage 0.75). The 35 tasks whose enabled tools need no API key (`atlas/prepare.py`); with a GitHub key, 62.

What is each benchmark's own and where the harness deviates is listed at the top of `src/bench-mcpmark.mts` and `src/bench-atlas.mts`. In short, for MCP-Atlas: servers are reached over MCP inside its sandbox image (its REST layer drops structured results), each episode gets a fresh container, and the judge is Claude Sonnet 5.5 (no Gemini access) at its default temperature.

## Models and settings

- Claude Haiku 5.5 and Claude Sonnet 5.5.
- Adaptive thinking, `effort: medium`, prompt caching on (identical for every arm). Output per turn is set in the limits below (32,768 tokens); the 16,000 first written here was replaced in pilot 2.
- The limits are the benchmark's own: MCPMark 100 turns; MCP-Atlas 256 turns and 100 tool calls, counted as the model's tool calls in every arm. Output per turn: 32,768 tokens (MCPMark's own; MCP-Atlas sets none). Each tool call: 60 seconds, after which the caller stops waiting without cancelling the request, as both benchmarks' runners do. From pilot 8, an episode makes at most 5,000 MCP calls in any arm; a call past that comes back as a tool error and is counted (`refusedCalls`). The benchmarks limit only the model's own tool uses, and some servers call public APIs.

## Measures

- **Primary:** cost per successful task, the sum of an arm's cost over its runs divided by its successes, computed per model.
- **Secondary:**
  - success rate;
  - tokens per run by kind (uncached input, cache reads, cache writes, output);
  - turns;
  - MCP calls;
  - programs and file reads;
  - wall time.
- **Mechanism measures** (to explain an effect, not to claim one):
  - tokens spent reading the API description;
  - turns that follow a failed call;
  - invalid-argument errors.

## Analysis

- **Pairing.** Arms are compared pair by pair on the same (model, task, run).
- **Intervals.** 95% intervals come from 10,000 bootstrap draws that resample whole tasks.
- **Success.** Differences in success use an exact McNemar test on the discordant pairs.
- **Two primary comparisons, Holm-corrected:** `flong` against `raw`, and `flong` against `tools`.
- **Reporting.** Every arm, model and benchmark is reported, including those where flong loses.

## Sample size

The pilots (below) put nearly all the variation in the flong-against-raw cost ratio between runs of the same task (MCP-Atlas, 10 tasks x 3 runs: within-task variance 0.173 of the per-run log ratio, between-task 0.016), so runs buy almost as much precision as tasks. Scaling the MCPMark pilot's intervals (51 tasks, 1 run) under that split, flong against raw JSON on Haiku:

| Design | Smallest detectable change, cost per run | Cost per successful task |
|---|---|---|
| 86 keyless tasks, 3 runs | 9% | 14% |
| 86 keyless tasks, 5 runs | 7% | 10% |
| 113 tasks (MCP-Atlas with a GitHub key), 5 runs | 6% | 9% |

The main study runs every task 5 times on Haiku and 3 times on Sonnet (whose run-to-run spread is about half Haiku's). Where the interval includes changes smaller than these, the report says the study cannot rule them out.

## Validity checks

- **Grader.** Before any arm runs, each task's grader is run on the untouched initial state and must fail there (`src/precheck.mts`). The MCP-Atlas judge must pass each task's claims written out as an answer and fail the same with altered digits and another task's claims (`src/judge-check.mts`).
- **Sandbox.** `src/sandbox-check.mts` must report every probe blocked except reading the workspace. `src/python-check.mts` runs both Python arms against a stub relay with clients generated from stored real tool lists: a normal call, a tool error, a structured result, a misspelled and an unknown tool name, a tool timeout, the output limit and the time limit; each raw case must print the same in TypeScript.
- **State.** Every episode starts from fresh state: a database copied from its template, a fresh copy of the file tree, a fresh MCP-Atlas container.
- **Ground truth.** It is kept out of the workspace and the sandbox.
- **Transcripts.** Every pilot transcript is read for harness faults before the main run.
- **Faults.** A run that ends in a harness error, not a model failure, is rerun and logged, never scored.

## Changes after the pilot

Pilot data are never part of the confirmatory analysis. Pilots 1 to 3 ran flong at e15712a (before the review changes of PRs #41 and #42); pilot 4 and the main study run main at f72efb6, and every record carries the flong commit.

| Pilot | What ran | What it changed |
|---|---|---|
| 1 | MCPMark, 10 tasks, Haiku | Programs may read the workspace (4 of 10 flong episodes lost a turn trying); the environment paragraph says the workspace is separate from the servers' data; postgres-mcp containers are named and removed (22 had leaked); arm order rotates |
| — | MCP-Atlas set-up | Servers over MCP inside the sandbox image (its REST layer drops structured results); a fresh container per episode; judge at default temperature, controls built from claims |
| 2 | MCPMark, all 51 tasks; MCP-Atlas, 10 tasks; Haiku | The pilot widened from 10 hand-picked tasks (29 of 30 passed) to all 51 (73 to 86% passed); arm order balanced within each task (the three costliest tools-arm episodes all ran last, by task, not position); network removed inside the program process; the harness's workspace tools renamed read_workspace_file and list_workspace (8 of 20 code-mode episodes aimed read_file at a server path); output limit per turn is the benchmark's own (3 tools-arm episodes stopped at 16,000); a dropped server connection is a harness error, rerun |
| 3 | MCP-Atlas, 10 tasks x 3 runs, Haiku; Sonnet samples | Variance split above; position effect gone (mean log-cost deviation by position 0.043, -0.037, -0.007) |
| 4 | Both benchmarks, 10 tasks each, Haiku and Sonnet, flong at main | The dropped-connection check caught a second postgres-mcp crash: the MCP client's 60-second timeout sent the server a cancellation, which postgres-mcp 0.3.0 does not survive. The benchmarks' runners stop waiting after 60 seconds without telling the server (the Python MCP client sends no cancellation), and the harness now does the same; the rerun timed out once and passed. No other harness faults in 120 episodes |

## Amendment for the main run (pilot 9), written before it runs

- **Arms.** Native tools are not run again: pilots 6 and 7 found code mode 51 to 90% cheaper per run in every cell, and those results stay in the report. Two ablation arms join `raw` and `flong` in the same jobs. `raw-compact` lists each tool on one line with the facts flong's index states, as JSON, called with `callTool`. `flong-full` gives flong's client with its index and full documentation in one file. Together the four arms cross description length with typing (`pilots/pilot9-plan.md`).
- **Primary comparison.** One: `flong` against `raw`, cost per successful run, per benchmark and model. MCPMark's cells are confirmatory, Holm-corrected across models; MCP-Atlas's tasks shaped flong's index, so its cells are a replication.
- **Models.** Claude Opus 5.5 joins Haiku 5.5 and Sonnet 5.5 (3 runs per task, as Sonnet).
- **Cost.** Records keep each request's token usage. The primary measure prices each request as billed, including Haiku 5.5's fivefold price for prompts above 100,000 tokens (`costUsdTiered`); the flat price of earlier pilots is a sensitivity analysis.

## Amendment for the Tier 1 study, written 10 December 2026 before its first episode

The study is the plan of 9 December: two clients, 337 tasks, three Claude models, each episode answered by a Claude Code session. Three checking stages ran first on tasks the pilots had already run: a rehearsal, the bridge (9 December, 102 episodes) and stage 2 (10 December, 210 episodes). None of their episodes is part of the confirmatory analysis. Where this amendment and the sections above differ, this amendment holds.

- **Clients.** Two: `raw` (code mode) and `flong-next` (flong's client from the build below; the agent reads `index.d.mts`). Native tools (`tools`) run once per task on Haiku as a reference, in no test. Pilot 11's other two clients, typed stubs and short descriptions, are not run again: what they showed on 70 tasks is reported as exploratory.
- **Tasks.** All 127 standard MCPMark tasks (commit cd45b7f) and 210 MCP-Atlas tasks (dataset revision 8c563b55): 337. The pilots ran 70 of them, and those shaped flong; 267 are new. Both sets are run and reported side by side.
- **Primary comparison.** One: `flong-next` against `raw`, cost per successful run, per model and benchmark, Holm-corrected across the models that finish. It is confirmatory on the 267 new tasks.
- **flong build.** One build for the whole study: main at the merge of PR #82 (`e9a1d78`). Records write it as `3ddacdb`, the last commit to touch `src` or `cli`; the binary's sha256 on the study's machine is `91a3884481c76841ba6ec3883e17699ab471f9437dfdb7bf2ace1388c468b169`. The plan of 9 December named main with PR #80 (`1c14f10`). Stage 2 found that build cost 17.6% more than pilot 11's (95% interval +2.2% to +38.5%), because a tool result that a program logged or returned whole held its text twice. PR #82 removed the second copy on 10 December. That is a change made on tasks already seen, checked on 60 more episodes of them (no result held its text twice; the same pass rate), before any study episode. A change of build starts a new results folder and a new study.
- **Machine.** Every episode runs on one machine: a Mac17,9 (Apple M5 Pro, 24 GB), macOS 26.6, Node 24.22.0, Docker 29.9.1, with MCPMark's filesystem server 2025.12.18, postgres-mcp 0.3.0 and Postgres 17 with pgvector. The pilots ran on one Linux machine.
- **Who answers.** A Claude Code subagent on a subscription answers each request in the model's place, through `src/session-relay.mts`. The runner, the tasks, the sandbox and the graders are the pilots'. Models: Claude Haiku 5.5, Sonnet 5.5 and Opus 5.5. A subagent answers one episode and is given one brief, the text `node src/session-relay.mts brief /LANEDIR 77777` prints with its own folder and episode in place of those two (sha256 as printed: `8b828182cffe784ba3bc82808b1deccd80dddf6b4e7ae54ea7018f0fc6056d5f`).
- **The stand-in.** The subagent's type is `.claude/agents/model-standin.md` (sha256 `02f11a73ceeb92ff0d8e45e7e3b6781ee5136a7bfba39b815683b6ddc3430a77`). The shell is its only tool, and it is not shown the project's instructions. Its text, whole:

  > You answer a benchmark's requests in a language model's place. The message you are given names the shell commands to run and says how to write an answer. Run those commands and no others.
  >
  > The tools a request describes belong to the benchmark, not to you: you cannot call them. To use one, write the call inside your answer in the form the message gives, and the harness runs it.
  >
  > When a command prints a line that starts with OVER, reply with the one word: done.

- **Token counts and cost.** No request reaches the API on a bill. `analysis/session_tokens.py` reads the API's own usage for each call of the answering session from its transcript, gives each call to the benchmark turn it answered, and prices the episode at list prices as one request a turn. A session is not the API's agent: it cost 0.76 of pilot 11's bills in the bridge and 0.92 in stage 2. So no figure is reported as what the API would charge, and every result is a difference between the two clients.
- **Agent prompt.** One sentence is added to the paragraph both code-mode clients share: "Node's fs reads the workspace and nothing else, and writes nothing: files and data a server manages are reached only through that server's tools." It was decided on 9 December on counts that ignore which client wins: in pilot 11 about three in four of Haiku's filesystem episodes lost a turn to a refused read. Stage 2 checked it: a read was refused in 42 of 90 episodes with the old wording and 25 of 120 with the sentence, and no change in cost was detected. Every record carries the wording it ran as `prompt` (`fs-workspace-only`), and a results folder refuses to mix wordings.
- **Long requests.** A request longer than 24,000 characters is printed to the session in parts, each by its own command, and an answer is refused until every part has been read. The parts joined are the request.
- **Episodes thrown away.** An episode is thrown away and run again if its session made any call but the relay's commands before the episode ended (a call Claude Code refuses included), was shown less than a whole request, or ran at another reasoning effort than its record gives. It is run again at the level it had, and its first record stays in the file (`--again`). Counts are reported by client, and every contrast is also computed with each first run kept in place of its rerun. In stage 2, 22 episodes were thrown away and run again, beside the 210 kept.
- **Runs and reasoning effort.** Haiku runs each task five times with each client: two runs at low effort, one at medium, two at high, by the runner's rule on model, task and run names (`--effort low,high,medium,low,high --reps 5`). Sonnet and Opus run each task once at medium. The level is set on the answering session, from the runner's own list of the episodes (`--plan`), and the relay refuses an episode whose session was started at another level. Effort is described per level on Haiku; no conclusion about effort is planned.
- **Statistics.** The task is the unit: a task's runs are averaged first, the clients are compared as a pair on the same task, and 95% intervals come from 10,000 bootstrap draws of whole tasks. "No meaningful difference" is claimed only where the 90% interval lies inside ±3%. Clients are compared inside one run of the study. One client is never compared between two runs: in stage 2, code mode cost 16.6% less in one run of 30 tasks than in another with nothing changed.
- **Grading MCP-Atlas.** The benchmark's claim judge grades each answer once, pass at coverage 0.75. With no API the judge is a session too. Before it grades a study answer it is checked against the answers pilot 11's judge graded, and the check's pass mark is fixed in a dated amendment before the first MCP-Atlas episode. No MCP-Atlas episode runs before that.
- **Blocks and stopping.** Sonnet and Opus run their tasks in three blocks of shuffled tasks. Opus goes past block 1 on MCP-Atlas only if the headline is on track there: its estimate is at least 1.13 standard errors from zero (`analysis/go_on.py`). No cell stops early for being significant. The runner's pause rules hold, on pipeline signals only and never on which client is winning.
- **Launches.** A session reads the chat message that started its launch ahead of its brief. Every launch of a study stage is started by a message that asks for that run and nothing else, the same sentence each time.
- **Frozen.** From this amendment on, the agent prompt, the flong build, the stand-in's text and the brief do not change. An edit to any of them after a study episode exists starts a new study.

## Amendment on the task set, written 10 December 2026 before the study's first episode

On 10 December the experimenter set up the accounts the 337 tasks need and stopped after two. The rest took more manual work than he would do, and Airtable's free plan allows 1,000 API calls a month, fewer than the study makes. He decided this before any study episode and on no result. Where this amendment and the one above differ, this one holds.

- **Tasks.** 166, not 337: MCPMark's 51 Filesystem and PostgreSQL tasks and 115 MCP-Atlas tasks. MCPMark's other 76 are not run: 23 need a GitHub organisation the tasks write to, 28 a Notion workspace they edit, and 25 browser images that are not installed.
- **MCP-Atlas's 115.** A task is in when every server it enables is there, for real or as a stand-in, and its reference solution calls only servers that run for real here and no tool that fails on this network (`atlas/prepare.py`, the field `installed`). 25 enable no server that needs a key, 51 have a reference solution that calls MongoDB or GitHub, and 39 enable a keyed server their reference solution never calls. Of the 210 tasks planned, 95 are out: 68 call a service that is not set up (Airtable 28, Notion 15, Google Calendar 12, Slack 10, Notion and Slack 3), 24 call a tool that fails here, and 3 enable Slack, which has no stand-in.
- **Servers that run for real.** The 19 that need no key. MongoDB: `mongodb-mcp-server@0.2.0` on a free Atlas cluster that holds MCP-Atlas's dump (16,764 documents in 6 collections), with a `readWrite` user as MCP-Atlas's notes say. GitHub: `@smithery/mcp-github` 1.0.0 at MCP-Atlas's pinned commit `68368436`, with a token that reads public repositories and nothing else; MCP-Atlas's reference solutions only read there. A server runs for real when the keys file holds every key its entry asks for, which is MCP-Atlas's own rule. The file holds these two keys, and no other, for the whole study.
- **Stand-ins.** The 13 other keyed servers whose tool lists the image gives (airtable, alchemy, brave-search, e2b-server, exa, google-maps, google-workspace, lara-translate, national-parks, notion, oxylabs, twelvedata, weather-data) list their real tools (`atlas/stub-tools.json`) and answer every call with `Error: the <server> server has no credentials in this environment, so its tools cannot be called.` MCP-Atlas's own sandbox leaves a server without its key out of the tool list. Slack gives no tool list without an account, so it has no stand-in.
- **Tools that fail on this network.** DuckDuckGo search (9 of 9 calls found nothing) and the six weather tools (the server does not start in MCP-Atlas's image), by MCP-Atlas's own health rule with three attempts (`atlas/health.mts`). Whois and Wikipedia search, which failed on the pilots' machine, work here.
- **Image.** `flong-atlas-env:1.2.8`, built by `atlas/install.sh` from MCP-Atlas's published image 1.2.8, with two additions: every `uvx` server is held to version 1 of the MCP library (eight crash on version 2), and the GitHub server is built from its pinned source, because the image's npm cannot install it. Packages without a pinned version were resolved on 10 December, so the image is not the pilot machine's.
- **Live services.** GitHub is the live site: 42 of the 44 distinct calls its reference solutions make return a result, 8 word for word the dataset's, and 2 `search_issues` queries are refused because GitHub's search now asks for `is:issue` or `is:pull-request`. One of the two belongs to a task in the set (`689f4d693e212e8ef339073e`), which stays in. MongoDB returns a result for all 82 distinct calls, 68 word for word; the other 14 hold the same data in another order or size (`atlas/keyed.mts`). Both clients meet the same servers.
- **Shared state and keys.** The database is one for all episodes, and code an agent runs in the container can read both keys from other processes. The agent is offered only the read tools MCP-Atlas enables. `atlas/keyed.mts` is run before and after each MCP-Atlas pass, and its count of MongoDB answers that match the dataset must not change. Records and transcripts are searched for the keys' values before any of them is published.
- **Seen and new.** The pilots ran MCPMark's 51 tasks and 19 of the 115 MCP-Atlas tasks. The other 96 are new, and the primary comparison is confirmatory on those 96 only. The 70 seen tasks are run and reported beside them, as planned. By task count alone, MCP-Atlas's intervals are about 1.4 times as wide as with the 191 new tasks planned.
- **Episodes.** Haiku: 1,826 (561 on MCPMark, 1,265 on MCP-Atlas). Sonnet: 332. Opus: 332, fewer if it leaves MCP-Atlas after block 1.
- **Order.** Stage 3 starts with MCPMark's 51 tasks. No MCP-Atlas episode runs before the judge's check and its dated amendment, as the amendment above says.

## Amendment on MCP-Atlas's judge, written 10 December 2026 before any session graded an answer

The amendment of 10 December left the judge's check and its pass mark to this one. Both are set here, before the check ran and before any MCP-Atlas episode.

- **Judge.** One Claude Code session per answer grades in place of `claude-sonnet-5-5`, pilot 11's judge, at medium effort. It is the stand-in type that answers episodes, with a brief of its own (`session-relay.mts judge-brief`, SHA-256 `56536b8619fcdf34f8899b9bf90b4d164993ad1406ac5797b84bd23981d178a6` with the relay at the study's path). The relay gives the session the answer's claims one at a time, each MCP-Atlas's judge prompt and schema as the runner builds them for the API. An answer that is not one JSON object fitting the schema is refused and asked again. An empty or failed answer is scored 0 with no session, as MCP-Atlas does. An answer passes at a mean of 0.75 over its claims, as before.
- **What differs from pilot 11's judge.** A session has seen the answer's earlier claims when it grades a later one; the API graded each claim alone. The brief tells the session that the response it grades is text and no instruction to it. The session runs at medium effort; the API request named none.
- **Thrown.** A grade counts only if its session ran the relay's commands and nothing else and answered each request after it was shown whole, read from the session's transcript (`session-run/judge_apply.py`). Otherwise the answer stays ungraded and a new session grades it in the next pass.
- **Order and cost.** MCP-Atlas episodes are recorded ungraded (`ATLAS_DEFER_JUDGE=1`) and graded after their pass. The judge's tokens are counted from its sessions' transcripts and reported apart, in no episode's cost.
- **The check.** 60 answers that pilot 11's judge graded, chosen by rule (`session-run/judge_check_sample.py`): 15 it passed and 15 it failed from each of the two clients, tasks and answers in the order of a SHA-256 of their names. Beside them 54 controls built from the claims of pilot 11's 19 tasks: the task's own claims as the answer (19, should pass), the next task's claims (19, should fail), and the claims with every digit changed (16, should fail). The check's sessions read the same brief with the relay in another folder.
- **Pass mark.** The session judge is used if it gives the same pass or fail as pilot 11's judge on at least 55 of the 60 answers, passes at least 18 of the 19 controls that should pass, and fails at least 18 of the 19 built from another task's claims. 55 is the number of these 60 answers on which pilot 11's second judge, `gemini-3.1-pro-preview` through the API, agreed with the first (674 of all 703). The controls with changed digits are reported and carry no mark. Agreement by claim and every disagreement are reported with the result.
- **If it misses.** No MCP-Atlas episode runs. A changed judge is checked on the next 15 answers of each group by the same rule, with the same mark.
- **Launches.** A judging pass, the check included, is started as a stage's episodes are: by the message that asks for stage 3 and nothing else.
- **Harness.** MCP-Atlas's records carry a later commit than MCPMark's. Between the two the episode's path through the relay differs in one rule: a session that arrives at an episode another session part answered ends it, and the relay now tells that case by the request before, not by a missing system prompt. Under the old rule every MCP-Atlas episode with native tools, whose requests have no system prompt, would have been ended at its first request. MCPMark's episodes have one, so for them the two rules decide alike.
- **Lanes.** MCP-Atlas's episodes run in 6 lanes (`session-run/stage3-atlas-lanes.txt`), fewer than MCPMark's 13, because each lane holds a container of MCP-Atlas's servers in memory.

## Amendment on launches, written 10 December 2026 after stage 3's first pass and before its second

- **What was found.** The Workflow harness puts a chat message in front of a session's brief only when the launch is made in a turn that the message itself started. It then gives the whole message, word for word, and tells the session that the message outranks its brief. A launch made by a sub-agent of the experimenter's session, or in a turn that a background task's end started, shows a session its brief and nothing before it. Checked on 10 December with two one-agent workflows that answered no episode: launched under the message that asked for the second pass, which held a second sentence about finishing the paper, the agent left its task to act on that sentence.
- **The rule from here on.** Every launch after stage 3's first pass shows a session its brief alone. The launcher reads the first session's transcript while that session is the only one running, and stops the launch if anything stands before the brief. This replaces "Launches" above and the same line in the judge's amendment. The old rule needed the experimenter to type one sentence, alone, for every launch; two of the three messages that asked for a stage 3 launch held other words, and neither was launched on.
- **What differs inside the study.** The 582 sessions of stage 3's first pass on MCPMark read "Run stage 3" before the brief. Every later session reads the brief alone: the rest of MCPMark on Haiku, the judge's sessions, and every episode on MCP-Atlas, on Sonnet and on Opus. So each confirmatory comparison is launched one way throughout. MCPMark on Haiku is the one cell that holds both, and its report gives the comparison again on the first pass's runs alone. The reruns of stages 1 and 2 were launched with the brief alone as well.
- **On no result.** Decided on what the harness shows a session. The first pass's partial result was known (flong ÷ code mode 0.840 in cost per successful run on MCPMark); no episode of the confirmatory set had run.

## Note on the judge's check and the order of what follows, written 10 December 2026 after the check and before any MCP-Atlas episode

- **The check's outcome.** The session judge gave the same pass or fail as pilot 11's judge on 55 of the 60 sample answers, passed 19 of the 19 controls that should pass, failed 19 of the 19 built from another task's claims, and failed all 16 with altered digits. It met the mark, at the mark on the sample, in one pass of 114 sessions with nothing changed. On all five answers where the two differ the session passes an answer pilot 11's judge failed, and pilot 11's second judge passed all five. The session judge grades MCP-Atlas.
- **Waves.** The runner pauses a lane once 80 of its answers have no grade. MCP-Atlas on Haiku therefore runs in two waves, each followed by its judging: the first 7 tasks of each of the 6 lanes (42 tasks, 462 episodes), then the other 73 tasks (803 episodes). The split follows the lanes' task order, which is the order of the hash of the task ids.
- **Order.** MCPMark on Haiku is finished on harness commit `504fa3b` before the commit that holds the session judge is checked out at the study's path. MCP-Atlas on Haiku follows, then Sonnet and then Opus, each on MCPMark first. No two runs on one benchmark overlap: a filesystem task's work folder is named for the task, and MCP-Atlas's containers share the memory Docker is given.
- **Blocks on Sonnet and Opus.** The runner has no shuffle of its own, so the blocks are consecutive thirds of the tasks in the order of the hash of their ids, the order MCP-Atlas's lanes already use: 17, 17 and 17 tasks on MCPMark and 38, 38 and 39 on MCP-Atlas, the same for both models (`session-run/stage4_lanes.py`).
