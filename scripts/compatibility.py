"""Exercise a real pre-monitor archive without touching the user's XDG directories."""
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile


def projects(recorded, original):
    if isinstance(original, dict):
        return all(k in recorded and projects(recorded[k], v) for k, v in original.items())
    if isinstance(original, list):
        return len(recorded) == len(original) and all(
            projects(new, old) for new, old in zip(recorded, original)
        )
    return original == recorded


with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    env = dict(os.environ, XDG_DATA_HOME=temp, XDG_CONFIG_HOME=str(root / "config"))
    old = sys.argv[1]
    new = "target/release/mochida"

    def run(binary, *args):
        return subprocess.check_output([binary, *args], env=env)

    config = root / "config/mochida/config.toml"
    config.parent.mkdir(parents=True)
    config.write_bytes(run(old, "config", "defaults"))
    run(old, "--headless", "--samples", "2")
    run(old, "history", "export", root / "before")
    run(new, "config", "validate")
    run(new, "--headless", "--samples", "1")
    run(new, "history", "summary")
    run(new, "history", "export", root / "after")
    before, after = [
        [json.loads(line) for line in (root / f).read_bytes().splitlines()]
        for f in ("before", "after")
    ]
    assert len(before) == 2 and len(after) == 3 and projects(after[:2], before)
    db = root / "mochida/history.sqlite3"
    with sqlite3.connect(db) as connection:
        assert connection.execute("pragma integrity_check").fetchone() == ("ok",)
        assert connection.execute("pragma user_version").fetchone() == (2,)
        discoveries = connection.execute("select count(*) from dex").fetchone()[0]
        assert discoveries
    connection.close()
    run(new, "history", "clear", "--yes")
    with sqlite3.connect(db) as connection:
        assert connection.execute("select count(*) from frames").fetchone() == (0,)
        assert connection.execute("select count(*) from dex").fetchone() == (discoveries,)
    connection.close()
    run(new, "history", "reset-all", "--yes")
    with sqlite3.connect(db) as connection:
        assert connection.execute("select count(*) from dex").fetchone() == (0,)
    connection.close()
    print("Old config, two original frames, append, summary, integrity, clear and reset: OK")
