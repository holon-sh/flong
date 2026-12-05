# Runs one model-written Python program. sandbox.mts starts it in a container that holds it to the
# Node sandbox's limits (see pythonArgs there). It takes the same messages as sandbox-child.mjs, as
# JSON lines: run and result arrive on stdin, ready, call and done leave on stdout. Both streams move
# to private descriptors first, so the program's own stdin and stdout cannot touch them by accident.
#
#   in:  {type: "run", code, arm: "raw" | "flong", servers: [{name}]}, {type: "result", id, result | error, errorName}
#   out: {type: "ready"}, {type: "call", id, server, name, arguments}, {type: "done", ok, output}

import ast
import asyncio
import importlib.util
import inspect
import io
import itertools
import json
import os
import pprint
import sys
import types
import typing

sys.path.insert(0, "/packages")  # mcp, which flong's client imports


class Raw:
    """servers.<name> in the raw arm. call_tool is sandbox-child.mjs's callTool: an error result
    raises, a structured result returns its structuredContent, anything else the raw result."""

    def __init__(self, call, server):
        self._call, self._server = call, server

    async def call_tool(self, name, arguments=None):
        result = await self._call(self._server, name, {} if arguments is None else arguments)
        if result.get("isError"):
            text = "\n".join(part["text"] for part in result.get("content") or [] if part.get("type") == "text")
            raise Exception(f"{name}: {text or 'the tool failed'}")
        return result["structuredContent"] if result.get("structuredContent") is not None else result


class Caller:
    """What flong's generated client calls: the MCP SDK's call_tool, through the relay."""

    def __init__(self, call, server):
        self._call, self._server = call, server

    async def call_tool(self, name, arguments=None):
        from mcp.types import CallToolResult

        return CallToolResult.model_validate(await self._call(self._server, name, {} if arguments is None else arguments))


def flong(caller, server):
    """flong's generated package servers/<server>, constructed with the caller."""
    spec = importlib.util.spec_from_file_location(f"servers.{server}", f"servers/{server}/__init__.py")
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    # The client is the class whose constructor takes the caller; flong names it after the server.
    # TypedDicts, the argument and result types, have no signature to look at.
    classes = [v for v in vars(module).values() if isinstance(v, type) and v.__module__ == spec.name and not typing.is_typeddict(v)]
    [client] = [v for v in classes if list(inspect.signature(v).parameters) == ["caller"]]
    return client(caller)


def relay_error(message):
    """The harness's error, under the name the TypeScript sandbox gives it; Error is Python's Exception."""
    name = message.get("errorName") or "Error"
    return (Exception if name == "Error" else type(name, (Exception,), {}))(message["error"])


async def main():
    stdin, stdout = os.dup(0), os.fdopen(os.dup(1), "w", encoding="utf-8")
    null = os.open(os.devnull, os.O_RDWR)
    os.dup2(null, 0)
    os.dup2(null, 1)
    loop = asyncio.get_running_loop()
    reader = asyncio.StreamReader(limit=1 << 30)
    await loop.connect_read_pipe(lambda: asyncio.StreamReaderProtocol(reader), os.fdopen(stdin, "rb", buffering=0))

    def send(message):
        stdout.write(json.dumps(message, allow_nan=False) + "\n")  # NaN is not JSON
        stdout.flush()

    pending, ids = {}, itertools.count(1)

    async def call(server, name, arguments):
        id = next(ids)
        pending[id] = loop.create_future()
        send({"type": "call", "id": id, "server": server, "name": name, "arguments": arguments})
        return await pending[id]

    async def listen():
        while line := await reader.readline():
            message = json.loads(line)
            future = pending.pop(message.get("id"), None)
            if future is None or future.done():
                continue
            if "error" in message:
                future.set_exception(relay_error(message))
            else:
                future.set_result(message["result"])

    send({"type": "ready"})
    start = json.loads(await reader.readline())
    listener = asyncio.create_task(listen())
    servers = types.SimpleNamespace(**{s["name"]: flong(Caller(call, s["name"]), s["name"]) if start["arm"] == "flong" else Raw(call, s["name"]) for s in start["servers"]})
    send({"type": "done", **await run(start["code"], servers)})
    listener.cancel()


async def run(code, servers):
    """The program as the body of `async def program(servers)`; what it printed and returned, or its error."""
    printed = io.StringIO()
    sys.stdout = sys.stderr = printed
    try:
        function = ast.parse("async def program(servers): pass")
        function.body[0].body = ast.parse(code, "<program>").body or [ast.Pass()]
        scope = {}
        exec(compile(ast.fix_missing_locations(function), "<program>", "exec"), scope)
        ok, value = True, await scope["program"](servers)
    except BaseException as error:
        ok, value = False, error
    output = printed.getvalue().removesuffix("\n")
    if ok and value is not None:
        output += ("\n" if output else "") + "=> " + (value if isinstance(value, str) else pprint.pformat(value, width=120, depth=8, sort_dicts=False))
    if not ok:
        output += ("\n" if output else "") + f"{type(value).__name__}: {value}"
    return {"ok": ok, "output": output}


asyncio.run(main())
