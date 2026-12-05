"""Turns the MCP-Atlas dataset into the task file the adapter reads.

    python atlas/prepare.py <MCP-Atlas.jsonl> <out tasks.json>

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
"""
import ast, json, re, sys
from pathlib import Path
from typing import List  # what the two functions below need, with ast, json and re

ATLAS = Path("/home/user/scaleapi/mcp-atlas")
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


def main(src, dst):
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
        out.append(dict(id=r["TASK"], prompt=r["PROMPT"], enabled=enabled, claims=extract_claims(r["GTFA_CLAIMS"]),
                        reference_answer=answer, reference_calls=used, keyless=keyless, runnable=keyless and not (set(used) & BROKEN_HERE)))
    Path(dst).write_text(json.dumps(out, indent=1))
    print(f"{len(out)} tasks; keyless {sum(t['keyless'] for t in out)}; runnable {sum(t['runnable'] for t in out)}")


if __name__ == "__main__":
    main(*sys.argv[1:3])
