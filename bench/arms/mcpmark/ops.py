"""MCPMark task setup, verification and cleanup, outside MCPMark's own pipeline.

Mirrors src/mcp_services/{filesystem,postgres}/*_state_manager.py and the task managers of
eval-sys/mcpmark (commit cd45b7f), without writing into the MCPMark checkout. Prints one JSON
object per call.

    python ops.py setup  <service/category/task> <slot>   -> {"service", "workdir" | "db", "uri"?}
    python ops.py verify <service/category/task> <state json>   -> {"pass", "stdout", "stderr"}
    python ops.py cleanup <state json>
"""
import json, os, shutil, subprocess, sys, time
from pathlib import Path

MCPMARK = Path(os.environ.get("MCPMARK_ROOT", "/home/user/eval-sys/mcpmark"))
WORK = Path(os.environ.get("MCPMARK_WORK", Path(__file__).resolve().parent.parent / ".work" / "mcpmark"))
PG = dict(host=os.environ.get("POSTGRES_HOST", "localhost"), port=os.environ.get("POSTGRES_PORT", "5432"),
          user=os.environ.get("POSTGRES_USERNAME", "postgres"), password=os.environ.get("POSTGRES_PASSWORD", "password"))


def task_dir(rel):
    service, rest = rel.split("/", 1)
    d = MCPMARK / "tasks" / service / "standard" / rest
    meta = json.loads((d / "meta.json").read_text())
    return service, d, meta.get("category_id", d.parent.name), meta.get("task_id", d.name)


def pg(db="postgres"):
    import psycopg2
    c = psycopg2.connect(dbname=db, **PG)
    c.autocommit = True
    return c


def pg_env(db):
    return {"POSTGRES_HOST": PG["host"], "POSTGRES_PORT": str(PG["port"]), "POSTGRES_USERNAME": PG["user"],
            "POSTGRES_PASSWORD": PG["password"], "POSTGRES_DATABASE": db}


def setup(rel, slot):
    service, d, cat, task = task_dir(rel)
    if service == "filesystem":
        root = WORK / "test_environments"
        src = root / cat
        if not src.exists():
            root.mkdir(parents=True, exist_ok=True)
            z = WORK / f"{cat}.zip"
            # storage.mcpmark.ai refuses urllib's user agent; curl gets through.
            subprocess.run(["curl", "-fsSL", "-o", str(z), f"https://storage.mcpmark.ai/filesystem/{cat}.zip"], check=True)
            subprocess.run(["unzip", "-o", "-q", str(z), "-d", str(root)], check=True)  # keeps mtimes
            shutil.rmtree(root / "__MACOSX", ignore_errors=True)
        dst = WORK / "runs" / f"filesystem_{cat}_{task}_{slot}"
        shutil.rmtree(dst, ignore_errors=True)
        shutil.copytree(src, dst)  # copy2 keeps mtimes, which time_classification needs
        return {"service": service, "workdir": str(dst)}
    if service == "postgres":
        # Postgres keeps 63 characters of a name. Cut the task's name, never the time: cut at the date, a long
        # task's database took the name of one a stopped run had left behind that day, and set-up failed.
        stamp = time.strftime('%Y%m%d%H%M%S')
        name = f"mcpmark_{cat}_{task}"[:63 - len(slot) - len(stamp) - 2] + f"_{slot}_{stamp}"
        c = pg()
        cur = c.cursor()
        cur.execute("SELECT 1 FROM pg_database WHERE datname=%s", (cat,))
        if cur.fetchone():
            # Two runners copying the same template at once: the second is refused while the first holds it.
            for attempt in range(60):
                try:
                    cur.execute("SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname=%s AND pid<>pg_backend_pid()", (cat,))
                    cur.execute(f'CREATE DATABASE "{name}" WITH TEMPLATE "{cat}"')
                    break
                except Exception as e:
                    if attempt == 59 or "being accessed by other users" not in str(e): raise
                    time.sleep(2)
        else:  # security/*, vectors/*: an empty database and the task's own preparation script
            cur.execute(f'CREATE DATABASE "{name}"')
            prep = d / "prepare_environment.py"
            if prep.exists():
                subprocess.run([sys.executable, str(prep)], cwd=d, check=True, timeout=300, env={**os.environ, **pg_env(name)},
                               stdout=subprocess.DEVNULL)
        c.close()
        return {"service": service, "db": name, "uri": f"postgresql://{PG['user']}:{PG['password']}@{PG['host']}:{PG['port']}/{name}"}
    raise SystemExit(f"unsupported service {service}")


def verify(rel, state):
    service, d, _, _ = task_dir(rel)
    env, cmd = os.environ.copy(), [sys.executable, str(d / "verify.py")]
    if service == "filesystem":
        env["FILESYSTEM_TEST_DIR"] = state["workdir"]
    else:
        env.update(pg_env(state["db"]))
        env["DATABASE_URL"] = f"postgresql://{PG['user']}@{PG['host']}:{PG['port']}/{state['db']}"
        cmd.append(state["db"])
    p = subprocess.run(cmd, capture_output=True, text=True, timeout=300, env=env, cwd=d)
    return {"pass": p.returncode == 0, "stdout": p.stdout[-3000:], "stderr": p.stderr[-2000:]}


def cleanup(state):
    if state.get("workdir"):
        shutil.rmtree(state["workdir"], ignore_errors=True)
    if state.get("db"):
        c = pg()
        cur = c.cursor()
        cur.execute("SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname=%s AND pid<>pg_backend_pid()", (state["db"],))
        cur.execute(f'DROP DATABASE IF EXISTS "{state["db"]}"')
        c.close()
    return {"ok": True}


if __name__ == "__main__":
    op = sys.argv[1]
    if op == "setup":
        out = setup(sys.argv[2], sys.argv[3])
    elif op == "verify":
        out = verify(sys.argv[2], json.loads(sys.argv[3]))
    elif op == "cleanup":
        out = cleanup(json.loads(sys.argv[2]))
    else:
        raise SystemExit(f"unknown op {op}")
    print(json.dumps(out))
