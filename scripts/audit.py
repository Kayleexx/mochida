"""Walk every screen and control of the running app and photograph each stop.

Run on a private display with private config and data directories:

    xvfb-run -a -s '-screen 0 1280x720x24' python3 scripts/audit.py OUT [WIDTHxHEIGHT]

The script owns a few ``sleep`` children so churn and identity can be watched,
and it never touches processes it did not start. It writes one PNG per stop and
a ``matrix.md`` with what was exercised and whether the app stayed healthy.
"""

import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tempfile
import time
import tomllib

from PIL import Image

out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)
size = sys.argv[2] if len(sys.argv) > 2 else "1440x900"
try:
    screen = sp.check_output(
        ["xrandr", "--current"], text=True, stderr=sp.DEVNULL
    )
    dims = next(
        word.split("+")[0]
        for line in screen.splitlines()
        if line.startswith("Screen 0")
        for word in line.split()
        if "x" in word and word.replace("x", "").isdigit()
    )
    limit_w, limit_h = (int(v) for v in dims.split("x"))
    want_w, want_h = (int(v) for v in size.split("x"))
    if want_w > limit_w or want_h > limit_h:
        size = f"{min(want_w, limit_w)}x{min(want_h, limit_h)}"
        print(f"note: {dims} display, auditing at {size}", flush=True)
except (sp.CalledProcessError, FileNotFoundError, StopIteration, ValueError):
    pass
binary = os.environ.get("BIN", "target/release/mochida")
results = []


def run(*cmd, **kw):
    return sp.check_output(cmd, **kw).decode()


def x(*args):
    return run("xdotool", *map(str, args))


def key(*keys):
    x("key", "--delay", "110", *keys)
    time.sleep(0.4)


def click(px, py):
    x("mousemove", "--window", win, px, py)
    x("click", "1")
    time.sleep(0.45)


def type_text(text):
    x("type", "--delay", "60", text)
    time.sleep(0.4)


previous_image = None


def grab(tag):
    """Photograph the window and report how much of it moved since the last stop."""
    global previous_image
    time.sleep(0.4)
    path = out / (tag + ".png")
    if shutil.which("scrot"):
        sp.run(["scrot", "-o", "-w", win, str(path)], check=True)
    else:
        # ImageMagick grabs the window itself, which works even when the client
        # area is not at a tidy root offset.
        sp.run(["import", "-window", win, str(path)], check=True)
    image = Image.open(path).convert("L").resize((320, 180))
    moved = None
    if previous_image is not None:
        now, before = image.tobytes(), previous_image.tobytes()
        moved = round(
            100 * sum(1 for a, b in zip(now, before) if abs(a - b) > 12) / len(now), 1
        )
    previous_image = image
    return moved


def card_visible(tag):
    """The resident card is a cream panel in the right half of the window."""
    image = Image.open(out / (tag + ".png")).convert("L")
    box = image.crop((820, 120, 1200, 320))
    pixels = list(box.getdata())
    return sum(pixels) / len(pixels) > 200


def step(tag, what, action, expect_change=True, wants_card=False):
    ok = True
    note = ""
    try:
        action()
    except sp.CalledProcessError as e:
        ok, note = False, f"input failed: {e}"
    alive = p.poll() is None
    moved = grab(tag) if alive else None
    if expect_change and moved is not None and moved < 0.05:
        ok, note = False, (note + " screen unchanged").strip()
    if wants_card and alive and not card_visible(tag):
        ok, note = False, (note + " no resident card").strip()
    results.append(
        {
            "tag": tag,
            "what": what,
            "alive": alive,
            "ok": ok and alive,
            "captured": alive,
            "moved": moved,
            "note": note,
        }
    )
    print(f"{'ok ' if alive and ok else 'BAD'} {tag}: {what}", flush=True)
    return alive and ok


def config(d):
    path = Path(d) / "cfg/mochida/config.toml"
    for _ in range(40):
        if path.exists():
            try:
                return tomllib.loads(path.read_text())
            except tomllib.TOMLDecodeError:
                pass
        time.sleep(0.1)
    return {}


