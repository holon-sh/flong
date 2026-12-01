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
    elif request["method"] == "tools/list":
        result = PAGES[int((request.get("params") or {}).get("cursor", 0))]
    else:
        return json.dumps({"jsonrpc": "2.0", "id": request["id"], "error": {"code": -32601, "message": "unknown method"}})
    return json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result})


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["content-length"])))
        if self.headers["authorization"] != "Bearer a:b":
            self.reply(401, "text/plain", "")
        elif "id" not in request:
            self.reply(202, "text/plain", "")
        elif mode == "sse":
            self.reply(200, "text/event-stream", f"event: message\ndata: {answer(request)}\n\n")
        elif mode == "html":
            self.reply(200, "text/html", "<html></html>")
        else:
            self.reply(200, "application/json", answer(request))

    def reply(self, status, kind, text):
        self.send_response(status)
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
