"""Write stage 2's result into the plan page: one figure with the contrasts, two charts beside it, the check of the
fixed flong build (cell d), and the lines elsewhere on the page that stage 2 settles.

    python page_stage2.py <index.html as it stood before stage 2> <stage 2 report.json, cells a to d> <the same with thrown episodes kept .json> <index.html out>

Every replacement must match exactly once, or nothing is written.
"""
import json, statistics as st, sys

before_path, report_path, keep_path, page_path = sys.argv[1:5]
page = open(before_path).read()
R, K = json.load(open(report_path)), json.load(open(keep_path))
S, C, cells = R["summary"], R["summary"]["contrasts"], R["summary"]["cells"]
stage2 = [r for r in R["rows"] if r["cell"] in "abc"]; check = [r for r in R["rows"] if r["cell"] == "d"]
assert len(stage2) == 150 and len(check) == 60 and not R["missing"], (len(stage2), len(check), R["missing"])


def swap(old, new, count=1):
    global page
    assert page.count(old) == count, (page.count(old), old[:90])
    page = page.replace(old, new)


pct = lambda v: ("+" if v > 0 else "−" if v < 0 else "") + f"{abs(v) * 100:.1f}%"
trio = lambda c: [round(c["change"] * 100, 1), round(c["ci"][0] * 100, 1), round(c["ci"][1] * 100, 1)]
span = lambda c: f"{pct(c['change'])} ({pct(c['ci'][0])} to {pct(c['ci'][1])})"
kilo = lambda v: f"{round(v / 1000):,}"
cents = lambda k: cells[k]["cost"] / cells[k]["episodes"] * 100
a, b, s_raw, s_flong, build = C["a: flong vs code mode"], C["b: flong vs code mode"], C["prompt on code mode"], C["prompt on flong (main)"], C["build (pilot prompt)"]
d, fix, again, level, rel = C["d: flong vs code mode"], C["fix on flong"], C["code mode again"], C["fixed build vs pilot build"], C["fix, relative to code mode"]
p11, bridge, standin = S["standin"]["pilot11"], S["standin"]["bridge"], S["standin"]
own_tool = lambda xs: sum(1 for x in xs if not x["outsideCalls"][0].startswith("Bash"))
thrown = [x for x in R["thrown"] if x["cell"] in "abc"]; thrown_d = [x for x in R["thrown"] if x["cell"] == "d"]; lost = R["lost"]
own, shell = own_tool(thrown), len(thrown) - own_tool(thrown)
old_cells, new_cells = ("a/raw", "a/flong-next", "c/flong-next"), ("b/raw", "b/flong-next", "d/raw", "d/flong-next")
old_refused, old_n = sum(cells[k]["fsRefusedEpisodes"] for k in old_cells), sum(cells[k]["episodes"] for k in old_cells)
new_refused, new_n = sum(cells[k]["fsRefusedEpisodes"] for k in new_cells), sum(cells[k]["episodes"] for k in new_cells)
chars_up = cells["c/flong-next"]["resultChars"] / cells["a/flong-next"]["resultChars"] - 1
input_up = cells["c/flong-next"]["inputCost"] / cells["a/flong-next"]["inputCost"] - 1
tok_med, tok_mean, secs = st.median(r["sessionTokens"] for r in stage2), st.mean(r["sessionTokens"] for r in stage2), st.median(r["seconds"] for r in stage2)
prompt = int(st.median(r["firstPrompt"] for r in stage2 if r["firstPrompt"]))
study_tokens = tok_mean * (4775 + 5055) / 2 / 1e9
kc = K["summary"]["contrasts"]
# code mode between its two runs with the study's prompt: the tasks that carry the difference
raw_b = {r["task"]: r["cost"] for r in R["rows"] if r["cell"] == "b" and r["arm"] == "raw"}; raw_d = {r["task"]: r["cost"] for r in check if r["arm"] == "raw"}
falls = sorted(raw_b, key=lambda t: raw_d[t] - raw_b[t])[:3]
rest = [t for t in raw_b if t not in falls]
raw_rest = sum(raw_d[t] for t in rest) / sum(raw_b[t] for t in rest) - 1
print(f"a {span(a)} | b {span(b)} | d {span(d)} | sentence on code mode {span(s_raw)} | on flong {span(s_flong)} | build {span(build)}")
print(f"fix on flong {span(fix)} | code mode again {span(again)} | fixed against pilot build {span(level)} | flong relative to code mode {span(rel)}")
print(f"refused {old_refused}/{old_n} then {new_refused}/{new_n}; result text {chars_up:+.0%}; input side {input_up:+.0%}; stage 2 thrown {len(thrown)} ({own} own tool, {shell} shell), lost {len(lost)}; the check thrown {len(thrown_d)}")
print(f"tokens {tok_med:,.0f} median, study {study_tokens:.2f} billion; code mode's three largest falls: {[t.split('/', 1)[1] for t in falls]}, without them {raw_rest:+.1%}")

