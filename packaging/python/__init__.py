import ctypes
import json
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Literal

Target = Literal["typescript", "python", "go"]
Tool = Mapping[str, object]


class Refused(ValueError):
    pass


@dataclass(frozen=True)
class Finding:
    rule: str
    tool: str
    message: str
    spec: str


def check(tools: Sequence[Tool]) -> list[Finding]:
    return [Finding(**finding) for finding in json.loads(_run({"check": tools}))]


def generate(target: Target, name: str, tools: Sequence[Tool], reserved: Sequence[str] = (), structured: bool = False) -> dict[str, str]:
    """No tool gets a Python or Go method whose name is in `reserved`. With `structured`, a tool whose output is a single string field answers its structured content too, not its whole result."""
    request = {"target": target, "name": name, "tools": tools, "reserved": reserved, "structured": structured}
    files: dict[str, str] = json.loads(_run({"generate": request}))
    return files


class _Outcome(ctypes.Structure):
    _fields_ = [("text", ctypes.c_void_p), ("length", ctypes.c_size_t), ("status", ctypes.c_int32)]


_library = ctypes.CDLL(str(Path(__file__).with_name("libflong.so")))
_library.flong_run.argtypes = [ctypes.c_char_p, ctypes.c_size_t]
_library.flong_run.restype = _Outcome
_library.flong_free.argtypes = [_Outcome]


def _plain(value: object) -> object:
    if isinstance(value, Mapping):
        return dict(value)
    if isinstance(value, Sequence) and not isinstance(value, (bytes, bytearray, memoryview)):
        return list(value)
    raise TypeError(f"Object of type {type(value).__name__} is not JSON serializable")


def _run(request: Mapping[str, object]) -> str:
    data = json.dumps(request, default=_plain).encode()
    outcome = _library.flong_run(data, len(data))
    text = ctypes.string_at(outcome.text, outcome.length).decode()
    _library.flong_free(outcome)
    if outcome.status == 0:
        return text
    raise Refused(text) if outcome.status == 1 else RuntimeError(f"flong: {text}")
