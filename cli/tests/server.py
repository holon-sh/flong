import json
import os
import sys
import time
from http.server import BaseHTTPRequestHandler, HTTPServer

mode, *arguments = sys.argv[1:]
mode, _, line_end = mode.partition("+")
if mode == "listed":
    pages = [open(path).read() for path in arguments]
elif mode == "pages":
    pages = ['[{"name":"get_order","description":"' + " " * 40000000 + '","inputSchema":{"type":"object"}}]'] * 2
else:
    names = arguments or ["get_order"]
    pages = ['[{"name":' + json.dumps(name) + ',"inputSchema":{"type":"object"}}]' for name in names]
negotiated = "2025-06-18"
PING = '{"jsonrpc":"2.0","id":"ping","method":"ping"}'
PONG = {"jsonrpc": "2.0", "id": "ping", "result": {}}


def answer(request):
    if request["method"] == "initialize":
        version = negotiated if mode == "events" else request["params"]["protocolVersion"]
        result = json.dumps({"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": {"name": os.environ.get("SERVER_NAME", "orders"), "version": "1"}})
    else:
        page = int((request.get("params") or {}).get("cursor", 0))
        more = ',"nextCursor":"' + str(page + 1) + '"' if page + 1 < len(pages) else ""
        result = '{"tools":' + pages[page] + more + "}"
    return '{"jsonrpc":"2.0","id":' + json.dumps(request["id"]) + ',"result":' + result + "}"


class Handler(BaseHTTPRequestHandler):
    ponged = False

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["content-length"])))
        if request == PONG:
            Handler.ponged = True
            return self.reply(202, "text/plain", "")
        initializing = request["method"] == "initialize"
        in_session = Handler.ponged and self.headers["mcp-session-id"] == "session" and self.headers["mcp-protocol-version"] == negotiated
        if self.headers["authorization"] != "Bearer right":
            self.reply(401 if mode == "unauthorized" else 403, "text/plain", "", {"www-authenticate": 'Bearer scope="read", error="insufficient_scope"'})
        elif mode == "events" and not initializing and not in_session:
            self.reply(400, "text/plain", "")
        elif mode == "oversized":
            self.reply(200, "application/json", " " * 70000000)
        elif "id" not in request:
            self.reply(202, "text/plain", "")
        elif mode == "silent":
            self.send_response(200)
            self.send_header("content-type", "text/event-stream")
            self.end_headers()
            while True:
                self.wfile.write(b": still here\n\n")
                time.sleep(1)
        elif mode in ("resumable", "stalling", "closing") and not initializing:
            Handler.streams = ["", "data: " + answer(request) + "\n\n"]
            self.close_stream("id: 1\nretry: 1100\ndata:\n\nid: 2\ndata: cut off")
        elif mode == "events":
            log = '{"jsonrpc":"2.0","method":"notifications/message","params":{"level":"info","data":"listing"}}'
            events = ["id: 1\ndata:", "data: " + PING, "data: " + log, "event: message\ndata: " + answer(request).replace(",", ",\ndata: ", 1)]
            self.reply(200, "text/event-stream", "".join(event + "\n\n" for event in events), {"mcp-session-id": "session"})
        else:
            self.reply(200, "Application/JSON", answer(request))

    def do_DELETE(self):
        time.sleep(60)

    def reply(self, status, kind, text, headers={}):
        text = text.replace("\n", line_end or "\n")
        self.send_response(status)
        for name, value in headers.items():
            self.send_header(name, value)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(text)))
        self.end_headers()
        self.wfile.write(text.encode())

    def close_stream(self, text):
        Handler.reopens = time.monotonic() + 1.1
        self.reply(200, "text/event-stream", text)

    def do_GET(self):
        resumes = self.headers["authorization"] == "Bearer right" and self.headers["last-event-id"] == "1"
        if mode == "resumable" and resumes and time.monotonic() >= Handler.reopens:
            self.close_stream(Handler.streams.pop(0))
        elif mode == "stalling" and resumes:
            self.reply(200, "text/event-stream", "retry: 0\n\n")
        else:
            self.reply(200, "text/html", "")

    def log_message(self, *_):
        pass


if mode in ("stdio", "listed"):
    for line in sys.stdin:
        request = json.loads(line)
        if "id" in request:
            print(PING, answer(request), sep="\n", flush=True)
            if json.loads(sys.stdin.readline()) != PONG:
                sys.exit("the ping was not answered")
else:
    server = HTTPServer(("127.0.0.1", 0), Handler)
    print(server.server_port, flush=True)
    server.serve_forever()
