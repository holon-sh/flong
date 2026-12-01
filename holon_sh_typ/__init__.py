import struct
from collections.abc import Callable
from dataclasses import dataclass
from importlib.resources import files
from typing import TypeAlias

from wasmtime import (
    Caller,
    Engine,
    Func,
    FuncType,
    Linker,
    Memory,
    Module,
    Store,
    WasmtimeError,
)


@dataclass(frozen=True)
class Answered:
    answer: str


@dataclass(frozen=True)
class Refused:
    reason: str


Outcome: TypeAlias = Answered | Refused


class _Exit(Exception):
    def __init__(self, code: int) -> None:
        self.code = code


def _memory(caller: Caller) -> Memory:
    memory = caller["memory"]
    if not isinstance(memory, Memory):
        raise TypeError("typ.wasm exports no memory")
    return memory


def run(request: str) -> Outcome:
    stdin = request.encode()
    stdout, stderr = bytearray(), bytearray()

    def transfer(
        caller: Caller,
        iovs: int,
        count: int,
        done: int,
        each: Callable[[Memory, int, int], int],
    ) -> int:
        memory = _memory(caller)
        total = 0
        for index in range(count):
            at, length = struct.unpack(
                "<II", memory.read(caller, iovs + 8 * index, iovs + 8 * index + 8)
            )
            total += each(memory, at, length)
        memory.write(caller, struct.pack("<I", total), done)
        return 0

    def fd_read(caller: Caller, fd: int, iovs: int, count: int, done: int) -> int:
        def each(memory: Memory, at: int, length: int) -> int:
            nonlocal stdin
            chunk, stdin = stdin[:length], stdin[length:]
            memory.write(caller, chunk, at)
            return len(chunk)

        return transfer(caller, iovs, count, done, each)

    def fd_write(caller: Caller, fd: int, iovs: int, count: int, done: int) -> int:
        def each(memory: Memory, at: int, length: int) -> int:
            (stdout if fd == 1 else stderr).extend(memory.read(caller, at, at + length))
            return length

        return transfer(caller, iovs, count, done, each)

    def environ_get(caller: Caller, environ: int, buffer: int) -> int:
        return 0

    def environ_sizes_get(caller: Caller, count: int, size: int) -> int:
        memory = _memory(caller)
        memory.write(caller, bytes(4), count)
        memory.write(caller, bytes(4), size)
        return 0

    def proc_exit(caller: Caller, code: int) -> None:
        raise _Exit(code)

    hosts: dict[str, Callable[..., int | None]] = {
        "environ_get": environ_get,
        "environ_sizes_get": environ_sizes_get,
        "fd_read": fd_read,
        "fd_write": fd_write,
        "proc_exit": proc_exit,
    }
    engine = Engine()
    module = Module(engine, (files(__name__) / "typ.wasm").read_bytes())
    linker = Linker(engine)
    for item in module.imports:
        if not isinstance(item.type, FuncType) or item.name is None:
            raise RuntimeError(
                f"typ.wasm imports {item.module}.{item.name}, which is not a function"
            )
        linker.define_func(
            item.module, item.name, item.type, hosts[item.name], access_caller=True
        )
    store = Store(engine)
    start = linker.instantiate(store, module).exports(store)["_start"]
    if not isinstance(start, Func):
        raise TypeError("typ.wasm exports no _start")
    code = 0
    try:
        start(store)
    except _Exit as exited:
        code = exited.code
    except WasmtimeError as fault:
        raise RuntimeError(f"typ: {stderr.decode().strip()}") from fault
    if code == 0:
        return Answered(stdout.decode())
    if code == 1:
        return Refused(stdout.decode())
    raise RuntimeError(f"typ exited {code}: {stderr.decode().strip()}")
