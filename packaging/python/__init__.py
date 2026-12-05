import ctypes
import json
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Literal, Union

Target = Literal["typescript", "python", "go"]
Tool = Mapping[str, object]


class Refused(ValueError):
    pass


@dataclass(frozen=True)
class ParameterDescription:
    """A parameter is a member of the [input schema](https://modelcontextprotocol.io/specification/2025-11-25/schema#tool-inputschema)'s [properties](https://json-schema.org/draft/2020-12/json-schema-core#section-10.3.2.1), and its [description](https://json-schema.org/draft/2020-12/json-schema-validation#section-9.1) is the schema's own."""

    tool: str
    parameter: str
    spec: str


@dataclass(frozen=True)
class BehaviorHints:
    """The hints are those of [ToolAnnotations](https://modelcontextprotocol.io/specification/2025-11-25/schema#toolannotations)."""

    tool: str
    spec: str


@dataclass(frozen=True)
class OutputSchema:
    """See [outputSchema](https://modelcontextprotocol.io/specification/2025-11-25/schema#tool-outputschema)."""

    tool: str
    spec: str


@dataclass(frozen=True)
class DistinctDescription:
    tool: str
    earlier: str
    spec: str


Finding = Union[ParameterDescription, BehaviorHints, OutputSchema, DistinctDescription]

_RULES: Mapping[str, type[Finding]] = {
    "parameter-description": ParameterDescription,
    "behavior-hints": BehaviorHints,
    "output-schema": OutputSchema,
    "distinct-description": DistinctDescription,
}


def check(tools: Sequence[Tool]) -> list[Finding]:
    found: list[dict[str, str]] = json.loads(_run({"check": tools}))
    return [_RULES[finding.pop("rule")](**finding) for finding in found]


def generate(target: Target, name: str, tools: Sequence[Tool]) -> dict[str, str]:
    files: dict[str, str] = json.loads(_run({"generate": {"target": target, "name": name, "tools": tools}}))
    return files


class _Outcome(ctypes.Structure):
    _fields_ = [("text", ctypes.c_void_p), ("length", ctypes.c_size_t), ("status", ctypes.c_int32)]


_library = ctypes.CDLL(str(Path(__file__).with_name("libflong.so")))
_library.flong_run.argtypes = [ctypes.c_char_p, ctypes.c_size_t]
_library.flong_run.restype = _Outcome
_library.flong_free.argtypes = [_Outcome]


def _run(request: Mapping[str, object]) -> str:
    data = json.dumps(request).encode()
    outcome = _library.flong_run(data, len(data))
    text = ctypes.string_at(outcome.text, outcome.length).decode()
    _library.flong_free(outcome)
    if outcome.status == 0:
        return text
    raise Refused(text) if outcome.status == 1 else RuntimeError(f"flong: {text}")
