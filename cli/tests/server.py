import json
import sys
from http.server import BaseHTTPRequestHandler, HTTPServer

mode, *arguments = sys.argv[1:]
PAGES = [
    {"tools": [{"name": "get_order", "inputSchema": {"type": "object"}}], "nextCursor": "1"},
    {"tools": [{"name": "argv", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object", "enum": arguments}}]},
]


def answer(request):
    if request["method"] == "initialize":
        version = request["params"]["protocolVersion"]
        result = {"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": {"name": "orders", "version": "1"}}
    else:
        result = PAGES[int((request.get("params") or {}).get("cursor", 0))]
    return json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result})


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["content-length"])))
        if mode == "html":
            self.reply(200, "text/html", "<html></html>")
        elif self.headers["authorization"] != "Bearer right":
            self.reply(401 if mode == "unauthorized" else 403, "text/plain", "", 'Bearer scope="read", error="insufficient_scope"')
        elif "id" not in request:
            self.reply(202, "text/plain", "")
        else:
            self.reply(200, "application/json", answer(request))

    def reply(self, status, kind, text, challenge=None):
        self.send_response(status)
        if challenge:
            self.send_header("www-authenticate", challenge)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(text)))
        self.end_headers()
        self.wfile.write(text.encode())

    def log_message(self, *_):
        pass


if mode == "stdio":
    for line in sys.stdin:
        request = json.loads(line)
        if "id" in request:
            print(answer(request), flush=True)
else:
    server = HTTPServer(("127.0.0.1", 0), Handler)
    print(server.server_port, flush=True)
    server.serve_forever()
