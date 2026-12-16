#!/usr/bin/env python3
"""Prove the continuity checker fails on the defects it claims to catch.

    python3 scripts/continuity_fixtures.py

Each fixture is a tiny trace with exactly one defect. The checker must exit
non-zero on every one of them, and zero on the clean control. This is what keeps
a "0 problems" report honest: the detector has been shown to fire.
"""

import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
CHECK = os.path.join(HERE, "continuity.py")

BODY = dict(pid=1, start=1, kind=0, count=1, size=20, frame=0)


def body(n, x, y, life=1, kind=0):
    return dict(BODY, body=n, kind=kind, life=life, x=x, y=y)


def trace(*frames):
    return [{"ms": ms, "n": len(a), "a": a} for ms, a in frames]


FIXTURES = {
    "clean": trace(
            (0, [body(1, -30, 300, life=0)]),
            (100, [body(1, 20, 300, life=0)]),
            (200, [body(1, 40, 300)]),
            (300, [body(1, 55, 300)]),
    ),
    "appears_in_the_middle": trace(
            (0, [body(1, 40, 300)]),
            (100, [body(1, 45, 300), body(2, 400, 300, life=0)]),
            (200, [body(1, 50, 300), body(2, 410, 300)]),
    ),
    "vanishes_while_active": trace(
            (0, [body(1, 40, 300), body(2, 300, 320)]),
            (100, [body(1, 45, 300)]),
            (200, [body(1, 50, 300)]),
    ),
    "teleport": trace(
            (0, [body(1, 40, 300)]),
            (100, [body(1, 500, 300)]),
            (200, [body(1, 505, 300)]),
    ),
    "departs_from_the_middle": trace(
            (0, [body(1, 40, 300)]),
            (100, [body(1, 45, 300), body(2, 400, 300)]),
            (200, [body(1, 50, 300), body(2, 380, 300, life=2)]),
            (300, [body(1, 55, 300)]),
    ),
    "two_bodies_in_one_place": trace(
            (0, [body(1, 400, 300), body(2, 405, 302)]),
            (400, [body(1, 401, 300), body(2, 406, 302)]),
            (800, [body(1, 402, 300), body(2, 407, 302)]),
            (1_200, [body(1, 403, 300), body(2, 408, 302)]),
            (1_600, [body(1, 404, 300), body(2, 409, 302)]),
    ),
    "ghost_falls": trace(
            (0, [body(1, 40, 300), body(2, 60, 260, kind=8, life=2)]),
            (100, [body(1, 45, 300), body(2, 60, 290, kind=8, life=2)]),
            (200, [body(1, 50, 300)]),
    ),
}


def main():
    failures = []
    for name, frames in FIXTURES.items():
        with tempfile.NamedTemporaryFile("w", suffix=".jsonl", delete=False) as file:
            for frame in frames:
                file.write(json.dumps(frame) + "\n")
            path = file.name
        try:
            result = subprocess.run(
                [sys.executable, CHECK, path], capture_output=True, text=True
            )
        finally:
            os.unlink(path)
        fired = result.returncode != 0
        want = name != "clean"
        mark = "ok" if fired == want else "WRONG"
        print(f"{mark:5} {name:26} problems={'yes' if fired else 'no'}")
        if fired != want:
            failures.append(name)
    if failures:
        print(f"the checker answered wrongly for: {', '.join(failures)}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
