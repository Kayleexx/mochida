"""Build the 0.2.0 launch trailer from the raw takes.

Every input is a native 1920x1080 record of the application window at 60 fps.
This script only trims, typesets and joins them: no frame interpolation, no
speed changes, no duplicated frames, no frame that the application did not
present.

    python3 scripts/build-film.py

Reads launch-assets/final/production/shots.json, raw/<take>/take.mkv and the
project's own instrumental bed, and writes production/segments/*.mp4,
picture.mp4 and mochida-launch.mp4 into launch-assets/final/.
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
MUSIC = ROOT.parent / "0.1.2" / "production" / "meadow-at-dusk-reprise.wav"
W, H, FPS = 1920, 1080, 60
INK = "0xffedc9"
SHADOW = "0x172234@0.92"


def commas(expr):
    """Commas inside a filter argument have to be escaped for the graph parser."""
    return expr.replace(",", r"\,")


def fade(start, end, ramp=0.45):
    """Opacity that eases in, holds, and eases out inside [start, end]."""
    return commas(
        f"if(lt(t,{start}),0,if(lt(t,{start + ramp}),(t-{start})/{ramp},"
        f"if(lt(t,{end - ramp}),1,if(lt(t,{end}),({end}-t)/{ramp},0))))"
    )


TEXTS = {}


def draw(caption, size, x, y, start, end, font=FONT):
    # Captions go through a file so punctuation never fights the filter graph.
    key = (caption, size)
    if key not in TEXTS:
        path = WORK / "text" / f"line{len(TEXTS):03d}.txt"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(caption, encoding="utf-8")
        TEXTS[key] = path
    return (
        f"drawtext=fontfile={font}:textfile={TEXTS[key]}:fontsize={size}:fontcolor={INK}:"
        f"shadowcolor={SHADOW}:shadowx=2:shadowy=3:x={x}:y={y}:"
        f"alpha='{fade(start, end)}':enable='{commas(f'between(t,{start},{end})')}'"
    )


def plate(y, start, end, height=58):
    """A dark band behind a caption, so a line can sit over a pale panel."""
    return (
        f"drawbox=x=64:y={y - 12}:w=iw-128:h={height}:color={SHADOW}:t=fill:"
        f"enable='{commas(f'between(t,{start},{end})')}'"
    )


def overlays(shot):
    parts = []
    for line in shot.get("lines", []):
        if line.get("plate"):
            parts.append(
                plate(
                    line.get("y", 150),
                    line.get("from", 0.0),
                    line.get("to", shot["seconds"]),
                )
            )
        parts.append(
            draw(
                line["text"],
                line.get("size", 44),
                line.get("x", 84),
                line.get("y", 150),
                line.get("from", 0.0),
                line.get("to", shot["seconds"]),
                BOLD if line.get("bold") else FONT,
            )
        )
    return parts


def segment(shot, index):
    out = WORK / f"{index:02d}-{shot['name']}.mp4"
    chain = ["fps=60", r"crop=min(iw\,1920):min(ih\,1080):0:0"]
    chain += overlays(shot)
    chain.append("format=yuv420p")
    subprocess.run(
        [
            "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
            "-ss", f"{shot['start']:.3f}", "-t", f"{shot['seconds']:.3f}",
            "-i", str(ROOT / "raw" / shot["take"] / "take.mkv"),
            "-vf", ",".join(chain), "-an",
            "-c:v", "libx264", "-preset", "medium", "-crf", "17",
            "-r", str(FPS), "-video_track_timescale", "60000",
            "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709",
            str(out),
        ],
        check=True,
    )
    return out


def outro(shot, index):
    """The closing card: the last village frame, settled, under the wordmark."""
    out = WORK / f"{index:02d}-{shot['name']}.mp4"
    still = WORK / "outro-source.png"
    subprocess.run(
        [
            "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
            "-ss", f"{shot['start']:.3f}", "-i", str(ROOT / "raw" / shot["take"] / "take.mkv"),
            "-frames:v", "1", str(still),
        ],
        check=True,
    )
    chain = [
        # Zen leaves its one-line way back in the corner; the closing card is
        # framed without that line so the wordmark has the frame to itself.
        "crop=iw:ih-64:0:0",
        f"scale={W}:{H}",
        # The village stays visible but recedes, so the wordmark reads.
        "eq=brightness=-0.18:saturation=0.72",
        f"drawbox=x=0:y=0:w={W}:h={H}:color=0x11161f@0.55:t=fill",
    ]
    chain += overlays(shot)
    chain.append("format=yuv420p")
    subprocess.run(
        [
            "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
            "-loop", "1", "-framerate", str(FPS), "-t", f"{shot['seconds']:.3f}",
            "-i", str(still),
            "-vf", ",".join(chain), "-an",
            "-c:v", "libx264", "-preset", "medium", "-crf", "17",
            "-r", str(FPS), "-video_track_timescale", "60000",
            "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709",
            str(out),
        ],
        check=True,
    )
    return out


def main():
    shots = json.loads((ROOT / "production" / "shots.json").read_text())
    WORK.mkdir(exist_ok=True)
    total = sum(s["seconds"] for s in shots)
    print(f"{len(shots)} shots, {total:.2f} s at {FPS} fps", flush=True)

    listing = []
    offset = 0.0
    for i, shot in enumerate(shots):
        piece = outro(shot, i) if shot.get("outro") else segment(shot, i)
        listing.append(f"file '{piece.name}'")
        print(f"{shot['name']:<14} {shot['seconds']:>5.2f} s at {offset:>6.2f}", flush=True)
        offset += shot["seconds"]
    (WORK / "list.txt").write_text("\n".join(listing) + "\n")

    joined = WORK / "picture.mp4"
    subprocess.run(
        ["ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
         "-f", "concat", "-safe", "0", "-i", str(WORK / "list.txt"),
         "-c", "copy", str(joined)],
        check=True,
    )

    audio = (
        f"[1:a]atrim=duration={total:.3f},"
        f"afade=t=in:st=0:d=1.6,afade=t=out:st={total - 3.2:.3f}:d=3.2,"
        "loudnorm=I=-17:TP=-2:LRA=9,aresample=48000[a]"
    )
    subprocess.run(
        ["ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
         "-i", str(joined), "-i", str(MUSIC),
         "-filter_complex", audio, "-map", "0:v", "-map", "[a]",
         "-c:v", "copy", "-c:a", "aac", "-b:a", "192k", "-ar", "48000",
         "-movflags", "+faststart",
         "-metadata", "title=Mochida | your computer, as a village",
         "-metadata", "comment=Original instrumental soundtrack; application audio muted during capture",
         str(ROOT / "mochida-launch.mp4")],
        check=True,
    )
    print("wrote", ROOT / "mochida-launch.mp4", flush=True)


if __name__ == "__main__":
    sys.exit(main())
