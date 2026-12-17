#!/usr/bin/env python3
"""Verify submitted Mochida village frames and their raster geometry.

Set MOCHIDA_FRAME_TRACE to a new path. Pair the trace with the native recording
to verify what the Wayland compositor displayed and its presentation cadence.
"""

import argparse
import itertools
import json
import math
from collections import Counter

MAX_PACE = 132
W = 960
OVERLAP_MS = 900


def intersect(a, b):
    out = [max(a[0], b[0]), max(a[1], b[1]), min(a[2], b[2]), min(a[3], b[3])]
    return out if out[0] < out[2] and out[1] < out[3] else None


def supports(geometry, x, y, size):
    cliff, cave, bottom = geometry["cave"]
    if x < 0 or x >= W:
        return geometry["meadow"] <= y <= bottom
    if cave <= y < bottom:
        return True
    if not geometry["meadow"] <= y < cave:
        return False
    for hx, hy, shop in geometry["houses"]:
        dx = x - hx
        roof_top = hy - 58 + max(abs(dx) - 37, 0)
        roof_base = hy - 31 - max(abs(dx) - 46, 0) // 2
        if (
            (abs(dx) <= 60 and roof_top <= y <= roof_base + 4)
            or (abs(dx) <= 53 and hy - 40 <= y <= hy + 3)
            or (abs(dx) <= 17 and hy + 3 <= y < hy + 6)
            or (shop and -35 <= dx <= -19 and hy - 71 <= y < hy - 33)
        ):
            return False
    sole, foot = size * 5 // 24, y + size // 3
    for fx, fy, posts in geometry["fences"]:
        if fy - 2 <= foot <= fy + 3 and x + sole >= fx - 2 and x - sole <= fx + posts * 13 + 2:
            return False
    if foot >= cliff:
        return True
    cx, radius = geometry["river"][foot]
    left, right = max(x - sole, cx - radius - 1), min(x + sole, cx + radius + 1)
    bx, by, half = geometry["bridge"]

    def deck(px):
        arch = (px - bx) ** 2 // 240
        return abs(px - bx) <= half and by + arch - 8 <= foot < by + arch + 8

    return left > right or (deck(left) and deck(right))


