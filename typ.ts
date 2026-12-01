import { readFileSync } from "node:fs";

export type Outcome = { kind: "answered"; answer: string } | { kind: "refused"; reason: string };

type Module = { memory: WebAssembly.Memory; start: () => void };

function parseModule({ exports }: WebAssembly.Instance): Module {
  const { memory, _start: start } = exports;
  if (!(memory instanceof WebAssembly.Memory) || typeof start !== "function") throw new Error("typ.wasm exports no memory and _start");
  return { memory, start: () => void start() };
}

export function run(request: string): Outcome {
  const stdin = Buffer.from(request);
  const [stdout, stderr]: Buffer[][] = [[], []];
  const exit = Symbol("exit");
  let offset = 0;
  let code = 0;
  let memory: WebAssembly.Memory;
  const transfer = (iovs: number, count: number, done: number, each: (at: number, length: number) => number) => {
    const view = new DataView(memory.buffer);
    let total = 0;
    for (let index = 0; index < count; index++) total += each(view.getUint32(iovs + 8 * index, true), view.getUint32(iovs + 8 * index + 4, true));
    view.setUint32(done, total, true);
    return 0;
  };
  const wasi = {
    environ_get: () => 0,
    environ_sizes_get: (count: number, size: number) => {
      const view = new DataView(memory.buffer);
      view.setUint32(count, 0, true);
      view.setUint32(size, 0, true);
      return 0;
    },
    fd_read: (_: number, iovs: number, count: number, done: number) => transfer(iovs, count, done, (at, length) => {
      const read = stdin.copy(new Uint8Array(memory.buffer), at, offset, offset + length);
      offset += read;
      return read;
    }),
    fd_write: (fd: number, iovs: number, count: number, done: number) => transfer(iovs, count, done, (at, length) => {
      (fd === 1 ? stdout : stderr).push(Buffer.from(new Uint8Array(memory.buffer, at, length)));
      return length;
    }),
    proc_exit: (status: number) => {
      code = status;
      throw exit;
    },
  };
  const module = parseModule(new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL("./typ.wasm", import.meta.url))), { wasi_snapshot_preview1: wasi }));
  memory = module.memory;
  try {
    module.start();
  } catch (error) {
    if (error !== exit) throw new Error(`typ: ${Buffer.concat(stderr).toString().trim()}`, { cause: error });
  }
  const text = Buffer.concat(stdout).toString();
  if (code === 0) return { kind: "answered", answer: text };
  if (code === 1) return { kind: "refused", reason: text };
  throw new Error(`typ exited ${code}: ${Buffer.concat(stderr).toString().trim()}`);
}