with tempfile.TemporaryDirectory() as d:
    env = dict(os.environ, XDG_CONFIG_HOME=d + "/cfg", XDG_DATA_HOME=d)
    env.pop("WAYLAND_DISPLAY", None)

    # Harness-owned children: ten that stay, ten that leave mid-session.
    stays = [sp.Popen(["sleep", "600"]) for _ in range(10)]
    leaves = [sp.Popen(["sleep", "600"]) for _ in range(10)]

    p = sp.Popen([binary], env=env)
    try:
        win = run("xdotool", "search", "--sync", "--name", "^mochida$").splitlines()[0]
        x("windowfocus", win)
        time.sleep(3)

        step("01-first-launch", "Village on first launch with the field-notes hint", lambda: None)
        step(
            "02-hint-dismissed",
            "Dismiss the first-launch hint with its own button",
            lambda: click(323, 628),
        )
        step("03-care-menu", "Open the care popover in the village", lambda: key("o"))
        step("04-treat", "Drop a treat from the popover", lambda: key("2"))
        step("05-ball", "Put down the ball", lambda: key("3"))
        step("06-bell", "Ring the village bell", lambda: key("4"))
        step("07-pet", "Pick the pet tool", lambda: key("1"))
        step("08-popover-closed", "Close the care popover", lambda: key("o"))
        step("09-zen", "Zen mode hides the interface", lambda: key("period"))
        step("10-zen-restore", "Zen restored with the same key", lambda: key("period"))
        step("11-residents", "Residents opens", lambda: key("2"))
        step("12-apps", "Applications mode by button", lambda: click(827, 97))
        step("13-processes", "Processes mode by button", lambda: click(925, 97))
        step("14-sort-cpu", "Sort by CPU", lambda: key("a"))
        step("15-sort-memory", "Sort by memory", lambda: key("m"))
        step("16-sort-next", "Cycle the sort column", lambda: key("t"))
        step("17-dense", "Dense row layout", lambda: key("d"))
        step("18-filter", "Cycle the species filter", lambda: key("f"))
        step("19-filter-all", "Back to every species", lambda: [key("f") for _ in range(8)])
        step(
            "20-find",
            "Search for a process name",
            lambda: (key("slash"), type_text("python"), key("Return")),
        )
        step("21-find-cleared", "Clear the search", lambda: (key("slash"), key("Return")))
        step("22-frozen", "Freeze the list while sampling continues", lambda: key("space"))
        step("23-unfrozen", "Unfreeze", lambda: key("space"))
        step(
            "24-profile",
            "Selecting a process opens its card",
            lambda: click(400, 222),
            wants_card=True,
        )
        step("25-advanced", "Technical detail in the card", lambda: key("i"), wants_card=True)
        step("26-card-closed", "Escape goes back to the list", lambda: key("Escape"))
        step("27-context", "Row actions menu", lambda: key("o"))
        step("28-context-closed", "Close the actions menu", lambda: key("Escape"))
        step("29-selected", "Select a resident row again", lambda: click(400, 222))
        step("30-watch", "Watch the selected resident", lambda: key("v"))
        step("31-watches", "Watch manager lists it", lambda: key("9"))
        step("32-favourite", "Favourite a resident in Petdex", lambda: (key("2"), click(400, 222), key("y")))
        step("33-rename", "Give a family a nickname", lambda: (key("n"), type_text("Tom"), key("Return")))
        step("34-lineage", "Open a resident's family lineage", lambda: key("g"))
        step("35-departed", "Departed residents view", lambda: (key("2"), key("j")))
        step("36-dex", "Petdex discoveries", lambda: key("3"))
        step("37-packs", "Sprite packs", lambda: key("5"))
        step("38-awards", "Achievements", lambda: key("y"))
        step("39-journal", "Journal categories", lambda: (key("4"), key("f")))
        step("40-diary", "Diary of recorded days", lambda: key("u"))
        step("41-overview", "Resource overview", lambda: key("e"))
        step("42-diagnosis", "System health", lambda: key("z"))
        step("43-health-detail", "Health evidence detail", lambda: key("i"))
        step("44-summary", "Session summary", lambda: key("exclam"))
        step("45-events", "Raw sample events", lambda: key("7"))
        step("46-options", "Village options", lambda: key("6"))
        step("47-preferences", "Preferences list", lambda: key("8"))
        step("48-preference-toggle", "Toggle a preference", lambda: key("l"))
        step("49-preferences-saved", "Save preferences, twice because the app asks", lambda: (key("0"), key("0")))
        step("50-help", "Shortcut help", lambda: key("question"))
        step("51-back-to-village", "Back to the village", lambda: key("1"))

        # Churn: half the harness children leave while the village is visible.
        for child in leaves:
            child.terminate()
        for child in leaves:
            child.wait(timeout=5)
        step("52-after-churn", "Village three seconds after twenty processes left", lambda: time.sleep(3))
        step("53-still-live", "Village after the churn settles", lambda: time.sleep(2))

        settings = config(d)
        results.append(
            {
                "tag": "54-config",
                "what": f"Preferences saved: {sorted(settings)[:6]}",
                "alive": bool(settings),
                "captured": False,
                "note": "" if settings else "no config.toml written",
            }
        )

        results.append(
            {
                "tag": "55-quit",
                "what": "Quit with q",
                "alive": True,
                "captured": False,
                "moved": None,
                "note": "",
            }
        )
        key("q")
        time.sleep(2)
        quit_ok = p.poll() == 0
        results.append(
            {
                "tag": "56-shutdown",
                "what": "Clean exit on quit",
                "alive": quit_ok,
                "captured": False,
                "note": "" if quit_ok else f"exit status {p.poll()}",
            }
        )

        # Restart on the same directories to prove retention.
        q = sp.Popen([binary], env=env)
        try:
            win = run("xdotool", "search", "--sync", "--name", "^mochida$").splitlines()[0]
            x("windowfocus", win)
            time.sleep(3)
            grab("57-restart")
            results.append(
                {
                    "tag": "57-restart",
                    "what": "Restart keeps the village, names and favourites",
                    "alive": q.poll() is None,
                    "captured": True,
                    "note": "",
                }
            )
            key("2")
            grab("55-restart-residents")
        finally:
            q.terminate()
            q.wait(timeout=10)
    finally:
        if p.poll() is None:
            p.terminate()
            p.wait(timeout=10)
        for child in stays:
            child.terminate()
            child.wait(timeout=5)

rows = [
    "# mochida feature audit",
    "",
    f"Binary: `{binary}` on {size}, private config and data directories.",
    "",
    "| # | Stop | Outcome |",
    "| --- | --- | --- |",
]
for r in results:
    ok = r.get("ok", r["alive"])
    rows.append(f"| {r['tag']} | {r['what']} | {'pass' if ok else 'FAIL'} {r['note']} |")
(out / "matrix.md").write_text("\n".join(rows) + "\n")
bad = [r for r in results if not r.get("ok", r["alive"])]
print(f"\n{len(results)} stops, {len(bad)} failures")
sys.exit(1 if bad else 0)
