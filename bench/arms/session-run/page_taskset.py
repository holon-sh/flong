"""Writes the task set decided on 10 December 2026 into the plan page.

    python -I page_taskset.py <index.html> <.work/atlas/tasks.json> <pilot machine's prepare.py>

The page's counts are checked against the task file before anything is written.
"""
import json, re, sys

page_path, tasks_path, pilot_prepare = sys.argv[1], sys.argv[2], sys.argv[3]

tasks = json.load(open(tasks_path))
KEYLESS = set("arxiv calculator cli-mcp-server clinicaltrialsgov-mcp-server context7 ddg-search desktop-commander fetch filesystem git "
              "mcp-code-executor mcp-server-code-runner memory met-museum open-library osm-mcp-server pubmed weather whois wikipedia".split())
NOT_SET_UP = {"airtable", "google-workspace", "notion", "slack"}
server = lambda call: call.split("_", 1)[0]
used = lambda t: {server(c) for c in t["reference_calls"]}
planned = [t for t in tasks if used(t) <= KEYLESS | NOT_SET_UP | {"mongodb", "github"}]
runs = [t for t in planned if t["installed"]]
pilot_broken = set(re.findall(r'"([^"]+)"', re.search(r"BROKEN_HERE\s*=\s*\{(.*?)\}", open(pilot_prepare).read(), re.S).group(1)))
seen = [t for t in runs if t["keyless"] and not set(t["reference_calls"]) & pilot_broken]
out = [t for t in planned if not t["installed"]]
no_service = [t for t in out if used(t) & NOT_SET_UP]
no_tool = [t for t in out if t not in no_service and any(c == "ddg-search_search" or c.startswith("weather_") for c in t["reference_calls"])]
no_standin = [t for t in out if t not in no_service and t not in no_tool]
by_service = {}
for t in no_service:
    key = " and ".join(sorted(used(t) & NOT_SET_UP))
    by_service[key] = by_service.get(key, 0) + 1
counts = dict(planned=len(planned), runs=len(runs), seen=len(seen), new=len(runs) - len(seen), no_service=len(no_service),
              no_tool=len(no_tool), no_standin=len(no_standin), installed_all=sum(t["installed"] for t in tasks), **by_service)
expected = {"planned": 210, "runs": 115, "seen": 19, "new": 96, "no_service": 68, "no_tool": 24, "no_standin": 3, "installed_all": 115,
            "airtable": 28, "google-workspace": 12, "notion": 15, "slack": 10, "notion and slack": 3}
assert counts == expected, counts
assert all(any(e.startswith("slack_") for e in t["enabled"]) for t in no_standin)

PX = 3.2


def bar(segments):
    x, parts = 0.0, []
    for n, kind, label in segments:
        w = n * PX
        fill, ink = {"new": ("var(--ink)", "var(--surface)"), "seen": ("var(--mute)", "var(--ink)"), "out": ("var(--wash)", "var(--ink-2)")}[kind]
        stroke = ";stroke:var(--axis)" if kind == "out" else ""
        parts.append(f'<rect x="{x:.1f}" y="0" width="{w - 1.5:.1f}" height="26" rx="3" style="fill:{fill}{stroke}"/>')
        if label:
            parts.append(f'<text x="{x + w / 2:.1f}" y="17" text-anchor="middle" style="fill:{ink}">{label}</text>')
        x += w
    return "".join(parts)


FIGURE = f"""  <figure class="fig" id="n-taskset">
    <div class="fig-head"><span class="fno">The task set · decided 10 Dec · before the first study episode</span><h3>166 of the 337 planned tasks run, and the 96 that are new to the study are all on MCP-Atlas</h3></div>
    <div class="legend"><span><i class="sw ink"></i>Runs, new to the study</span><span><i class="sw"></i>Runs, seen in the pilots</span><span><i class="sw hol"></i>Left out</span></div>
    <div class="scroll">
    <svg viewBox="0 0 720 160" role="img" aria-label="MCPMark: 51 of 127 planned tasks run, all seen in the pilots. MCP-Atlas: 115 of 210 run, 96 of them new." style="width:100%;min-width:560px;max-width:760px;height:auto;font:500 12px var(--body)">
      <text x="0" y="14" style="fill:var(--ink)">MCPMark · 127 planned · 51 run</text>
      <g transform="translate(0,22)">{bar([(51, "seen", "51 seen in the pilots"), (23, "out", "GitHub 23"), (28, "out", "Notion 28"), (25, "out", "browser 25")])}</g>
      <text x="0" y="78" style="fill:var(--ink)">MCP-Atlas · 210 planned · 115 run</text>
      <g transform="translate(0,86)">{bar([(96, "new", "96 new to the study"), (19, "seen", "19 seen"), (68, "out", "68 call a service not set up"), (24, "out", "24"), (3, "out", "")])}</g>
      <text x="662" y="130" text-anchor="end" style="fill:var(--ink-2)">24 call web search or weather, which fail on this network</text>
      <text x="672" y="148" text-anchor="end" style="fill:var(--ink-2)">3 enable Slack, which has no stand-in</text>
    </svg>
    </div>
    <div class="tblwrap">
    <table>
      <thead><tr><th>Benchmark</th><th>Planned</th><th>Runs</th><th>New to the study</th><th>Left out, and why</th></tr></thead>
      <tbody>
        <tr><td>MCPMark</td><td>127</td><td>51</td><td>0</td><td>23 need a GitHub organisation the tasks write to, 28 a Notion workspace they edit, 25 browser images that are not installed.</td></tr>
        <tr><td>MCP-Atlas</td><td>210</td><td>115</td><td>96</td><td>68 have a reference solution that calls a service not set up: Airtable 28, Notion 15, Google Calendar 12, Slack 10, Notion and Slack 3. 24 call web search or weather, which fail on this network. 3 enable Slack, whose tool list cannot be read without an account.</td></tr>
        <tr><td>Both</td><td>337</td><td>166</td><td>96</td><td>171</td></tr>
      </tbody>
    </table>
    </div>
    <figcaption>Decided on 10 December, before any study episode and on no result: setting up the accounts took more manual work than the experimenter would do, and Airtable's free plan allows 1,000 API calls a month. MongoDB and GitHub run for real, GitHub with a token that only reads public repositories. Every other server that needs a key is a stand-in: it lists the server's real tools and answers every call with an error. The registered comparison is confirmatory on the 96 new tasks. MCPMark's 51 tasks and MCP-Atlas's 19 shaped flong, and are reported beside them. With 96 new MCP-Atlas tasks in place of 191, its intervals are about 1.4 times as wide as planned, by task count alone. The change is a dated amendment in PROTOCOL.md, committed as 3123372 and not pushed.</figcaption>
  </figure>
"""