# header
swap("revised 9 Dec 2026: Claude models only, answered by Claude Code sessions</div>", "revised 10 Dec 2026: Claude models only, answered by Claude Code sessions; stage 2 has run, flong is fixed and merged, and the prompt, the build and the stand-in are frozen</div>")
swap("4,775 to 5,055 episodes on the subscription, 0.6 to 0.8 million tokens each with one call a turn", f"4,775 to 5,055 episodes on the subscription, about {tok_med / 1e6:.1f} million tokens each with the shell-only stand-in")
swap("The first check of that set-up, the bridge, ran on 9 December and passed; its result comes first.",
     "The first check of that set-up, the bridge, ran on 9 December and passed. Stage 2 ran on 10 December: the shell-only stand-in passed its check, and merged main's flong came out dearer than pilot 11's build because a logged result held its text twice. flong was fixed the same day and checked on 60 more episodes: no result holds its text twice, and flong's cost is back at the level of pilot 11's build. The fix is merged (flong PR 82), and the prompt, the build and the stand-in's text were frozen in the protocol that day. Stage 2's result comes first, then the bridge's.")

# the figures
figures = f"""  <figure class="fig" id="n-stage2">
    <div class="fig-head"><span class="fno">Stage 2 · ran 10 Dec · 150 episodes, and 60 more on the fixed build · Haiku · MCPMark's 30 filesystem tasks</span><h3>Stage 2: the shell-only stand-in reproduces pilot 11; merged main's flong cost {pct(build['change'])[1:]} more than pilot 11's build, and a fix the same day removed the cause</h3></div>
    <div class="legend"><span><i class="sw dot ink"></i>Stage 2 sessions</span><span><i class="sw dot"></i>Earlier data, the same 30 tasks</span></div>
    <div class="scroll chart" id="c-nstage2"></div>
    <div class="tblwrap">
    <table>
      <thead><tr><th>Question</th><th>Result</th><th>Answer</th></tr></thead>
      <tbody>
        <tr><td>Does the shell-only stand-in reproduce pilot 11?</td><td>Cell a, pilot 11's build and prompt: flong against code mode {span(a)}; pilot 11's bills {span(p11)} on the same tasks. First requests equal the bill in {standin['firstRequestSame'][0]} of {standin['firstRequestSame'][1]} episodes. The same pass or fail in {standin['passAgree'][0]} of the {standin['passAgree'][1]} episodes where the API's five runs agreed. A session cost {standin['ratios']['cost']:.2f} of the API's mean, where the bridge's stand-in cost 0.76.</td><td>Yes</td></tr>
        <tr><td>Does the fs sentence remove the lost turn and move nothing else?</td><td>A read was refused in {old_refused} of {old_n} episodes with the old wording and in {new_refused} of {new_n} with the sentence. Cost: {span(s_raw)} on code mode, {span(s_flong)} on flong. Turns: {pct(C['prompt on code mode, turns']['change'])} and {pct(C['prompt on flong (main), turns']['change'])}.</td><td>In part: fewer lost turns, not none. No change in cost detected; the intervals are too wide to rule one out.</td></tr>
        <tr><td>Does merged main's flong behave like pilot 11's build?</td><td>Cell c against cell a, the same prompt: {span(build)}. Turns {pct(C['build (pilot prompt), turns']['change'])}, output {pct(C['build (pilot prompt), output tokens']['change'])}; the input side rose {input_up:.0%}. It passed {cells['c/flong-next']['pass']} of 30 tasks against {cells['a/flong-next']['pass']}. One program failed on a type error in each build.</td><td>No: as able, and dearer. Fixed the same day.</td></tr>
        <tr><td>Does the fix remove what merged main added?</td><td>Cell d, merged main with the fix: no result held its text twice, where {cells['b/flong-next']['doubledResults']} of {cells['b/flong-next']['results']} did in cell b. flong's results came to {kilo(cells['d/flong-next']['resultChars'])} thousand characters, against {kilo(cells['b/flong-next']['resultChars'])} thousand in cell b and {kilo(cells['a/flong-next']['resultChars'])} thousand on pilot 11's build. An episode cost {cents('d/flong-next'):.2f} cents, against {cents('b/flong-next'):.2f} in cell b and {cents('a/flong-next'):.2f} on pilot 11's build. Passes {cells['d/flong-next']['pass']} of 30, as in cell b; no program failed on the result's shape.</td><td>Yes: the cause is gone and flong costs what it did on pilot 11's build. How much of the fall is the fix is not settled by one run (next figure).</td></tr>
        <tr><td>What the study would run</td><td>Cell d, merged main with the fix and the study's prompt: flong against code mode {span(d)}. Before the fix, cell b: {span(b)}.</td><td></td></tr>
      </tbody>
    </table>
    </div>
    <figcaption>Change in summed cost with a 95% interval from resampling tasks; one run of each task. Cell a is pilot 11's flong build and prompt with both clients, cell b merged main's build and the study's prompt with both clients, cell c merged main's build and pilot 11's prompt with flong only. The plan said about 120 episodes; cell c adds 30 so that a change in flong can be put down to the build or to the prompt. Cell d is cell b again on merged main with the fix (flong PR 82, commit 5de48b9). The study's build is main at that PR's merge, e9a1d78; for the filesystem and Postgres servers the files it generates are byte for byte those cell d ran. In stage 2 {len(thrown)} episodes were thrown away and {len(lost)} lost, and in the check {len(thrown_d)}; all were run again. {own_tool(thrown) + own_tool(thrown_d)} of those sessions tried to call one of the benchmark's tools as their own, which Claude Code refuses, and {len(thrown) + len(thrown_d) - own_tool(thrown) - own_tool(thrown_d)} ran a command outside their instructions. With every first run kept in place of its rerun the build's effect is {span(kc['build (pilot prompt)'])}, cell d's is {span(kc['d: flong vs code mode'])}, and no reading changes.</figcaption>
  </figure>
  <figure class="fig" id="n-s2fix">
    <div class="fig-head"><span class="fno">The fix · 60 episodes · 10 Dec · merged main with flong PR 82</span><h3>With the fix flong costs what it did on pilot 11's build; code mode, which nothing changed, also cost less in this run</h3></div>
    <div class="legend"><span><i class="sw ink"></i>flong, fixed build</span><span><i class="sw"></i>flong, earlier builds</span><span><i class="sw tint"></i>Code mode</span></div>
    <div class="scroll chart w-mid" id="c-ns2fix" style="max-width:600px"></div>
    <figcaption>Cost per episode in cents, 30 episodes a bar. The fix: a tool whose result is one string still gives a program its content blocks and its <code>structuredContent</code>, and a logged or returned result now lists only the second, so its text is there once. Against cell b flong fell {span(fix)}. Code mode, the same in both cells, fell {span(again)}: three episodes that ran long in cell b ({', '.join(t.split('/', 1)[1] for t in falls)}) carry all of it, and without those tasks code mode is {pct(raw_rest)}. Two runs of one set-up can differ this much, so the check does not say how much of flong's fall is the fix: flong's cost relative to code mode's moved {span(rel)}. Against pilot 11's build, flong on the fixed build is {span(level)}.</figcaption>
  </figure>
  <div class="grid2">
    <figure class="fig" id="n-s2fs">
      <div class="fig-head"><span class="fno">Stage 2 · the prompt's sentence on Node's fs</span><h3>The sentence cut episodes with a refused read from {old_refused / old_n:.0%} to {new_refused / new_n:.0%}; it did not end them</h3></div>
      <div class="legend"><span><i class="sw"></i>Old wording</span><span><i class="sw ink"></i>With the sentence</span></div>
      <div class="scroll chart w-mid" id="c-ns2fs"></div>
      <figcaption>Share of episodes in which a program was refused a read with Node's fs, 30 episodes a bar. In pilot 11's bills the share was 77% for code mode and 69% for flong on the same tasks; sessions try it less often than the API's agent did.</figcaption>
    </figure>
    <figure class="fig" id="n-s2chars">
      <div class="fig-head"><span class="fno">Stage 2 · why merged main cost more, and the fix</span><h3>Merged main's flong handed the agent {chars_up:.0%} more result text than pilot 11's build; with the fix no result holds its text twice</h3></div>
      <div class="legend"><span><i class="sw ink"></i>In results that hold their text twice</span><span><i class="sw"></i>In other results</span></div>
      <div class="scroll chart w-mid" id="c-ns2chars"></div>
      <figcaption>Characters of tool results returned to the agent over 30 episodes. Pilot 11's build gives a program <code>{{ content: '…' }}</code>, the text once. Merged main gives the whole MCP result, <code>content</code> as a list of blocks and <code>structuredContent</code> beside it with the same text, as code mode's <code>callTool</code> does. In cell c {cells['c/flong-next']['doubledResults']} of {cells['c/flong-next']['results']} results held their text twice. One task, author_folders, carries 41% of the cost difference; without it the build's effect is +10.6% (−0.2% to +22.3%). An earlier count on this page gave 97 results: 20 of those were the agent reading flong's declarations file, which names <code>structuredContent</code>.</figcaption>
    </figure>
  </div>
"""
swap('  <figure class="fig" id="n-result">', figures + '  <figure class="fig" id="n-result">')

