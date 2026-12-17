#!/usr/bin/env python3
"""Exercise each failure mode in the submitted-frame checker."""
import json
import tempfile
from pathlib import Path

from continuity import check, intersect


def body(body_id, x, y, life=1, kind=0, origin=0):
    return dict(body=body_id, pid=body_id, start=body_id, kind=kind, life=life,
                frame=0, count=1, size=20, x=x, y=y, origin=origin)


def frame(ms, *actors, zoom=1, width=960, height=540, replay=0, sample=1, partial=False):
    ox = (960 - width // zoom) // 2
    oy = (540 - height // zoom) // 2
    clip = [0, 30, width, height - 29]
    stamps = []
    for a in actors:
        size = a["size"] * zoom
        x = (a["x"] - ox) * zoom - size // 2
        y = (a["y"] - oy) * zoom - size // 2
        bounds = [x + zoom, y + zoom, x + size - zoom, y + size - zoom]
        covered = intersect([x, y, x + size, y + size], clip)
        stamps.append(dict(a, stamp=[x, y, size], bounds=bounds if covered else None,
                           visible=intersect(bounds, clip)))
    return dict(version=2, ms=ms, us=(100 + ms) * 1000, sample=sample, partial=partial,
                field=True, initialized=True, replay=replay, fixed=replay, view=[ox, oy, zoom, 0, 0],
                clip=clip, a=stamps, n=len(stamps), output=[width, height, 1])


def bad_crop():
    f = frame(30, body(1, 30, 320))
    f["a"][0]["visible"][1] = 1
    return f


FIXTURES = [
    ("uneven updates, zoom, resize, replay", None, [
        frame(0, body(1, 120, 320), body(2, -34, 350, 0)),
        frame(16, body(1, 121, 320), body(2, -32, 350, 0), zoom=2),
        frame(49, body(1, 124, 320), body(2, -30, 350, 0), width=800, height=490),
        frame(449, body(1, 156, 320), body(2, -12, 350, 0)),
        frame(482, body(1, 700, 320), replay=1, sample=0),
        frame(514, body(1, 700, 320), replay=1, sample=0),
    ]),
    ("small impossible jump", "jump", [frame(0, body(1, 120, 320)),
                                       frame(16, body(1, 127, 320))]),
    ("invalid intermediate footprint in replay", "terrain", [
        frame(0, body(1, 500, 320), replay=1)]),
    ("dry centre with wet paw", "terrain", [
        frame(0, body(1, 495, 320))]),
    ("swept foot through obstacle", "terrain", [
        frame(0, body(1, 497, 320)), frame(100, body(1, 503, 320))]),
    ("starts mid-village", "appearance", [
        frame(0, body(1, 120, 320)), frame(33, body(1, 120, 320), body(2, 250, 320, 0))]),
    ("exit before sprite clears the edge", "retirement", [
        frame(0, body(1, -2, 320, 2)), frame(33)]),
    ("incomplete sample loses a body", "degraded_loss", [
        frame(0, body(1, 120, 320)), frame(33, partial=True, sample=2)]),
    ("ghost using stale anchor", "ghost_origin", [
        frame(0, body(1, 120, 320)),
        frame(33, body(1, 120, 320), body(2, 170, 320, 2, 8, 1))]),
    ("ghost using last pose", None, [
        frame(0, body(1, 120, 320)),
        frame(33, body(1, 120, 320), body(2, 121, 320, 2, 8, 1))]),
    ("standing overlap", "standing_overlap", [
        frame(t, body(1, 120, 320), body(2, 124, 322)) for t in (0, 100, 500, 1000)]),
    ("inconsistent crop", "clipping", [bad_crop()]),
]


def main():
    # A single blocked column makes the swept-path fixture reproducible. The
    # real trace includes every authored terrain row under the sprite's feet.
    terrain = [[[-34, 500], [501, 994]] for _ in range(540)]
    failures = []
    with tempfile.TemporaryDirectory() as root:
        path = Path(root) / "fixture.jsonl"
        for name, code, frames in FIXTURES:
            header = dict(version=2, terrain=terrain)
            if name == "dry centre with wet paw":
                header["geometry"] = dict(
                    cave=[435, 444, 528], meadow=252, houses=[], fences=[],
                    bridge=[589, 348, 49], river=[[500, 1] for _ in range(540)],
                )
            data = [header] + [dict(f, sequence=i) for i, f in enumerate(frames, 1)]
            path.write_text("".join(json.dumps(row) + "\n" for row in data))
            report, findings = check(path)
            passed = report.get(code, 0) > 0 if code else report["problems"] == 0
            print(f"{'ok' if passed else 'FAIL'}  {name}")
            if not passed:
                failures.append((name, findings))
    if failures:
        print(failures)
    return bool(failures)


if __name__ == "__main__":
    raise SystemExit(main())
