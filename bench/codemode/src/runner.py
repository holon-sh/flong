# Runs one code-mode program against the shop over HTTP:
#   python runner.py URL PROGRAM REFUSALS CLASS
# PROGRAM defines `async def main(shop)`; its printed output and return value go
# to stdout. Calls the generated client refuses before reaching the server
# (TypeError "invalid arguments") are appended to REFUSALS as JSON lines.
import asyncio
import importlib.util
import json
import sys
from pathlib import Path

from mcp import Client


class Logged:
    def __init__(self, inner, refusals):
        self._inner, self._refusals = inner, refusals

    def __getattr__(self, name):
        attribute = getattr(self._inner, name)
        if not callable(attribute):
            return attribute

        async def call(*args, **kwargs):
            try:
                return await attribute(*args, **kwargs)
            except TypeError as error:
                if "invalid arguments" in str(error):
                    with open(self._refusals, "a") as out:
                        out.write(json.dumps({"tool": name, "message": str(error), "args": kwargs}, default=str) + "\n")
                raise

        return call


async def run(url, program, refusals, client_class):
    sys.path.insert(0, str(Path(program).parent))
    spec = importlib.util.spec_from_file_location("program", program)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    async with Client(url) as client:
        result = await module.main(Logged(getattr(module, client_class)(client), refusals))
    if result is not None:
        print("=> " + (result if isinstance(result, str) else json.dumps(result, indent=1, default=str)))


try:
    asyncio.run(run(*sys.argv[1:5]))
except BaseException as error:
    while isinstance(error, BaseExceptionGroup) and len(error.exceptions) == 1:
        error = error.exceptions[0]
    print(f"{type(error).__name__}: {error}")
    sys.exit(1)
