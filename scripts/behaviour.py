"""Score creature behaviour from the application's own frame trace.

The trace records, for every presented frame, each drawn body's identity, its
drawn position, its sprite size, its animation frame and its rendered bounds.
That is enough to measure behaviour in rendered pixels rather than in logical
coordinates:

    python3 scripts/behaviour.py TRACE.csv [--json]

Reported per run:

* bodies: how many were drawn, how many distinct identities
* rendered overlap: the longest stretch, in seconds, where two bodies' painted
  rectangles intersect by more than a fifth of the smaller one
* teleports: a body that moves further than any walk could between two
  consecutive frames (a body that was not drawn for longer is a resume, not a
  jump: it reappears where its walk has reached)
* reversals: direction changes of more than 120 degrees inside 0.4 s
* walk/anim sync: how often the walk cycle and the ground speed disagree, which
  is what makes feet skate
* lifecycle: bodies that stop being drawn while still alive, and arrivals or
  departures that never reach their edge
"""

import json
import math
import statistics
import sys

FRAME = 1000.0 / 60.0


def load(path):
    frames = []
    with open(path, encoding="utf-8") as fh:
        for line in fh:
            line = line.strip()
            if not line.startswith('{"version":2,"ms"'):
                continue
            frames.append(json.loads(line))
    return frames


def area(bb):
    return max(0, bb[2] - bb[0]) * max(0, bb[3] - bb[1])


def overlap(a, b):
    w = min(a[2], b[2]) - max(a[0], b[0])
    h = min(a[3], b[3]) - max(a[1], b[1])
    if w <= 0 or h <= 0:
        return 0
    return w * h


