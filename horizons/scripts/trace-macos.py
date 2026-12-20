"""Run from horizons/ after a release build with the preview feature."""
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time
from threading import Timer
from contextlib import closing


def run(home, trace):
    env = dict(os.environ, HOME=str(home), TZ="UTC")
    env.pop("BEARING_TRACE", None)
    if trace:
        env["BEARING_TRACE"] = trace
    command = [Path("target/release/bearing-desktop").resolve(), "--demo", "--preview", "--inbox"]
    start = time.monotonic()
    with subprocess.Popen(command, env=env, cwd=home, stderr=subprocess.PIPE, text=True) as child:
        # A binary built without preview would otherwise wait for manual quit.
        timeout = Timer(90, child.kill)
        timeout.start()
        ready = False
        try:
            for line in child.stderr:
                if line.startswith("trace ready"):
                    ready = True
                    print("launch_us", round((time.monotonic() - start) * 1e6), flush=True)
                elif line.startswith("trace "):
                    print(line.strip(), flush=True)
            if child.wait() or (trace and not ready):
                raise RuntimeError("Demo preview failed. Rebuild with --features preview.")
        finally:
            timeout.cancel()


with tempfile.TemporaryDirectory() as directory:
    home = Path(directory)
    (home / "target").mkdir()
    run(home, False)
    profile = home / "Library/Application Support/Horizons/Demo"
    assert (profile / "data.db").is_file() and (home / "target/preview.png").is_file()
    with closing(sqlite3.connect(profile / "data.db")) as db, db:
        db.execute("PRAGMA foreign_keys=ON")
        n = 10000 - db.execute("SELECT count(*) FROM todos").fetchone()[0]
        db.execute("INSERT INTO projects(id,name) VALUES(1,'Test board')")
        db.execute("INSERT INTO board_columns VALUES(1,0,0,'Ready',0,0)")
        for i in range(1, n + 1):
            db.execute("INSERT INTO todos(id,title,sort_order) VALUES(?,?,?)",
                       (i, f"Task {i}", i + 100))
            db.execute("INSERT INTO placements(item,lane,notes,parent,project,board_column) "
                       "VALUES(?,5,?,?,?,?)",
                       (i, "x" * 4096, i - 1 if i % 2 == 0 else None,
                        1 if i <= 100 else None, 0 if i <= 100 else None))
    for _ in range(4):
        run(home, "launch")
    run(home, "journeys")