# the ladder
swap("""      <li class="decide"><span class="sn">Build and prompt</span><span class="amt">about 120</span>
        <p>The 30 filesystem tasks with pilot 11's flong build and merged main's as two clients, and the new fs sentence against the old.</p>
        <div class="gate"><b>Gate</b>Merged main's traces read for results used the wrong way. The lost turn gone, and nothing else moved. Then the prompt is frozen.</div></li>""",
     f"""      <li class="decide"><span class="sn">Build and prompt</span><span class="amt">210 done</span>
        <p>The 30 filesystem tasks in three cells: pilot 11's build and prompt, merged main's build and the study's prompt, and merged main's build with pilot 11's prompt on flong. Then 60 more on merged main with the fix. Ran on 10 Dec; {len(thrown) + len(thrown_d)} thrown away and {len(lost)} lost were run again.</p>
        <div class="gate"><b>Result</b>The shell-only stand-in reproduces pilot 11. The lost turn fell from {old_refused / old_n:.0%} of episodes to {new_refused / new_n:.0%}. Merged main's flong cost {pct(build['change'])[1:]} more than pilot 11's build; with the fix it costs the same. The build is frozen: main at the merge of flong PR 82 (e9a1d78).</div></li>""")
swap("At that rate the study's 4,775 to 5,055 episodes pass about 3.4 billion tokens, nearly all read from the cache. A stand-in with only the shell would cut it: the open decision below.",
     f"At that rate the study's 4,775 to 5,055 episodes would pass about 3.4 billion tokens. With the shell-only stand-in, stage 2's episodes passed a median {tok_med / 1e6:.2f} million tokens and took {secs:.0f} seconds; at their mean of {tok_mean / 1e6:.2f} million the study passes about {study_tokens:.1f} billion.")

