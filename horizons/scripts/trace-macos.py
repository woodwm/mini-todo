"""Run from horizons/ after a release build with the preview feature."""
from datetime import datetime, timedelta, timezone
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


# Freeze the 17 Phase 4 examples independently of the evolving GUI demo.
# Entries are (title, lane, parent position, completed), with one-based positions.
EXAMPLES = [
    ("Become a professor", 4, None, False),
    ("Write a book", 4, None, False),
    ("Walk the Camino", 4, None, False),
    ("Publish three papers", 3, 1, False),
    ("Run a marathon", 3, None, False),
    ("Explore Japan", 3, None, False),
    ("Submit manuscript", 2, 4, False),
    ("Run 80 km", 2, 5, False),
    ("Plan Kyoto trip", 2, 6, False),
    ("Write introduction", 1, 7, False),
    ("Draft proposal", 1, None, False),
    ("Run 20 km", 1, 8, False),
    ("Book train tickets", 1, 9, True),
    ("Read two papers", 0, 10, False),
    ("Run 5 km", 0, 12, False),
    ("Call Mum", 0, None, False),
    ("Collect references", 0, 10, True),
]


def seed_examples(db, day):
    periods = [day, day - timedelta(days=day.weekday()), day.replace(day=1),
               day.replace(month=1, day=1), None]
    # Keep the migrated schema and preferences from the disposable bootstrap.
    # Recreate all data rows, including revision markers for the new tasks.
    with db:
        db.execute("DELETE FROM todos")
        db.execute("DELETE FROM projects")
        db.execute("DELETE FROM task_revisions")
        db.execute("DELETE FROM project_revisions")
        ids = {}
        for position, (title, lane, parent, done) in enumerate(EXAMPLES, 1):
            ids[position] = db.execute(
                "INSERT INTO todos(title,sort_order,completed) VALUES(?,?,?)",
                (title, position, done)).lastrowid
            period = periods[lane]
            db.execute("INSERT INTO placements(item,lane,period,parent) VALUES(?,?,?,?)",
                       (ids[position], lane, period.isoformat() if period else None,
                        ids.get(parent)))


def populate(db):
    with db:
        board = db.execute("INSERT INTO projects(name) VALUES('Test board')").lastrowid
        db.execute("INSERT INTO board_columns(project,col,position,name,color,collapsed) "
                   "SELECT ?,coalesce(max(col)+1,0),0,'Ready',0,0 FROM board_columns "
                   "WHERE project=?", (board, board))
        column, = db.execute("SELECT col FROM board_columns WHERE project=?", (board,)).fetchone()
        for i in range(1, 10001 - len(EXAMPLES)):
            db.execute("INSERT INTO todos(id,title,sort_order) VALUES(?,?,?)",
                       (i, f"Task {i}", i + 100))
            db.execute("INSERT INTO placements(item,lane,notes,parent,project,board_column) "
                       "VALUES(?,5,?,?,?,?)",
                       (i, "x" * 4096, i - 1 if i % 2 == 0 else None,
                        board if i <= 100 else None, column if i <= 100 else None))
    assert db.execute("SELECT count(*) FROM todos").fetchone() == (10000,)
    assert db.execute("SELECT count(*) FROM projects").fetchone() == (1,)
    assert db.execute("SELECT count(*) FROM placements WHERE project=? AND board_column=?",
                      (board, column)).fetchone() == (100,)
    assert db.execute("SELECT count(*) FROM placements WHERE lane=5 AND length(notes)=4096"
                      ).fetchone() == (10000 - len(EXAMPLES),)
    assert not db.execute("PRAGMA foreign_key_check").fetchall()


def main():
    with tempfile.TemporaryDirectory() as directory:
        home = Path(directory)
        (home / "target").mkdir()
        run(home, False)
        profile = home / "Library/Application Support/Horizons/Demo"
        assert (profile / "data.db").is_file() and (home / "target/preview.png").is_file()
        day = datetime.now(timezone.utc).date()
        backup, = (profile / "Snapshots").glob(f"{day} * daily.db")
        with closing(sqlite3.connect(profile / "data.db")) as db:
            db.execute("PRAGMA foreign_keys=ON")
            seed_examples(db, day)
            # Match the original daily backup taken before adding the large workload.
            with closing(sqlite3.connect(backup)) as snapshot:
                db.backup(snapshot)
                assert snapshot.execute("SELECT count(*) FROM todos").fetchone() == (len(EXAMPLES),)
            populate(db)
        assert backup.is_file()
        for _ in range(4):
            run(home, "launch")
        run(home, "journeys")


if __name__ == "__main__":
    main()
