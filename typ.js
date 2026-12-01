import { readFileSync } from "node:fs";

const EBADF = 8;
const ENOSYS = 52;

class Exit {
  constructor(code) {
    this.code = code;
  }
}

export function run(request) {
  const stdin = Buffer.from(request);
  const written = { 1: [], 2: [] };
  let offset = 0;
  let memory;
  const view = () => new DataView(memory.buffer);
  const vectors = (iovs, count) => Array.from({ length: count }, (_, index) => [view().getUint32(iovs + 8 * index, true), view().getUint32(iovs + 8 * index + 4, true)]);
  const wasi = {
    environ_get: () => ENOSYS,
    environ_sizes_get: () => ENOSYS,
    fd_read: (fd, iovs, count, read) => {
      if (fd !== 0) return EBADF;
      const start = offset;
      for (const [at, length] of vectors(iovs, count)) {
        const chunk = stdin.subarray(offset, offset + length);
        new Uint8Array(memory.buffer).set(chunk, at);
        offset += chunk.length;
      }
      view().setUint32(read, offset - start, true);
      return 0;
    },
    fd_write: (fd, iovs, count, wrote) => {
      if (!written[fd]) return EBADF;
      let total = 0;
      for (const [at, length] of vectors(iovs, count)) {
        written[fd].push(Buffer.from(new Uint8Array(memory.buffer, at, length)));
        total += length;
      }
      view().setUint32(wrote, total, true);
      return 0;
    },
    proc_exit: code => {
      throw new Exit(code);
    },
  };
  const instance = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL("./typ.wasm", import.meta.url))), { wasi_snapshot_preview1: wasi });
  memory = instance.exports.memory;
  let code = 0;
  try {
    instance.exports._start();
  } catch (error) {
    if (!(error instanceof Exit)) throw error;
    code = error.code;
  }
  const [stdout, stderr] = [1, 2].map(fd => Buffer.concat(written[fd]).toString());
  if (code === 0) return stdout;
  throw new Error(code === 1 ? stdout : `typ exited with ${code}: ${stderr}`);
}