# the tokens chart: the estimate becomes a measurement
swap("<h3>One call a turn cut an episode from 1.1 million tokens to 0.7 million; the shell-only stand-in should bring it near 0.2 million</h3>",
     f"<h3>One call a turn cut an episode from 1.1 million tokens to 0.7 million; the shell-only stand-in brought it to {tok_med / 1e6:.1f} million</h3>")
swap("['One call a turn · the bridge, 102',0.687,55,'f-ink'],['Shell-only stand-in · estimate',0.18,null,'f-tint']];",
     f"['One call a turn · the bridge, 102',0.687,55,'f-mute'],['Shell-only stand-in · stage 2, 150',{tok_med / 1e6:.3f},{secs:.0f},'f-ink']];")
swap("The last bar is an estimate and no measurement: the bridge's 102 episodes with the same calls and the shell-only stand-in's prompt of 5,518 tokens in place of 46,397. At that rate the whole study passes about 1.0 billion tokens where the bridge's rate gave 3.4 billion.",
     f"The last bar is stage 2's 150 episodes with the shell-only stand-in, whose prompt is {prompt:,} tokens as a workflow subagent in place of 46,397. At stage 2's mean of {tok_mean / 1e6:.2f} million tokens an episode the whole study passes about {study_tokens:.1f} billion tokens, where the bridge's rate gave 3.4 billion.")

