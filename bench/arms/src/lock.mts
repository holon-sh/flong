// One writer per records file. The runner (src/run.mts) holds the lock for as long as it runs and
// src/judge-batch.mts for as long as it grades, so neither reads a file the other is about to rewrite: a runner
// started while a batch was out had its episodes dropped by the judge's rewrite, and ran and billed them again.
//
// The lock is <file>.lock, holding its holder's process id and name, made with an exclusive create: of processes
// started together exactly one gets it. A lock whose holder is no longer running is taken over by one process at a
// time (<file>.lock.takeover). Removing a stale lock and then making a new one, with nothing between the starters,
// let a second starter remove the first one's fresh lock, and both ran.

import fs from "node:fs";

const alive = (pid: number) => { try { process.kill(pid, 0); return true; } catch (e) { return (e as NodeJS.ErrnoException).code === "EPERM"; } };
const read = (f: string) => { try { return fs.readFileSync(f, "utf8"); } catch { return ""; } };
const create = (f: string, text: string) => {
  try { fs.writeFileSync(f, text, { flag: "wx" }); return true; } catch (e) { if ((e as NodeJS.ErrnoException).code === "EEXIST") return false; throw e; }
};

// Takes the lock on `file` for this process, named `who`, or throws saying who holds it. Returns the release, which
// also runs when the process exits.
export function lockFile(file: string, who: string): () => void {
  const lock = file + ".lock", mine = `${process.pid} ${who}`;
  const busy = (held: string) => {
    const [pid, ...name] = held.trim().split(" ");
    return new Error(`${name.join(" ") || "another runner"}${pid ? ` (pid ${pid})` : ""} is working on ${file}: wait for it to end, then run this again`);
  };
  if (!create(lock, mine)) {
    const held = read(lock), pid = Number(held.trim().split(" ")[0]);
    // No process id in it: the lock is being written, or was released, this instant.
    if (!(pid > 0) || alive(pid)) throw busy(held);
    const gate = lock + ".takeover";
    if (!create(gate, String(process.pid))) throw new Error(`another process is taking over the lock a finished run left on ${file}: run this again (if nothing is running, delete ${gate})`);
    try {
      if (read(lock) !== held) throw busy(read(lock));
      fs.rmSync(lock, { force: true });
      if (!create(lock, mine)) throw busy(read(lock));
    } finally { fs.rmSync(gate, { force: true }); }
  }
  const release = () => { try { if (read(lock) === mine) fs.rmSync(lock); } catch {} };
  process.on("exit", release);
  return release;
}