def main(argv):
    path = argv[1]
    as_json = "--json" in argv
    frames = load(path)
    if not frames:
        sys.exit("no frames in trace")

    bodies = set()
    last_pos = {}
    last_dir = {}
    run = {}
    overlap_since = {}
    overlap_longest = 0.0
    overlap_worst = (0, 0, 0.0)
    teleports = []
    resumes = []
    last_ms = {}
    reversals = []
    turns = []
    oscillation = []
    last_step = {}
    last_flip = {}
    skate = 0
    moving_pose_since = {}
    walk_frames = 0
    life_seen = {}
    vanished = []
    seen_frames = {}
    explained = {}
    care_events = {}
    pid_of = {}

    for frame in frames:
        ms = frame["ms"]
        actors = frame.get("a", [])
        for at, body, why in frame.get("e", []):
            if why.startswith("care: "):
                care_events[why] = care_events.get(why, 0) + 1
            else:
                explained.setdefault(body, []).append((at, why))
        for a in actors:
            # A farewell spirit is a cosmetic goodbye with its own identity
            # space (origin 4, kind 8) and expires by design: it is not a
            # resident leaving the frame.
            if a.get("origin") or a.get("kind") == 8:
                continue
            key = a["body"]
            seen_frames[key] = (ms, a.get("why"), a.get("visible"))
            pid_of[key] = a["pid"]
        visible = [
            a for a in actors if a.get("visible") and not a.get("origin") and a.get("kind") != 8
        ]
        boxes = []
        for a in visible:
            key = a["body"]
            bodies.add(key)
            boxes.append((key, a["visible"]))
            pos = tuple(a.get("ground", (a["x"], a["y"])))
            prev = last_pos.get(key)
            if prev is not None:
                dx, dy = pos[0] - prev[0], pos[1] - prev[1]
                step = math.hypot(dx, dy)
                gap = ms - last_ms.get(key, ms)
                # A walk is speed-limited; more than a sprite per frame is not
                # a walk, it is a jump. Only consecutive frames can show one: a
                # body that was simply not drawn for a while (behind a house,
                # down in the caves) reappears where its walk has reached, and
                # counting that as a jump would send a fix after a phantom.
                if gap <= 60 and step > max(6.0, a["size"] * 0.5):
                    teleports.append((ms, key, round(step, 1)))
                elif gap > 60 and step > max(6.0, a["size"] * 0.5):
                    resumes.append((ms, key, round(gap)))
                if step > 1.5 and gap <= 60:
                    before_step, before_ms = last_step.get(key, (0.0, 0))
                    if ms - before_ms > 60:
                        before_step = 0.0
                    direction = math.atan2(dy, dx)
                    before = last_dir.get(key)
                    if before is not None:
                        delta = abs((direction - before + math.pi) % (2 * math.pi) - math.pi)
                        if delta > math.radians(120) and step > 2.0:
                            # Two reversals inside 400 ms is not a new
                            # destination, it is a body being pushed from side
                            # to side.
                            last_reversal = last_flip.get(key)
                            if last_reversal is not None and ms - last_reversal <= 400:
                                oscillation.append((ms, key, round(math.degrees(delta))))
                            last_flip[key] = ms
                            # A body that reverses while it is walking is what a
                            # reader reads as unnatural. One that stops and sets
                            # off the other way is choosing a new destination.
                            (reversals if before_step > 1.5 else turns).append(
                                (ms, key, round(math.degrees(delta)))
                            )
                    last_step[key] = (step, ms)
                    last_dir[key] = direction
                    walk_frames += 1
                if gap <= 60 and step > 0 and a["frame"] == life_seen.get((key, "frame")):
                    since = moving_pose_since.setdefault(key, ms)
                    if ms - since > 190:
                        skate += 1
                else:
                    moving_pose_since.pop(key, None)
                life_seen[(key, "frame")] = a["frame"]
            last_pos[key] = pos
            last_ms[key] = ms
            life_seen[(key, "life")] = a["life"]

        keys = [k for k, _ in boxes]
        for i in range(len(boxes)):
            for j in range(i + 1, len(boxes)):
                ka, ba = boxes[i]
                kb, bb = boxes[j]
                inter = overlap(ba, bb)
                if not inter:
                    continue
                small = min(area(ba), area(bb)) or 1
                if inter * 5 < small:
                    continue
                pair = (ka, kb) if ka < kb else (kb, ka)
                since = overlap_since.setdefault(pair, ms)
                held = (ms - since) / 1000.0
                if held > overlap_longest:
                    overlap_longest = held
                    overlap_worst = (pid_of[pair[0]], pid_of[pair[1]], round(held, 2))
                run[pair] = held
        for pair, since in list(overlap_since.items()):
            ended = True
            for i in range(len(boxes)):
                for j in range(i + 1, len(boxes)):
                    ka, ba = boxes[i]
                    kb, bb = boxes[j]
                    inter = overlap(ba, bb)
                    if inter and inter * 5 >= (min(area(ba), area(bb)) or 1):
                        pair2 = (ka, kb) if ka < kb else (kb, ka)
                        if pair2 == pair:
                            ended = False
                            break
                if not ended:
                    break
            if ended:
                del overlap_since[pair]

    for key, (ms, why, drawn) in seen_frames.items():
        if frames[-1]["ms"] - ms <= 1200 or life_seen.get((key, "life")) == 4:
            continue
        # A body that was last seen culled had walked off the canvas, which is
        # how a village lets a resident go. One that was last seen painted, on
        # canvas, and then is never mentioned again was dropped from the frame.
        if key in explained:
            reason = explained[key][-1][1].split(":")[0]
        else:
            reason = "culled" if why == "culled" else ("blank" if not drawn else "unexplained")
        vanished.append((pid_of[key], round((frames[-1]["ms"] - ms) / 1000.0, 1), reason))

    duration = (frames[-1]["ms"] - frames[0]["ms"]) / 1000.0
    report = {
        "trace": path,
        "duration": round(duration, 1),
        "frames": len(frames),
        "care_events": care_events,
        "bodies": len(bodies),
        "longest_rendered_overlap_seconds": round(overlap_longest, 2),
        "worst_overlap_pids": overlap_worst,
        "teleports": len(teleports),
        "teleport_samples": teleports[:5],
        "resumes_after_absence": len(resumes),
        "reversals_while_moving": len(reversals),
        "turns_in_place": len(turns),
        "oscillations": len(oscillation),
        "reversal_samples": reversals[:5],
        "walk_frames": walk_frames,
        "sliding_frames": skate,
        "disappearances": len(vanished),
        "unexplained_disappearances": sum(1 for v in vanished if v[2] == "unexplained"),
        "vanished_by_reason": {},

        "vanished_samples": vanished[:5],
    }
    by_reason = {}
    for item in vanished:
        by_reason[item[2]] = by_reason.get(item[2], 0) + 1
    report["vanished_by_reason"] = by_reason
    if as_json:
        print(json.dumps(report, indent=2))
    else:
        for key, value in report.items():
            if isinstance(value, list):
                continue
            print(f"{key:34s} {value}")
        if vanished:
            print("vanished:", vanished[:5])
        if teleports:
            print("teleports:", teleports[:5])
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
