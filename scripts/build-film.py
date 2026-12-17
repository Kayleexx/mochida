"""Cut the native 1080p30 launch film using the production shot list.

The full source frame fits above a dedicated caption band. Timestamp-based
trims preserve real-time playback. Cuts join the shots without overlap.
"""

import json
import pathlib
import subprocess
import sys

REPO = pathlib.Path(__file__).resolve().parents[1]
ROOT = REPO / "launch-assets" / "final"
WORK = ROOT / "production" / "segments"
FONT = "/usr/share/fonts/noto/NotoSansMono-Regular.ttf"
BOLD = "/usr/share/fonts/noto/NotoSansMono-Bold.ttf"
MUSIC = ROOT / "production" / "wholesome.mp3"
W, H, FPS = 1920, 1080, 30
FRAME_W, FRAME_H = 1728, 972
INK = "0xffedc9"
DIM = "0xd9c4a5"


def commas(expr):
    return expr.replace(",", r"\,")


def fade(start, end, ramp=0.45):
    """Opacity that eases in, holds, and eases out inside [start, end]."""
    return commas(
        f"if(lt(t,{start}),0,if(lt(t,{start + ramp}),(t-{start})/{ramp},"
        f"if(lt(t,{end - ramp}),1,if(lt(t,{end}),({end}-t)/{ramp},0))))"
    )


TEXTS = {}


def draw(caption, size, x, y, start, end, font=FONT, colour=INK):
    key = (caption, size)
    if key not in TEXTS:
        path = WORK / "text" / f"line{len(TEXTS):03d}.txt"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(caption, encoding="utf-8")
        TEXTS[key] = path
    return (
        f"drawtext=fontfile={font}:textfile={TEXTS[key]}:fontsize={size}:fontcolor={colour}:"
        f"x={x}:y={y}:expansion=none:"
        f"alpha='{fade(start, end)}':enable='{commas(f'between(t,{start},{end})')}'"
    )


def overlays(shot):
    """The words, inside the band only."""
    parts = []
    for line in shot.get("lines", []):
        size = line.get("size", 42)
        text = line["text"]
        x = line.get("x", "(w-tw)/2")
        start = max(line.get("from", 0.0), 0.0)
        end = min(line.get("to", shot["seconds"]), shot["seconds"])
        if end <= start:
            continue
        parts.append(
            draw(
                text,
                size,
                x,
                line.get("y", FRAME_H + 34),
                start,
                end,
                BOLD if line.get("bold") else FONT,
                line.get("colour", INK),
            )
        )
    return parts


def encode(shot, index, still=None):
    out = WORK / f"{index:02d}-{shot['name']}.mp4"
    chain = ["fps=30"]
    chain.append(
        f"scale={FRAME_W}:{FRAME_H}:force_original_aspect_ratio=decrease:"
        "force_divisible_by=2:flags=lanczos"
    )
    chain.append(
        f"pad={W}:{H}:(ow-iw)/2:(972-ih)/2:color=0x101620"
    )
    chain += overlays(shot)
    chain.append("format=yuv420p")
    command = [
        "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
    ]
    if still is None:
        command += [
            "-ss", f"{shot['start']:.3f}",
            "-i", str(ROOT / "raw" / shot["take"] / "take.mkv"),
        ]
    else:
        command += [
            "-loop", "1", "-framerate", str(FPS), "-t", f"{shot['seconds']:.3f}",
            "-i", str(still),
        ]
    command += [
        "-t", f"{shot['seconds']:.3f}", "-vf", ",".join(chain), "-an",
        "-c:v", "libx264", "-preset", "fast", "-crf", "16",
        "-r", str(FPS), "-video_track_timescale", "60000",
        "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709",
        str(out),
    ]
    subprocess.run(command, check=True)
    return out


def card_still(shot):
    """The closing frame: the night village as it was, held while it settles."""
    still = WORK / "card-source.png"
    subprocess.run(
        [
            "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
            "-ss", f"{shot['start']:.3f}", "-i", str(ROOT / "raw" / shot["take"] / "take.mkv"),
            "-frames:v", "1", str(still),
        ],
        check=True,
    )
    return still


def main():
    shots = json.loads((ROOT / "production" / "shots.json").read_text())
    WORK.mkdir(exist_ok=True)
    pieces = []
    for i, shot in enumerate(shots):
        still = card_still(shot) if shot.get("card") else None
        pieces.append(encode(shot, i, still))
        print(f"shot {i:02d} {shot['name']:<10} {shot['seconds']:>5.2f} s", flush=True)

    real = [
        float(
            subprocess.run(
                ["ffprobe", "-v", "error", "-show_entries", "format=duration",
                 "-of", "csv=p=0", str(piece)],
                check=True, capture_output=True, text=True,
            ).stdout.strip()
        )
        for piece in pieces
    ]
    total = sum(real)
    listing = WORK / "list.txt"
    listing.write_text("".join(f"file '{piece.name}'\n" for piece in pieces))
    joined = WORK / "picture.mp4"
    subprocess.run(
        [
            "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
            "-f", "concat", "-safe", "0", "-i", str(listing), "-c", "copy", str(joined),
        ],
        check=True,
    )

    audio = (
        f"[1:a]atrim=duration={total:.3f},"
        f"afade=t=in:st=0:d=2.4,afade=t=out:st={total - 4.0:.3f}:d=4.0,"
        "loudnorm=I=-17:TP=-2:LRA=9,aresample=48000[a]"
    )
    subprocess.run(
        [
            "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
            "-i", str(joined), "-i", str(MUSIC),
            "-filter_complex", audio, "-map", "0:v", "-map", "[a]",
            "-c:v", "copy", "-c:a", "aac", "-b:a", "192k", "-ar", "48000",
            "-movflags", "+faststart",
            "-metadata", "title=Mochida launch",
            "-metadata", "comment=Edited from Mochida screen recordings; \"Wholesome\" by Kevin MacLeod (incompetech.com), CC BY 4.0, https://creativecommons.org/licenses/by/4.0/",
            str(ROOT / "mochida-launch.mp4"),
        ],
        check=True,
    )
    print(f"{total:.2f} s -> {ROOT / 'mochida-launch.mp4'}", flush=True)


if __name__ == "__main__":
    sys.exit(main())