SWAPS = [
    ("and the stand-in are frozen</div>", "and the stand-in are frozen; 166 of the 337 planned tasks run</div>"),
    ('<span class="val">337</span><span class="sub">51 installed on this Mac; 70 in pilot 11</span>',
     '<span class="val">166</span><span class="sub">of 337 planned; 96 are new to the study, 70 ran in the pilots</span>'),
    ("4,775 to 5,055 episodes on the subscription", "About 2,340 to 2,490 episodes on the subscription"),
    ('  </div>\n  <figure class="fig" id="n-stage2">', '  </div>\n' + FIGURE + '  <figure class="fig" id="n-stage2">'),
    ("Stage 2's result comes first, then the bridge's.</p>",
     "On 10 December the task set was cut from 337 to 166, before any study episode: the first figure. Stage 2's result comes next, then the bridge's.</p>"),
    ("<td>4,775, or 5,055 if Opus goes past block 1</td>",
     "<td>About 2,340, or 2,490 if Opus goes past block 1, on the 166 tasks of 10 December (4,775 or 5,055 on the 337 first planned)</td>"),
    ('<td colspan="2">The 337 tasks, the two clients,', '<td colspan="2">The 337 tasks (cut to 166 on 10 December, first figure), the two clients,'),
    ("<tr><td>3. Where the tasks come from</td><td>Holds.</td></tr>",
     "<tr><td>3. Where the tasks come from</td><td>Superseded on 10 December: 166 of the 337 tasks run (first figure).</td></tr>"),
    ('<span class="sn">Haiku</span><span class="amt">3,707</span>', '<span class="sn">Haiku</span><span class="amt">1,826</span>'),
    ("All 337 tasks, five runs: two at low effort, one at medium, two at high, with native tools once. The 51 tasks on this Mac can start first, 561 episodes; MCP-Atlas and MCPMark's account tasks follow once installed.",
     "All 166 tasks, five runs: two at low effort, one at medium, two at high, with native tools once. MCPMark's 51 tasks start first, 561 episodes. MCP-Atlas's 115 follow, 1,265 episodes, once its grader has passed its check on sessions."),
    ('<span class="amt">1,068 to 1,348</span>', '<span class="amt">About 510 to 664</span>'),
    ("at their mean of 0.23 million the study passes about 1.2 billion.</figcaption>",
     "at their mean of 0.23 million the study passes about 1.2 billion. On the 166 tasks of 10 December the study is about 2,340 to 2,490 episodes, about 0.55 billion tokens at that mean.</figcaption>"),
    ("<h3>Six dedicated test accounts, seeded from Scale's exports</h3>", "<h3>Six accounts were planned; two are set up, MongoDB and GitHub</h3>"),
    ("Never use personal accounts: agents open pull requests and edit pages.</figcaption>",
     "On 10 December MongoDB was set up in a new account with Scale's dump, and GitHub with a token on the experimenter's own account that only reads public repositories. The other four were not set up.</figcaption>"),
    ("so a matching effect on the 267 answers the tuning objection.</figcaption>",
     "so a matching effect on the 267 answers the tuning objection. As run from 10 December: 70 seen and 96 new, all 96 on MCP-Atlas.</figcaption>"),
    ("<p>Most of the gap between 70 tasks and 337 is setup work, not money.</p>",
     "<p>Most of the gap between 70 tasks and 337 is setup work, not money. On 10 December the set-up stopped at 166 tasks: the first figure of this page.</p>"),
]

page = open(page_path).read()
for old, new in SWAPS:
    assert page.count(old) == 1, (page.count(old), old[:70])
    page = page.replace(old, new)
open(page_path, "w").write(page)
print(f"{len(SWAPS)} changes written to {page_path}")
