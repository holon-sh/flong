import { readFileSync } from "node:fs";

export function run(request) {
  const stdin = Buffer.from(request);
  const [stdout, stderr] = [[], []];
  let offset = 0;
  let code = 0;
  let memory;
  const transfer = (iovs, count, done, each) => {
    const view = new DataView(memory.buffer);
    let total = 0;
    for (let index = 0; index < count; index++) total += each(view.getUint32(iovs + 8 * index, true), view.getUint32(iovs + 8 * index + 4, true));
    view.setUint32(done, total, true);
    return 0;
  };
  const wasi = {
    environ_get: () => 0,
    environ_sizes_get: (count, size) => {
      const view = new DataView(memory.buffer);
      view.setUint32(count, 0, true);
      view.setUint32(size, 0, true);
      return 0;
    },
    fd_read: (_, iovs, count, done) => transfer(iovs, count, done, (at, length) => {
      const read = stdin.copy(new Uint8Array(memory.buffer), at, offset, offset + length);
      offset += read;
      return read;
    }),
    fd_write: (fd, iovs, count, done) => transfer(iovs, count, done, (at, length) => {
      (fd === 1 ? stdout : stderr).push(Buffer.from(new Uint8Array(memory.buffer, at, length)));
      return length;
    }),
    proc_exit: exit => {
      code = exit;
      throw wasi;
    },
  };
  const instance = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL("./typ.wasm", import.meta.url))), { wasi_snapshot_preview1: wasi });
  memory = instance.exports.memory;
  try {
    instance.exports._start();
  } catch (error) {
    if (error !== wasi) throw new Error(`typ: ${Buffer.concat(stderr).toString().trim()}`, { cause: error });
  }
  const answer = Buffer.concat(stdout).toString();
  if (code === 0) return answer;
  throw new Error(answer);
}