def check(path):
    counts = Counter()
    findings = []
    previous = None
    gone = set()
    overlap = {}
    terrain = None
    geometry = None
    initialized = False

    with open(path, encoding="utf-8") as handle:
        for line_number, line in enumerate(handle, 1):
            frame = json.loads(line)
            if "terrain" in frame:
                terrain = frame["terrain"]
                geometry = frame.get("geometry")
                previous = None
                initialized = False
                gone.clear()
                overlap.clear()
                continue

            def report(code, detail):
                counts[code] += 1
                if len(findings) < 100:
                    findings.append(f"line {line_number}: {code}: {detail}")

            if frame.get("version") != 2 or terrain is None:
                raise ValueError("version 2 trace with terrain header required")
            counts["frames"] += 1
            counts["replay_frames"] += bool(frame["replay"])
            counts["partial_frames"] += bool(frame["partial"])
            counts["body_frames"] += frame["n"]
            ox, oy, z, mx, my = frame["view"]
            width, height, scale = frame["output"]
            screen = [0, 0, (width + scale - 1) // scale, (height + scale - 1) // scale]
            clip = frame["clip"]
            if intersect(clip, screen) != clip or z < 1:
                report("clipping", f"viewport {clip} outside {screen}")
            actors = {a["body"]: a for a in frame["a"]}
            if len(actors) != frame["n"] or len(frame["a"]) != frame["n"]:
                report("duplicate_body", "body id or frame count repeated")

            def ground(x, y, size):
                if geometry is not None:
                    return supports(geometry, x, y, size)
                if x < 0 or x >= W:
                    # Entry/exit coordinates are beyond the painted map.
                    # Lifecycle, timing and stamp checks still apply there.
                    return 252 <= y <= 528
                return 0 <= y < len(terrain) and any(lo <= x < hi for lo, hi in terrain[y])

            for body, actor in actors.items():
                x, y, size = actor["x"], actor["y"], actor["size"]
                pixel_size = size * z
                left = (x - ox) * z + mx - pixel_size // 2
                top = (y - oy) * z + my - pixel_size // 2
                square = [left, top, left + pixel_size, top + pixel_size]
                bounds = actor["bounds"]
                visible = actor["visible"]
                if (
                    [left, top, pixel_size] != actor["stamp"]
                    or (bounds is not None and intersect(bounds, square) != bounds)
                    or (intersect(square, clip) is not None and bounds is None)
                    or visible != (intersect(bounds, clip) if bounds and frame["field"] else None)
                ):
                    report("clipping", f"body {body}, stamp {actor['stamp']}, pixels {visible}")
                if actor["kind"] != 8 and not ground(*actor.get("ground", (x, y)), size):
                    report("terrain", f"body {body} at {(x, y)}")

            if previous is None or (not initialized and frame["initialized"]):
                initialized = frame["initialized"]
                previous = (frame, actors)
                continue
            before_frame, before = previous
            previous = (frame, actors)
            elapsed = (frame["us"] - before_frame["us"]) / 1000
            if elapsed <= 0 or frame["sequence"] != before_frame["sequence"] + 1:
                report("timestamps", f"frame interval {elapsed} ms")
                continue
            counts["milliseconds"] += elapsed
            source_changed = (
                frame["fixed"] != before_frame["fixed"]
                or frame["replay"] != before_frame["replay"]
                or (frame["replay"] and frame["sample"] != before_frame["sample"])
            )
            if source_changed:
                # Archive seeks select a different observed scene. Validate
                # every pose and transform above without inventing travel
                # between different archive timestamps.
                gone.clear()
                overlap.clear()
                continue

            budget = MAX_PACE * min(max(frame["ms"] - before_frame["ms"], 0), 360) / 1000 + 1.5
            for body, actor in actors.items():
                x, y, size = actor["x"], actor["y"], actor["size"]
                old = before.get(body)
                if actor["kind"] == 8:
                    if old is None:
                        counts["farewells"] += 1
                        origins = [
                            (a["x"], a["y"]) for a in before.values()
                            if a["kind"] != 8 and (
                                (a["pid"], a["start"]) == (actor["pid"], actor["start"])
                                or a["body"] == actor.get("origin")
                            )
                        ]
                        if frame["partial"] or not any(
                            math.hypot(x - hx, y - hy) <= budget for hx, hy in origins
                        ):
                            report("ghost_origin", f"ghost {body} at {(x, y)}, candidates {origins}")
                    elif y > old["y"]:
                        report("ghost_origin", f"ghost {body} moved down")
                    continue
                if old is None:
                    counts["appearances"] += 1
                    at_edge = x <= 0 or x >= W
                    if body in gone or (not frame["fixed"] and (actor["life"] != 0 or not at_edge)):
                        report("appearance", f"body {body} entered at {(x, y)} as {actor['life']}")
                    continue
                x, y = actor.get("ground", (x, y))
                gx, gy = old.get("ground", (old["x"], old["y"]))
                dx, dy = x - gx, y - gy
                distance = max(abs(dx), abs(dy))
                if not frame["fixed"] and distance > budget:
                    report("jump", f"body {body} moved {distance:.2f}px in {elapsed:.1f}ms, limit {budget:.2f}px")
                steps = max(abs(dx), abs(dy))
                if not frame["fixed"] and any(
                    not ground(gx + int(dx * i / steps), gy + int(dy * i / steps), size)
                    for i in range(1, steps)
                ):
                    report("terrain", f"body {body} swept an obstacle from {(old['x'], old['y'])} to {(x, y)}")
                if old["life"] == 2 and actor["life"] != 2:
                    report("retirement", f"body {body} resumed life")
                if abs(size - old["size"]) > 1 and not frame["fixed"]:
                    report("clipping", f"body {body} changed size by {size - old['size']} px")
            for body, old in before.items():
                if body in actors or old["kind"] == 8:
                    continue
                counts["disappearances"] += 1
                gone.add(body)
                if frame["partial"] and old["life"] != 2:
                    report("degraded_loss", f"body {body} disappeared from a partial sample")
                x, radius = old["x"], (old["size"] + 1) // 2
                remaining = min(x + radius, W + radius - x)
                exit_budget = 110 * min(max(frame["ms"] - before_frame["ms"], 0), 360) / 1000 + 1
                if not frame["fixed"] and (old["life"] != 2 or remaining > exit_budget):
                    report("retirement", f"body {body} retired at {x} as {old['life']}")

            standing = [a for a in actors.values() if a["kind"] != 8 and a["visible"]]
            current_overlap = set()
            for one, two in itertools.combinations(standing, 2):
                if intersect(one["visible"], two["visible"]) is None:
                    continue
                # Opaque bounds can overlap in perspective. Use standing
                # clearance as well, so ears in neighbouring rows can cross.
                clearance = (one["size"] + two["size"]) * 3 / 8
                if max(abs(one["x"] - two["x"]), abs(one["y"] - two["y"])) >= clearance:
                    continue
                pair = tuple(sorted((one["body"], two["body"])))
                current_overlap.add(pair)
                if pair not in overlap:
                    overlap[pair] = frame["us"]
                if overlap[pair] and frame["us"] - overlap[pair] >= OVERLAP_MS * 1000:
                    report("standing_overlap", f"bodies {pair} shared a footprint for {OVERLAP_MS} ms")
                    overlap[pair] = 0
            overlap = {pair: at for pair, at in overlap.items() if pair in current_overlap}
    counts["problems"] = sum(counts[key] for key in (
        "clipping", "duplicate_body", "terrain", "timestamps", "ghost_origin",
        "appearance", "jump", "retirement", "degraded_loss", "standing_overlap",
    ))
    if not counts["frames"]:
        raise ValueError("no submitted frames")
    return dict(counts), findings


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace")
    parser.add_argument("--json")
    args = parser.parse_args()
    summary, findings = check(args.trace)
    print(json.dumps(summary, indent=2))
    for problem in findings:
        print(problem)
    if args.json:
        with open(args.json, "w", encoding="utf-8") as output:
            json.dump({"summary": summary, "problems": findings}, output, indent=2)
    return bool(summary["problems"])


if __name__ == "__main__":
    raise SystemExit(main())
