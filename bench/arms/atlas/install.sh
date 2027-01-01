#!/bin/sh
# Installs MCP-Atlas for the harness on this machine. It calls no model. The keys in the keys file
# (.work/atlas-keys.env, or ATLAS_KEYS), if there are any, are used once, to start their servers and read from them.
#
#   ATLAS_ROOT=<checkout of scaleapi/mcp-atlas at f8c0e6e> sh atlas/install.sh <MCP-Atlas.jsonl>
#
# <MCP-Atlas.jsonl> is the dataset's one parquet file (Hugging Face ScaleAI/MCP-Atlas at 8c563b55, sha256
# 2d7bc052...958d0) written out as JSON lines. What it leaves:
#   flong-atlas-env:1.2.8             the image the adapter starts a container of for every episode
#   .work/atlas/mcp_server_config.json  the servers' commands, each key written as ${NAME} as MCP-Atlas's template does
#   atlas/stub-tools.json             the tool lists of the servers that need a key (atlas/servers.mts)
#   .work/atlas/broken.json           the keyless tools that do not work from this machine (atlas/health.mts)
#   .work/atlas/keyed.json            the servers that run for real with the keys in the keys file (atlas/keyed.mts)
#   .work/atlas/tasks.json            the tasks and what this machine can serve of each (atlas/prepare.py)
#
# The image is MCP-Atlas's published sandbox after one start-up, which limits desktop-commander to /data, with every
# server started once so that its packages are resolved and cached. One thing is added to it. The published image
# (built 17 Nov 2026) installed its Python servers with version 2 of the MCP library, which eight of them (arxiv,
# calculator, cli-mcp-server, ddg-search, fetch, git, osm-mcp-server, pubmed) do not start on: the sandbox loads 94
# tools of its 132. Those servers pin their own version and not the library's. Here every server run with uvx is
# held to version 1 of the library (UV_CONSTRAINT in the server's environment, a file in the image), which is what
# the image's one server that names a version gets (twelvedata, 1.30.0). With it the 19 keyless servers start and
# list 132 tools.
#
# The weather and github servers are installed from GitHub when they start, which the image's npm cannot do
# ("GitFetcher requires an Arborist constructor"), so neither starts in the published image, with or without a key.
# The github server is built here from the commit MCP-Atlas pins, with the plain install npm would have run, and the
# config starts that build. The weather server is left as it is.
#
# The slack server is given a user token (SLACK_MCP_XOXP_TOKEN) in place of MCP-Atlas's two browser-session tokens.
set -e
cd "$(dirname "$0")/.."
jsonl=$1
[ -n "$jsonl" ] && [ -n "$ATLAS_ROOT" ] || { echo "usage: ATLAS_ROOT=<mcp-atlas checkout> sh atlas/install.sh <MCP-Atlas.jsonl>" >&2; exit 2; }
work=${ATLAS_WORK:-.work/atlas}
published=ghcr.io/scaleapi/mcp-atlas:1.2.8
image=${ATLAS_IMAGE:-flong-atlas-env:1.2.8}
template=$ATLAS_ROOT/services/agent-environment/src/agent_environment/mcp_server_template.json
mkdir -p "$work"

docker pull -q "$published"
docker rm -f atlas-install > /dev/null 2>&1 || true
docker run -d --name atlas-install -e SANDBOX_AUTH_TOKEN="$(openssl rand -hex 16)" "$published" > /dev/null
until docker logs atlas-install 2>&1 | grep -q "Application startup complete"; do
  docker ps -q -f name=atlas-install | grep -q . || { echo "the sandbox ended before it had started" >&2; exit 1; }
  sleep 2
done
docker exec atlas-install sh -c 'echo "mcp<2" > /agent-environment/uv-constraint.txt'
docker cp atlas-install:/agent-environment/src/agent_environment/mcp_server_config.json "$work/mcp_server_config.published.json"
github=$(.venv/bin/python -I - "$work" "$template" <<'PY'
import json, re, sys
work, template = sys.argv[1], json.load(open(sys.argv[2]))["mcpServers"]
config = json.load(open(f"{work}/mcp_server_config.published.json"))
servers = config["mcpServers"]
for name, entry in template.items():
    if "${" not in json.dumps(entry): continue
    # The sandbox wrote this entry from the same template, with nothing where each key goes.
    assert json.loads(re.sub(r"\$\{\w+\}", "", json.dumps(entry))) == servers[name], f"{name}: the image's entry is not the checkout's template"
    servers[name] = entry
servers["slack"]["env"] = {"SLACK_MCP_XOXP_TOKEN": "${SLACK_MCP_XOXP_TOKEN}"}
print(*servers["github"]["args"][-1].split("#"))
servers["github"].update(command="node", args=["/agent-environment/github-server/dist/cli.js"])
for server in servers.values():
    if server["command"] == "uvx": server.setdefault("env", {})["UV_CONSTRAINT"] = "/agent-environment/uv-constraint.txt"
json.dump(config, open(f"{work}/mcp_server_config.json", "w"), indent=2)
PY
)
docker exec atlas-install sh -c 'mkdir /agent-environment/github-server && cd /agent-environment/github-server && git init -q . && git fetch -q --depth 1 "$1" "$2" && git checkout -q FETCH_HEAD && npm install --no-audit --no-fund > /dev/null' sh $github
node atlas/servers.mts atlas-install "$work/mcp_server_config.json" atlas/stub-tools.json
# Nothing above may have written to the tasks' data.
if docker diff atlas-install | grep -E '^[ACD] /data(/|$)'; then echo "the start-up changed /data" >&2; exit 1; fi
docker commit atlas-install "$image" > /dev/null
docker rm -f atlas-install > /dev/null
ATLAS_IMAGE=$image node atlas/health.mts "$work/broken.json"
ATLAS_IMAGE=$image node atlas/keyed.mts "$jsonl" "$work/keyed.json"
.venv/bin/python -I atlas/prepare.py "$jsonl" "$work/tasks.json" "$work/broken.json" atlas/stub-tools.json "$work/keyed.json"
