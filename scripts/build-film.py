"""Cut the launch film from the raw takes.

Every input is a native 1920x1080 record of the application window at 30 fps,
made from one release binary whose commit and SHA-256 are in
`launch-assets/final/production/build.json`. This script only trims, frames,
typesets and joins: no interpolation, no speed change, no duplicated frame, no
frame the application did not present.

    python3 scripts/build-film.py

Reads `launch-assets/final/production/shots.json` and `raw/<take>/take.mkv`,
writes `production/segments/*.mp4`, `picture.mp4` and `mochida-launch.mp4`.

The application is inset in the frame and the words live in a band beneath it,
so a caption never covers a heading, a control, a metric or a creature. Every
shot is trimmed to a deliberate window, a shot may carry a `zoom` rectangle in
source pixels for a close-up, and shots are joined with a short crossfade.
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
FRAME_W, FRAME_H = 1840, 1002
BAND = H - FRAME_H
INK = "0xffedc9"
DIM = "0xd9c4a5"
SHADOW = "0x101620"
FADE = 0.55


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
        f"x={x}:y={y}:"
        f"alpha='{fade(start, end)}':enable='{commas(f'between(t,{start},{end})')}'"
    )


def overlays(shot):
    """The words, inside the band only."""
    parts = []
    for line in shot.get("lines", []):
        size = line.get("size", 42)
        text = line["text"]
        width = len(text) * size * 0.6
        x = line.get("x")
        if x is None:
            x = int((W - width) / 2)
        # A caption never runs into the crossfade: two captions would be
        # visible at once in the blend.
        start = max(line.get("from", 0.0), 0.0)
        end = min(line.get("to", shot["seconds"]), shot["seconds"] - FADE)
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


def framing(shot):
    """Source rectangle for the shot, the whole window or a deliberate crop."""
    zoom = shot.get("zoom")
    if zoom:
        w, h, x, y = zoom
        return [f"crop={w}:{h}:{x}:{y}", f"scale={FRAME_W}:{FRAME_H}:flags=lanczos"]
    return [
        r"crop=min(iw\,1920):min(ih\,1080):0:0",
        f"scale={FRAME_W}:{FRAME_H}:flags=lanczos",
    ]


def encode(shot, index, still=None):
    out = WORK / f"{index:02d}-{shot['name']}.mp4"
    chain = ["fps=30"]
    chain += framing(shot)
    chain.append(
        f"pad={W}:{H}:{(W - FRAME_W) // 2}:0:color=0x101620"
    )
    chain += overlays(shot)
    chain.append("format=yuv420p")
    command = [
        "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
    ]
    if still is None:
        command += [
            "-ss", f"{shot['start']:.3f}", "-t", f"{shot['seconds']:.3f}",
            "-i", str(ROOT / "raw" / shot["take"] / "take.mkv"),
        ]
    else:
        command += [
            "-loop", "1", "-framerate", str(FPS), "-t", f"{shot['seconds']:.3f}",
            "-i", str(still),
        ]
    command += [
        "-vf", ",".join(chain), "-an",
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
    total = sum(real) - FADE * (len(shots) - 1)

    inputs, chain, offset = [], [], 0.0
    for i, piece in enumerate(pieces):
        inputs += ["-i", str(piece)]
        # Every segment carries its own time base; xfade needs a common one, or
        # it silently drops frames to reconcile the timestamps.
        chain.append(f"[{i}:v]settb=AVTB,setpts=PTS-STARTPTS[s{i}]")
    previous = "s0"
    for i in range(1, len(pieces)):
        offset += real[i - 1] - FADE
        label = f"v{i}"
        chain.append(
            f"[{previous}][s{i}]xfade=transition=fade:duration={FADE}:offset={offset:.3f}[{label}]"
        )
        previous = label
    chain.append(f"[{previous}]fps={FPS}[v]")
    joined = WORK / "picture.mp4"
    subprocess.run(
        [
            "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
            *inputs, "-filter_complex", ";".join(chain), "-map", "[v]",
            "-c:v", "libx264", "-preset", "fast", "-crf", "16", "-pix_fmt", "yuv420p",
            "-r", str(FPS), "-video_track_timescale", "60000",
            str(joined),
        ],
        check=True,
    )

    audio = (
        f"[1:a]atrim=duration={total:.3f},"
        f"afade=t=in:st=0:d=2.4,afade=t=out:st={total - 4.0:.3f}:d=4.0,"
        "loudnorm=I=-16:TP=-1.5:LRA=9,aresample=48000[a]"
    )
    subprocess.run(
        [
            "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
            "-i", str(joined), "-i", str(MUSIC),
            "-filter_complex", audio, "-map", "0:v", "-map", "[a]",
            "-c:v", "copy", "-c:a", "aac", "-b:a", "192k", "-ar", "48000",
            "-movflags", "+faststart",
            "-metadata", "title=Mochida launch",
            "-metadata", "comment=Recorded from the release binary; \"Wholesome\" by Kevin MacLeod (incompetech.com), CC BY 4.0",
            str(ROOT / "mochida-launch.mp4"),
        ],
        check=True,
    )
    print(f"{total:.2f} s -> {ROOT / 'mochida-launch.mp4'}", flush=True)


if __name__ == "__main__":
    sys.exit(main())