# the stand-in's table
swap("<tr><td>Whole episodes</td><td>Not measured yet. The trial reached the new type the only way open to it, one headless Claude Code process per episode.",
     "<tr><td>Whole episodes, headless</td><td>Not usable. The trial reached the new type through one headless Claude Code process per episode.")
swap("<tr><td>What stage 2 uses</td><td>Subagents of the new type, started by the workflow as in the bridge, where the same commands ran without a refusal. The first episode runs alone, and the run stops there if the type is missing or the episode goes unanswered. Stage 2's 60 episodes on pilot 11's build and prompt are this stand-in's check against pilot 11.</td></tr>",
     f"<tr><td>In stage 2</td><td>Subagents of the new type, started by the workflow, answered 150 episodes with no command refused. Their prompt is {prompt:,} tokens. On pilot 11's build and prompt, first requests equal the bill in {standin['firstRequestSame'][0]} of {standin['firstRequestSame'][1]} episodes and flong against code mode is {pct(a['change'])}, against pilot 11's {pct(p11['change'])} on the same tasks. {own} sessions still tried to call one of the benchmark's tools as their own, and {shell} ran a command outside their instructions: thrown away and run again. In the check of the fixed build it was {len(thrown_d)} of {len(check) + len(thrown_d)}.</td></tr>")

# the faults table: the one stage 2's trial found
swap("<h3>Six faults surfaced in 102 episodes; each is fixed, and the episodes they touched were run again</h3>",
     "<h3>Six faults surfaced in the bridge's 102 episodes and a seventh in stage 2's trial; each is fixed</h3>")
swap("<td>The reader takes off the measured 2,080 tokens and 22 more; those first requests then equal the bill.</td></tr>",
     "<td>The reader takes off the measured 2,080 tokens and 22 more; those first requests then equal the bill.</td></tr>\n          <tr><td>An empty JSON object given as the input of the workspace listing was read as a path named <code>{}</code>, and the call failed. Found on 10 Dec in stage 2's trial.</td><td>64 of 123, 31 with code mode and 33 with flong</td><td>Fixed before stage 2's main run; none in its 161 answered episodes. The wasted turn took 1.6% of code mode's cost in the bridge and 1.7% of flong's. The bridge was not run again.</td></tr>")

# what the result will support
swap("Found by the bridge for Haiku on 51 MCPMark tasks: −13.0% on sessions, inside pilot 11's −17.7% to −0.1%. Not checked on Sonnet, Opus or MCP-Atlas.",
     f"Found by the bridge for Haiku on 51 MCPMark tasks: −13.0% on sessions, inside pilot 11's −17.7% to −0.1%. Found again in stage 2 with the shell-only stand-in on the 30 filesystem tasks: {pct(a['change'])} against {pct(p11['change'])}. Not checked on Sonnet, Opus or MCP-Atlas.")
