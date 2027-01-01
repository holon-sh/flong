"""Turns the MCP-Atlas dataset into the task file the adapter reads.

    python atlas/prepare.py <MCP-Atlas.jsonl> <out tasks.json> [<broken.json> [<stub-tools.json> [<keyed.json>]]]

The input is the dataset's single parquet file (Hugging Face ScaleAI/MCP-Atlas, revision 8c563b55,
sha256 2d7bc052...958d0) written out as JSON lines, one row per task: TASK, PROMPT, ENABLED_TOOLS,
GTFA_CLAIMS, TRAJECTORY. Claims are split with MCP-Atlas's own extract_claims and clean_claim_text,
taken from services/scoring/score_claims.py without importing that module's dependencies.

Each task is classified by what this harness can serve without API keys:
  keyless   every enabled tool is on one of the 20 servers that need no key, or on one of the four
            servers MCP-Atlas's own sandbox never had (its harness drops those silently too)
  runnable  keyless, and the reference trajectory uses no tool that is broken in this network
            (weather does not start; whois needs port 43; DuckDuckGo and Wikipedia search are
            refused by the sites)
  installed this machine can serve it: the reference trajectory uses no broken tool and calls only
            keyless servers and keyed servers that run for real here (<keyed.json>, atlas/keyed.mts),
            and every other keyed server it enables has its tool list on file (<stub-tools.json>,
            atlas/servers.mts), so the adapter serves it as a stub
  stubbed   installed, not keyless, and the reference trajectory calls no keyed server
Its keyed servers are listed under real (they run for real here) and stubs (they do not).

The broken tools are the pilot machine's unless <broken.json> lists this machine's (atlas/health.mts).
MCP-Atlas's checkout is ATLAS_ROOT (default: the pilot machine's path).
"""
import ast, json, os, re, sys
from pathlib import Path
from typing import List  # what the two functions below need, with ast, json and re

ATLAS = Path(os.environ.get("ATLAS_ROOT", "/home/user/scaleapi/mcp-atlas"))
_src = (ATLAS / "services/scoring/score_claims.py").read_text()
_mod = ast.parse(_src)
exec("\n".join(ast.get_source_segment(_src, n) for n in _mod.body
               if getattr(n, "name", "") in ("clean_claim_text", "extract_claims")), globals())

KEYLESS = set("arxiv calculator cli-mcp-server clinicaltrialsgov-mcp-server context7 ddg-search desktop-commander fetch filesystem git "
              "mcp-code-executor mcp-server-code-runner memory met-museum open-library osm-mcp-server pubmed weather whois wikipedia".split())
ABSENT = {"rijksmuseum-server", "balldontlie", "f1-mcp-server", "anili"}
BROKEN_HERE = {"weather_find_weather_stations", "weather_get_current_weather", "weather_get_hourly_forecast", "weather_get_local_time",
               "weather_get_weather_alerts", "weather_get_weather_forecast", "whois_whois_domain", "whois_whois_as", "whois_whois_ip",
               "whois_whois_tld", "ddg-search_search", "wikipedia_search_wikipedia"}


def server(tool):
    return tool.split("_", 1)[0]


def main(src, dst, broken=None, stubs=None, keyed=None):
    broken_here = set(json.load(open(broken))["broken"]) if broken else BROKEN_HERE
    on_file = set(json.load(open(stubs))["servers"]) if stubs else set()
    real = set(json.load(open(keyed))["servers"]) if keyed else set()
    out = []
    for line in open(src):
        r = json.loads(line)
        enabled = [t if isinstance(t, str) else t["name"] for t in json.loads(r["ENABLED_TOOLS"])]
        traj = json.loads(r["TRAJECTORY"])
        used = [c["function"]["name"] for m in traj if isinstance(m, dict) and m.get("tool_calls") for c in m["tool_calls"]]
        answer = next((m["content"] for m in reversed(traj) if isinstance(m, dict) and m.get("role") == "assistant" and m.get("content")), "")
        if isinstance(answer, list):
            answer = "\n".join(p.get("text", "") for p in answer if isinstance(p, dict))
        keyless = {server(t) for t in enabled} <= KEYLESS | ABSENT
        keyed = sorted({server(t) for t in enabled} - KEYLESS - ABSENT)
        works = not (set(used) & broken_here)
        called = {server(t) for t in used}
        served = bool(keyed) and set(keyed) <= on_file | real and called <= KEYLESS | real and works
        out.append(dict(id=r["TASK"], prompt=r["PROMPT"], enabled=enabled, claims=extract_claims(r["GTFA_CLAIMS"]),
                        reference_answer=answer, reference_calls=used, keyless=keyless, runnable=keyless and works,
                        real=[s for s in keyed if s in real], stubs=[s for s in keyed if s not in real],
                        stubbed=served and called <= KEYLESS, installed=(keyless and works) or served))
    Path(dst).write_text(json.dumps(out, indent=1))
    print(f"{len(out)} tasks; keyless {sum(t['keyless'] for t in out)}; runnable {sum(t['runnable'] for t in out)}; stubbed {sum(t['stubbed'] for t in out)}; "
          f"installed {sum(t['installed'] for t in out)}, of which {sum(t['installed'] and not t['runnable'] and not t['stubbed'] for t in out)} call a keyed server")


if __name__ == "__main__":
    main(*sys.argv[1:6])
