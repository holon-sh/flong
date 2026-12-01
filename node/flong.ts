import { readFileSync } from "node:fs";

export type Outcome = { kind: "answered"; answer: string } | { kind: "refused"; reason: string };

export function run(request: string): Outcome {
  const stdin = Buffer.from(request);
  const [stdout, stderr]: Buffer[][] = [[], []];
  let offset = 0;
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
      throw status;
    },
  };
  const { exports } = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL("./flong.wasm", import.meta.url))), { wasi_snapshot_preview1: wasi });
  const { memory: exported, _start: start } = exports;
  if (!(exported instanceof WebAssembly.Memory) || typeof start !== "function") throw new Error("flong.wasm exports no memory and _start");
  memory = exported;
  let status: unknown = 0;
  try {
    start();
  } catch (thrown) {
    status = thrown;
  }
  const text = (written: Buffer[]) => Buffer.concat(written).toString();
  switch (status) {
    case 0:
      return { kind: "answered", answer: text(stdout) };
    case 1:
      return { kind: "refused", reason: text(stdout) };
    default:
      throw new Error(`flong: ${text(stderr).trim()}`, { cause: status });
  }
}
