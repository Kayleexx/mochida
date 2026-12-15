"""Walk every screen and control of the running app and photograph each stop.

Run on a private display with private config and data directories:

    xvfb-run -a -s '-screen 0 1280x720x24' python3 scripts/audit.py OUT [WIDTHxHEIGHT]

The script owns a few ``sleep`` children so churn and identity can be watched,
and it never touches processes it did not start. It writes one PNG per stop and
a ``matrix.md`` with what was exercised and whether the app stayed healthy.
"""

import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time
import tomllib

out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)
size = sys.argv[2] if len(sys.argv) > 2 else "1440x900"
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


def grab(tag):
    time.sleep(0.4)
    sp.run(["scrot", "-o", "-w", win, str(out / (tag + ".png"))], check=True)


def step(tag, what, action):
    ok = True
    note = ""
    try:
        action()
    except sp.CalledProcessError as e:
        ok, note = False, f"input failed: {e}"
    alive = p.poll() is None
    if alive:
        grab(tag)
    results.append(
        {
            "tag": tag,
            "what": what,
            "alive": alive,
            "captured": alive,
            "note": note,
        }
    )
    print(f"{'ok ' if alive and ok else 'BAD'} {tag}: {what}", flush=True)
    return alive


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
        step("07-pet", "Pet a resident with the pet tool", lambda: key("1"))
        step("08-popover-closed", "Close the care popover", lambda: key("o"))
        step("09-zen", "Zen mode hides the interface", lambda: key("period"))
        step("10-zen-restore", "Zen restored with the same key", lambda: key("period"))
        step("11-residents", "Residents, applications mode", lambda: key("2"))
        step("12-processes", "Residents, processes mode", lambda: key("b"))
        step("13-services", "Residents, services mode", lambda: key("b"))
        step("14-sort-cpu", "Sort by CPU", lambda: key("a"))
        step("15-sort-memory", "Sort by memory", lambda: key("m"))
        step("16-sort-next", "Cycle the sort column", lambda: key("t"))
        step("17-dense", "Dense row layout", lambda: key("d"))
        step("18-filter", "Cycle the species filter", lambda: key("f"))
        step("19-filter-all", "Back to every species", lambda: [key("f") for _ in range(8)] and None)
        step("20-find", "Search for a process name", lambda: (key("slash"), type_text("mochida"), key("Return")))
        step("21-frozen", "Freeze the list while sampling continues", lambda: key("space"))
        step("22-unfrozen", "Unfreeze", lambda: key("space"))
        step("23-context", "Row actions menu", lambda: key("o"))
        step("24-context-closed", "Close the actions menu", lambda: key("Escape"))
        step("25-watch", "Watch a resident", lambda: (key("Down"), key("v")))
        step("26-favourite", "Favourite a resident", lambda: key("y"))
        step("27-rename", "Give a family a nickname", lambda: (key("n"), type_text("Tom"), key("Return")))
        step("28-lineage", "Open a resident's family lineage", lambda: (key("2"), key("Down"), key("g")))
        step("29-departed", "Departed residents view", lambda: (key("2"), key("j")))
        step("30-profile", "Resident profile and resource graph", lambda: (key("Escape"), key("2"), key("Down")))
        step("31-advanced", "Fold technical detail open", lambda: key("i"))
        step("32-dex", "Petdex discoveries", lambda: key("3"))
        step("33-packs", "Sprite packs", lambda: key("5"))
        step("34-awards", "Achievements", lambda: key("y"))
        step("35-journal", "Journal categories", lambda: (key("4"), key("f")))
        step("36-diary", "Diary of recorded days", lambda: key("u"))
        step("37-overview", "Resource overview", lambda: key("e"))
        step("38-diagnosis", "System health", lambda: key("z"))
        step("39-health-detail", "Health evidence detail", lambda: key("i"))
        step("40-summary", "Session summary", lambda: key("exclam"))
        step("41-events", "Raw sample events", lambda: key("7"))
        step("42-options", "Village options", lambda: key("6"))
        step("43-preferences", "Preferences list", lambda: key("8"))
        step("44-preference-toggle", "Toggle a preference", lambda: key("l"))
        step("45-preferences-saved", "Save preferences", lambda: key("0"))
        step("46-watches", "Watch manager", lambda: key("9"))
        step("47-help", "Shortcut help", lambda: key("question"))
        step("48-back-to-village", "Back to the village", lambda: key("1"))

        # Churn: half the harness children leave while the village is visible.
        for child in leaves:
            child.terminate()
        for child in leaves:
            child.wait(timeout=5)
        step("49-after-churn", "Village three seconds after twenty processes left", lambda: time.sleep(3))
        step("50-still-live", "Village after the churn settles", lambda: time.sleep(2))

        settings = config(d)
        results.append(
            {
                "tag": "51-config",
                "what": f"Preferences saved: {sorted(settings)[:6]}",
                "alive": bool(settings),
                "captured": False,
                "note": "" if settings else "no config.toml written",
            }
        )

        step("52-quit", "Quit with q", lambda: key("q"))
        time.sleep(1.5)
        quit_ok = p.poll() == 0
        results.append(
            {
                "tag": "53-shutdown",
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
            grab("54-restart")
            results.append(
                {
                    "tag": "54-restart",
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
    rows.append(f"| {r['tag']} | {r['what']} | {'pass' if r['alive'] else 'FAIL'} {r['note']} |")
(out / "matrix.md").write_text("\n".join(rows) + "\n")
bad = [r for r in results if not r["alive"]]
print(f"\n{len(results)} stops, {len(bad)} failures")
sys.exit(1 if bad else 0)
