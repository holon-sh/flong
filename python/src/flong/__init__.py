import struct
from dataclasses import dataclass
from importlib.resources import files

from wasmtime import (
    Caller,
    Engine,
    ExitTrap,
    Func,
    FuncType,
    Linker,
    Memory,
    Module,
    Store,
    ValType,
    WasiConfig,
    WasmtimeError,
)


@dataclass
class Answered:
    answer: str


@dataclass
class Refused:
    reason: str


Outcome = Answered | Refused


def _parse(memory: object, start: object) -> tuple[Memory, Func]:
    if not isinstance(memory, Memory) or not isinstance(start, Func):
        raise TypeError("flong.wasm exports no memory and _start")
    return memory, start


def run(request: str) -> Outcome:
    stdin = request.encode()
    offset = 0
    stdout, stderr = bytearray(), bytearray()
    memory: Memory

    def fd_read(caller: Caller, fd: int, iovs: int, count: int, done: int) -> int:
        nonlocal offset
        total = 0
        for index in range(count):
            at, length = struct.unpack(
                "<II", memory.read(caller, iovs + 8 * index, iovs + 8 * index + 8)
            )
            chunk = stdin[offset : offset + length]
            memory.write(caller, chunk, at)
            offset += len(chunk)
            total += len(chunk)
        memory.write(caller, struct.pack("<I", total), done)
        return 0

    engine = Engine()
    linker = Linker(engine)
    linker.allow_shadowing = True
    linker.define_wasi()
    linker.define_func(
        "wasi_snapshot_preview1",
        "fd_read",
        FuncType([ValType.i32()] * 4, [ValType.i32()]),
        fd_read,
        access_caller=True,
    )
    wasi = WasiConfig()
    wasi.stdout_custom = stdout.extend
    wasi.stderr_custom = stderr.extend
    store = Store(engine)
    store.set_wasi(wasi)
    module = Module(engine, (files(__name__) / "flong.wasm").read_bytes())
    exports = linker.instantiate(store, module).exports(store)
    memory, start = _parse(exports["memory"], exports["_start"])
    code = 0
    try:
        start(store)
    except ExitTrap as exited:
        code = exited.code
    except WasmtimeError as fault:
        raise RuntimeError(f"flong: {stderr.decode().strip()}") from fault
    if code == 0:
        return Answered(stdout.decode())
    if code == 1:
        return Refused(stdout.decode())
    raise RuntimeError(f"flong exited {code}: {stderr.decode().strip()}")