swap("A session is not the API's agent: in the bridge it cost 0.76 of the API's mean.", f"A session is not the API's agent: it cost 0.76 of the API's mean in the bridge and {standin['ratios']['cost']:.2f} in stage 2.")
swap("in the bridge 6 of 122 episodes were thrown away for it and run again.", f"in the bridge 6 of 122 episodes were thrown away for it and run again, in stage 2 {len(thrown)} of 150, and in the check of the fixed build {len(thrown_d)} of {len(check) + len(thrown_d)}.")
swap("A result returned whole held its text twice, as section 0 expected; stage 2 counts what that costs.",
     f"A result returned whole held its text twice, as section 0 expected. Stage 2 counted what that costs: merged main's flong returned {chars_up:.0%} more result text than pilot 11's build and cost {pct(build['change'])[1:]} more. flong PR 82 takes the second copy out of a logged result; the check found none left.")

# the protocol amendments: written on 10 Dec
swap("<span class=\"fno\">Protocol amendments · not yet written</span><h3>PROTOCOL.md still describes the pilots; thirteen amendments are needed before stage 3</h3>",
     "<span class=\"fno\">Protocol amendments · written 10 Dec · committed as 9c792d5</span><h3>The amendment is written at the end of PROTOCOL.md; it has to be committed before the first stage 3 episode</h3>")
swap("One build for the whole study: merged main with PR #80, recorded as <code>1c14f10</code>. A change of build starts a new results folder and a new study.",
     "One build for the whole study: main at the merge of PR #82 (<code>e9a1d78</code>), recorded as <code>3ddacdb</code>, with the binary's checksum. The plan named main with PR #80; stage 2 found it printed a string result twice, and PR #82 changed that before any study episode. A change of build starts a new results folder and a new study.")
swap("Every episode of the study runs on one machine, named in the protocol.", "Every episode of the study runs on one machine: this Mac, named in the protocol with its system, Node and Docker versions.")
swap("Recorded in every episode as <code>prompt</code>; frozen after stage 2.", "Recorded in every episode as <code>prompt</code>. Checked in stage 2 and frozen on 10 Dec.")
swap("is thrown away and run again.</td></tr>", "is thrown away and run again. Counts are given by client, and every contrast is also computed with first runs kept.</td></tr>")
swap("quoted whole in the protocol: the shell is its only tool. Its text is frozen with the build and the prompt after stage 2.", "quoted whole in the protocol with its checksum: the shell is its only tool. Its text and the brief were frozen with the build and the prompt on 10 Dec.")
swap("Six models. Haiku 5 runs, DeepSeek 4, the other four 1. Holm correction over the models that finish.", "Three Claude models. Haiku 5 runs of each task with each client, Sonnet and Opus 1. Holm correction over the models that finish.")
swap("Haiku 2 low, 1 medium, 2 high and DeepSeek 2 low, 2 high on every task, by a fixed rule on model, task and run names. Sonnet, GPT and Opus at medium; GLM-5.4 at high. Effort is reported per level on the two cheap models as description (section 5).",
     "Haiku 2 low, 1 medium, 2 high on every task, by a fixed rule on model, task and run names, set on the session that answers. Sonnet and Opus at medium. Effort is reported per level on Haiku as description (section 5).")
swap("The same judge grades each answer once, in batches, as the run goes. Claude Sonnet grades a 5% sample to report agreement.",
     "The benchmark's claim judge grades each answer once, and with no API it is a session too. It is checked against pilot 11's judged answers first; the pass mark is a further amendment, and no MCP-Atlas episode runs before it.")
swap("The four larger models run in three blocks of shuffled tasks.", "Sonnet and Opus run in three blocks of shuffled tasks.")
swap("<figcaption>The protocol file is unchanged by this plan. Each amendment should be dated and committed before the first stage 2 episode, so the analysis stays registered.</figcaption>",
     "<figcaption>Written into PROTOCOL.md on 10 Dec as one dated amendment. It has three entries more than this table: the task set and the primary comparison; the statistics, where clients are compared inside one run and one client is never compared between two runs; and launches, each started by a message that asks for that run and nothing else. It was committed with the harness on 10 Dec as 9c792d5, before any stage 3 episode. The commit is not pushed yet.</figcaption>")

