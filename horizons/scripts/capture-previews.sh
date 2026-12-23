#!/bin/sh
# Build with cargo build --locked -p bearing --features preview --no-default-features
# Optional arguments are output directory and preview executable, relative to horizons/.
set -eu
cd "$(dirname "$0")/.."
export TZ=UTC BEARING_EVENTKIT=0
unset BEARING_TRACE
python3 - "${1:-docs/baselines}" "${2:-target/debug/bearing-desktop}" <<'PY'
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

output, binary = (Path(arg).resolve() for arg in sys.argv[1:])
if sys.platform != "darwin" or not binary.is_file():
    sys.exit("Build the macOS preview executable first.")
output.mkdir(parents=True, exist_ok=True)
pages = {
    "horizons": "--horizons", "inbox": "--inbox", "today": "--today",
    "calendar": "--calendar", "day": "--hours", "week": "--days",
    "month": "--weeks", "year": "--months", "agenda": "--upcoming",
    "completed": "--completed", "trash": "--trash", "settings": "--settings",
    "board": None, "board-list": "--board-list",
}
for page, flag in pages.items():
    profile = "--board-demo" if page in {"board", "board-list"} else "--demo"
    for layout in ("wide", "narrow"):
        with TemporaryDirectory(prefix="bearing-preview-") as home:
            # Fixed clock also selects a light palette for the default System theme. Launch controls the two viewport sizes.
            filename = f"{page}-{layout}.png"
            frame = Path(home) / filename
            args = [binary, profile, "--preview", "--preview-now", "2026-12-20T10:30",
                    "--preview-out", frame]
            if flag:
                args.append(flag)
            if layout == "narrow":
                args.append("--narrow")
            subprocess.run(args, cwd=home, env=dict(os.environ, HOME=home),
                           check=True, timeout=45)
            (output / filename).write_bytes(frame.read_bytes())
            print(filename, flush=True)
PY
