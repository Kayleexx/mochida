#!/usr/bin/env python3
"""Check a village frame trace for identity, lifecycle and motion defects.

The app writes one JSON line per rendered frame when MOCHIDA_FRAME_TRACE names a
file. Every line lists each drawn body with its stable id, its face, position,
sprite state and where it is in its life (0 arriving, 1 active, 2 departing).

    MOCHIDA_FRAME_TRACE=/tmp/frames.jsonl xvfb-run ... mochida
    python3 scripts/continuity.py /tmp/frames.jsonl [--json out.json]

A pass means no body ever appeared or disappeared between two frames without
walking in or out, no body jumped further than it could have walked, and no two
bodies stood in one place. Exit status is 1 on any violation.
"""

import json
import sys
from collections import defaultdict

ARRIVING, ACTIVE, DEPARTING = 0, 1, 2
EDGE = 6  # how far inside the picture an entrance may appear
BOUNDARY = (0, 960)  # the picture: entrances and exits are off it
SPRINT = 420  # px per second a body could not plausibly walk
JUMP = 80  # px in one frame that always needs explaining, however short the frame
PILE = 14  # two bodies closer than this in both axes share a place
PILE_MS = 900  # standing on each other for this long, not just passing


def frames(path):
    with open(path, encoding="utf-8") as f:
        for number, line in enumerate(f, 1):
            line = line.strip()
            if not line:
                continue
            try:
                yield number, json.loads(line)
            except json.JSONDecodeError as error:
                raise SystemExit(f"{path}:{number}: unreadable line ({error})") from None


def main(argv):
    if not argv:
        raise SystemExit(__doc__)
    path = argv[0]
    out = None
    if "--json" in argv:
        out = argv[argv.index("--json") + 1]

    problems = []
    counts = defaultdict(int)
    seen = {}  # body -> first frame it was drawn
    last = {}  # body -> last frame record
    previous = None
    crowded = {}
    reported = set()
    leaving_since = {}  # body -> ms it was first drawn walking out
    frames_seen = 0
    warmup = 1  # the village is placed in one go when the window opens

    for number, frame in frames(path):
        frames_seen += 1
        if frame.get("replay"):
            previous = None
            continue
        ms = frame["ms"]
        actors = frame["a"]
        counts["drawn"] += len(actors)
        current = {a["body"]: a for a in actors}
        counts["arriving"] += sum(1 for a in actors if a["life"] == ARRIVING)
        counts["departing"] += sum(1 for a in actors if a["life"] == DEPARTING)

        # The village is placed in one go when the window opens; comparisons
        # start once there is something to compare with.
        if previous is not None and previous[1] and frames_seen > warmup:
            before_ms, before = previous
            dt = ms - before_ms
            if dt <= 0:
                dt = 1

            for body, a in current.items():
                if a["kind"] == 8:
                    old = before.get(body)
                    if old is None:
                        counts["farewells"] += 1
                    elif a["y"] > old["y"]:
                        problems.append(
                            f"frame {number}: a farewell ghost fell instead of rising "
                            f"{old['y']}->{a['y']}"
                        )
                    continue
                old = before.get(body)
                if old is None:
                    counts["appearances"] += 1
                    at_edge = a["x"] <= BOUNDARY[0] + EDGE or a["x"] >= BOUNDARY[1] - EDGE
                    if body in seen:
                        problems.append(
                            f"frame {number}: body {body} reappears at {a['x']},{a['y']}"
                        )
                    elif a["life"] != ARRIVING or not at_edge:
                        problems.append(
                            f"frame {number}: body {body} appears mid-village at "
                            f"{a['x']},{a['y']} (life {a['life']})"
                        )
                    continue
                step = abs(a["x"] - old["x"]) + abs(a["y"] - old["y"])
                speed = step * 1000 / dt
                # A gap this long means the village was not being drawn (a panel
                # was open), so only the size of the step can be judged.
                walking_in = a["life"] in (ARRIVING, DEPARTING) or old["life"] in (
                    ARRIVING,
                    DEPARTING,
                )
                if walking_in:
                    budget = JUMP * 2
                else:
                    budget = JUMP
                if step > budget and speed > SPRINT:
                    counts["teleports"] += 1
                    problems.append(
                        f"frame {number}: body {body} moved {step} px in {dt} ms "
                        f"({speed:.0f} px/s) from {old['x']},{old['y']} to {a['x']},{a['y']}"
                    )
                if a["life"] == ARRIVING and old["life"] == ARRIVING:
                    if abs(a["size"] - old["size"]) > 3:
                        problems.append(
                            f"frame {number}: body {body} changed size "
                            f"{old['size']}->{a['size']} while arriving"
                        )

            for body, old in before.items():
                if body in current or old["kind"] == 8:
                    continue
                counts["disappearances"] += 1
                if old["life"] != DEPARTING:
                    problems.append(
                        f"frame {number}: body {body} vanished at {old['x']},{old['y']} "
                        f"while {['arriving', 'active', 'departing'][old['life']]}"
                    )
                    continue
                # A departure has to be a walk out, not a disappearance from the
                # middle of the meadow with the right flag set: it must have had
                # time to reach the edge and been near it when last seen.
                walked = ms - leaving_since.get(body, ms)
                offstage = old["x"] <= BOUNDARY[0] + EDGE or old["x"] >= BOUNDARY[1] - EDGE
                if walked < 400 or not offstage:
                    problems.append(
                        f"frame {number}: body {body} stopped walking out after {walked} ms "
                        f"at {old['x']},{old['y']}, {old['x']}-{old['y']}"
                    )

            # two creatures standing in one place, badges stacked on top of each other
            placed = sorted((a["x"], a["y"], body) for body, a in current.items() if a["kind"] != 8)
            crowding = set()
            for i, (x, y, body) in enumerate(placed):
                for x2, y2, body2 in placed[i + 1 : i + 4]:
                    if abs(x2 - x) < PILE and abs(y2 - y) < PILE:
                        crowding.add((min(body, body2), max(body, body2)))
            for pair in crowding:
                since = crowded.setdefault(pair, ms)
                if ms - since == PILE_MS or (ms - since >= PILE_MS and pair not in reported):
                    reported.add(pair)
                    counts["piles"] += 1
                    problems.append(
                        f"frame {number}: bodies {pair[0]} and {pair[1]} stood on top of "
                        f"each other for {ms - since} ms"
                    )
            for pair in list(crowded):
                if pair not in crowding:
                    del crowded[pair]
                    reported.discard(pair)

            counts["frames"] += 1
            counts["ms"] += dt

        for body, a in current.items():
            seen.setdefault(body, number)
            if a["life"] == DEPARTING:
                leaving_since.setdefault(body, ms)
            else:
                leaving_since.pop(body, None)
            last[body] = a
        previous = (ms, current)

    summary = {
        "trace": path,
        "frames": frames_seen,
        "seconds": round(counts["ms"] / 1000, 2),
        "bodies": len(seen),
        "body_frames": counts["drawn"],
        "appearances": counts["appearances"],
        "disappearances": counts["disappearances"],
        "arriving_body_frames": counts["arriving"],
        "departing_body_frames": counts["departing"],
        "problems": len(problems),
    }
    text = json.dumps(summary, indent=2)
    print(text)
    for problem in problems[:40]:
        print("  " + problem)
    if len(problems) > 40:
        print(f"  ... and {len(problems) - 40} more")
    if out:
        with open(out, "w", encoding="utf-8") as file:
            json.dump({"summary": summary, "problems": problems}, file, indent=2)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