# the charts
rows = [["Pilot 11's bills · five runs", trio(p11), "mute"], ["Bridge · first stand-in", trio(bridge), "mute"], ["Cell a · pilot 11's build", trio(a), "ink"], ["Cell b · merged main", trio(b), "ink"], ["Cell d · fixed build", trio(d), "ink"],
        ["The sentence · code mode", trio(s_raw), "ink"], ["The sentence · flong", trio(s_flong), "ink"], ["The build · flong, c against a", trio(build), "ink"], ["The fix · flong, d against b", trio(fix), "ink"], ["Code mode again · d against b", trio(again), "ink"]]
fs = [[lab, cells[k]["fsRefusedEpisodes"], cells[k]["episodes"], cls] for lab, k, cls in (("Code mode · cell a", "a/raw", "f-mute"), ("flong, pilot 11's build · cell a", "a/flong-next", "f-mute"), ("flong, merged main · cell c", "c/flong-next", "f-mute"),
                                                                                       ("Code mode · cell b", "b/raw", "f-ink"), ("flong, merged main · cell b", "b/flong-next", "f-ink"), ("Code mode · cell d", "d/raw", "f-ink"), ("flong, fixed build · cell d", "d/flong-next", "f-ink"))]
chars = [[lab, cells[k]["doubledChars"], cells[k]["resultChars"]] for lab, k in (("flong, pilot 11's build · cell a", "a/flong-next"), ("flong, merged main · cell c", "c/flong-next"), ("flong, merged main · cell b", "b/flong-next"), ("flong, fixed build · cell d", "d/flong-next"),
                                                                                ("Code mode · cell a", "a/raw"), ("Code mode · cell b", "b/raw"), ("Code mode · cell d", "d/raw"))]
cost = [[lab, round(cents(k), 3), cls] for lab, k, cls in (("flong, pilot 11's build · cell a", "a/flong-next", "f-mute"), ("flong, merged main · cell c", "c/flong-next", "f-mute"), ("flong, merged main · cell b", "b/flong-next", "f-mute"), ("flong, fixed build · cell d", "d/flong-next", "f-ink"),
                                                           ("Code mode · cell a", "a/raw", "f-tint"), ("Code mode · cell b", "b/raw", "f-tint"), ("Code mode · cell d", "d/raw", "f-tint"))]
