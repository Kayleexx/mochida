"""Check a finished trailer frame by frame, and say what it actually contains.

    python3 scripts/check-trailer.py launch-assets/final/mochida-launch.mp4

Reports the container, duplicated-frame runs, the per-second mean difference
between consecutive frames, every run where the picture does not move at all,
black segments and the audio loudness. The closing title card is a graphic, so
`--outro` names how many seconds at the end are allowed to stand still.
"""

import argparse
from fractions import Fraction
import json
import subprocess as sp
import sys

import numpy as np

W, H = 320, 180


def probe(path):
    return json.loads(
        sp.check_output(
            [
                "ffprobe", "-v", "error",
                "-show_entries", "stream=codec_name,width,height,r_frame_rate,nb_frames,sample_rate,channels",
                "-show_entries", "format=duration,size",
                "-of", "json", str(path),
            ]
        ).decode()
    )


def frames(path):
    raw = sp.check_output(
        [
            "ffmpeg", "-v", "error", "-i", str(path), "-an",
            "-vf", f"scale={W}:{H},format=gray", "-f", "rawvideo", "-",
        ]
    )
    count = len(raw) // (W * H)
    return np.frombuffer(raw, dtype=np.uint8)[: count * W * H].reshape(count, W * H)


def hashes(path, seconds):
    raw = sp.check_output(
        [
            "ffmpeg", "-v", "error", "-t", f"{seconds:.3f}", "-i", str(path), "-an",
            "-f", "framemd5", "-",
        ]
    ).decode()
    return [line.rsplit(",", 1)[1].strip() for line in raw.splitlines() if line.startswith("0,")]


def loudness(path):
    out = sp.run(
        ["ffmpeg", "-hide_banner", "-i", str(path), "-vn", "-af", "ebur128=peak=true", "-f", "null", "-"],
        capture_output=True,
        text=True,
    ).stderr
    report = {}
    for line in out.splitlines():
        line = line.strip()
        if line.startswith("I:") and "LUFS" in line:
            report["integrated_lufs"] = float(line.split()[1])
        elif line.startswith("Peak:") and "dBFS" in line:
            report["true_peak_dbfs"] = float(line.split()[1])
    return report


def black(path):
    """blackdetect reports at info level, so the run must not quieten it."""
    out = sp.run(
        ["ffmpeg", "-hide_banner", "-loglevel", "info", "-i", str(path),
         "-vf", "blackdetect=d=0.1:pix_th=0.02", "-an", "-f", "null", "-"],
        capture_output=True,
        text=True,
    ).stderr
    return [line for line in out.splitlines() if "black_start" in line]


def main():
    args = argparse.ArgumentParser()
    args.add_argument("file")
    args.add_argument("--outro", type=float, default=0.0)
    args.add_argument("--json")
    parsed = args.parse_args()

    info = probe(parsed.file)
    stream = info["streams"][0]
    fps = float(Fraction(stream["r_frame_rate"]))
    audio = next((s for s in info["streams"] if s["codec_name"] == "aac"), None)
    duration = float(info["format"]["duration"])

    grid = frames(parsed.file)
    differences = np.abs(np.diff(grid.astype(np.int16), axis=0)).mean(axis=1)
    per_second = [
        {
            "second": second,
            "mean": round(float(differences[round(second * fps):round((second + 1) * fps)].mean()), 3),
        }
        for second in range(int(duration))
    ]
    still_runs = []
    run = 0
    for index, value in enumerate(differences):
        if value < 0.02:
            run += 1
        else:
            if run:
                still_runs.append(((index - run + 1) / fps, run / fps))
            run = 0
    if run:
        still_runs.append(((len(differences) - run + 1) / fps, run / fps))
    card = duration - parsed.outro
    allowed = [length for start, length in still_runs if start >= card]

    digests = hashes(parsed.file, max(0.0, duration - parsed.outro))
    duplicates = 0
    longest = 1
    current = 1
    for before, after in zip(digests, digests[1:]):
        if before == after:
            current += 1
            longest = max(longest, current)
        else:
            if current > 1:
                duplicates += current - 1
            current = 1
    if current > 1:
        duplicates += current - 1

    report = {
        "file": str(parsed.file),
        "size_bytes": int(info["format"]["size"]),
        "duration": duration,
        "video": f'{stream["width"]}x{stream["height"]} {stream["r_frame_rate"]} fps {stream.get("nb_frames")} frames',
        "audio": None
        if audio is None
        else f'{audio["codec_name"]} {audio["sample_rate"]} Hz {audio["channels"]} ch',
        "duplicate_frames_before_outro": duplicates,
        "longest_duplicate_run": longest,
        "still_runs": [
            {"start": round(start, 2), "seconds": round(length, 2)} for start, length in still_runs
        ],
        "still_runs_total_seconds": round(sum(length for _, length in still_runs), 2),
        "still_seconds_outside_the_card": round(
            sum(length for _, length in still_runs) - sum(allowed), 2
        ),
        "per_second_mean_difference": per_second,
        "loudness": loudness(parsed.file),
        "black_segments": black(parsed.file),
    }
    if parsed.json:
        with open(parsed.json, "w", encoding="utf-8") as handle:
            json.dump(report, handle, indent=2)
            handle.write("\n")
    print(json.dumps({k: v for k, v in report.items() if k != "per_second_mean_difference"}, indent=2))
    lowest = min(per_second[1: int(duration - parsed.outro)], key=lambda s: s["mean"])
    print(f'slowest moving second before the card: {lowest["second"]}s mean {lowest["mean"]}')
    return 0


if __name__ == "__main__":
    sys.exit(main())