charts = """
/* stage 2: flong against code mode in five data sets, and what changed between cells */
forest('c-nstage2','n-stage2',__ROWS__,-40,45,[-30,-15,0,15,30],'Stage 2: cost of flong against code mode, and the effect of the prompt sentence, of the build and of the fix, with 95% intervals');

/* the fix: cost per episode by cell and client */
(function(){
  const D=__COST__;
  const W=480,rh=36,top=28,H=top+D.length*rh,x0=216,x1=400,X=v=>x0+(x1-x0)*v/0.6;
  const s=svg('c-ns2fix',W,H,'Cost per episode in cents for flong on three builds and for code mode, by stage 2 cell');
  [0,.2,.4,.6].forEach(v=>{el('line',{x1:X(v),x2:X(v),y1:top-6,y2:H-4,class:v?'grid':'base'},s);txt(s,X(v),14,v?v.toFixed(1)+'¢':'0',{class:'tick','text-anchor':'middle'});});
  D.forEach((d,i)=>{const y=top+i*rh+4;txt(s,x0-10,y+16,d[0],{class:'rowlab','text-anchor':'end'});bar(s,x0,y+2,X(d[1])-x0,20,d[2]);
    txt(s,X(d[1])+8,y+16,d[1].toFixed(2)+'¢',{class:d[2]==='f-ink'?'val':'valm'});hitRect(s,x0,y,x1-x0,rh-8,d[1].toFixed(3)+' cents an episode',d[0]);});
  table('n-s2fix',['Cell and client','Cost per episode, cents'],D.map(d=>[d[0],d[1].toFixed(3)]));
})();

/* stage 2: episodes with a refused fs read */
(function(){
  const D=__FS__;
  const W=480,rh=36,top=28,H=top+D.length*rh,x0=216,x1=400,X=v=>x0+(x1-x0)*v/0.75;
  const s=svg('c-ns2fs',W,H,'Share of stage 2 episodes in which a program was refused a read with fs, by cell and client');
  [0,.25,.5,.75].forEach(v=>{el('line',{x1:X(v),x2:X(v),y1:top-6,y2:H-4,class:v?'grid':'base'},s);txt(s,X(v),14,Math.round(v*100)+'%',{class:'tick','text-anchor':'middle'});});
  D.forEach((d,i)=>{const y=top+i*rh+4,v=d[1]/d[2];txt(s,x0-10,y+16,d[0],{class:'rowlab','text-anchor':'end'});bar(s,x0,y+2,X(v)-x0,20,d[3]);
    txt(s,X(v)+8,y+16,Math.round(v*100)+'%',{class:d[3]==='f-ink'?'val':'valm'});hitRect(s,x0,y,x1-x0,rh-8,d[1]+' of '+d[2]+' episodes',d[0]);});
  table('n-s2fs',['Cell and client','Episodes with a refused read','Episodes'],D.map(d=>[d[0],d[1]+' ('+Math.round(100*d[1]/d[2])+'%)',d[2]]));
})();

/* stage 2: characters of tool results returned to the agent */
(function(){
  const D=__CHARS__;
  const W=480,rh=36,top=28,H=top+D.length*rh,x0=216,x1=400,X=v=>x0+(x1-x0)*v/1200000,k=v=>num(Math.round(v/1000))+'k';
  const s=svg('c-ns2chars',W,H,'Characters of tool results returned to the agent in stage 2, by cell and client, split into results that hold their text twice and other results');
  [0,400000,800000,1200000].forEach(v=>{el('line',{x1:X(v),x2:X(v),y1:top-6,y2:H-4,class:v?'grid':'base'},s);txt(s,X(v),14,v?k(v):'0',{class:'tick','text-anchor':'middle'});});
  D.forEach((d,i)=>{const y=top+i*rh+4;txt(s,x0-10,y+16,d[0],{class:'rowlab','text-anchor':'end'});
    if(d[1])el('rect',{x:x0,y:y+2,width:X(d[1])-x0,height:20,class:'f-ink'},s);
    el('rect',{x:X(d[1])+(d[1]?1:0),y:y+2,width:X(d[2])-X(d[1])-(d[1]?1:0),height:20,class:'f-mute'},s);
    txt(s,X(d[2])+8,y+16,k(d[2]),{class:'val'});hitRect(s,x0,y,x1-x0,rh-8,k(d[2])+' characters, '+k(d[1])+' of them in results that hold their text twice',d[0]);});
  table('n-s2chars',['Cell and client','Characters of results','In results that hold their text twice'],D.map(d=>[d[0],num(d[2]),num(d[1])]));
})();
""".replace("__ROWS__", json.dumps(rows, ensure_ascii=False)).replace("__FS__", json.dumps(fs, ensure_ascii=False)).replace("__CHARS__", json.dumps(chars, ensure_ascii=False)).replace("__COST__", json.dumps(cost, ensure_ascii=False))
swap("\n/* later requests: session count less pilot 11's bill */", charts + "\n/* later requests: session count less pilot 11's bill */")

# stage 3's launcher, tried on 10 Dec
swap("The 51 tasks on this Mac can start first; MCP-Atlas and MCPMark's account tasks follow once installed.</p>",
     "The 51 tasks on this Mac can start first, 561 episodes; MCP-Atlas and MCPMark's account tasks follow once installed. The launcher is built: on 10 Dec three trial episodes ran what stage 2 had not (low effort, high effort, native tools), and each record joined to one session at the right level.</p>")

open(page_path, "w").write(page)
print("written")
