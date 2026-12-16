# Building mochida with Capy

This is the record of how the Linux release of mochida was made with Capy, an
agentic coding tool that runs a coding agent against a real machine: what was
asked for, what the agent did, what broke, what was measured. It is written for
someone who wants to reproduce the result or work this way themselves.

*Disclosure: I am a Capy Ambassador. Capy was used to build this project, and
this document is part of that contribution. Everything below is the workflow as
it actually ran, including the parts that failed.*

## The shape of the work

The agent runs in a sandbox with the repository checked out, a shell, a native
test suite, and access to two machines: a cloud Linux box for building and
recording, and a paired Arch desktop (Legion 5, Ryzen 7 260, Radeon 780M,
PipeWire, KDE Wayland) for native verification. Work landed only through pull
requests; nothing was pushed to `main` directly.

## Prompts that shaped the release

The prompts were plain language, one theme at a time, and each ended with a
condition that had to be met rather than a task to tick off:

- "Make the village feel alive: arrivals and departures should be visible, not
  popping in and out."
- "The rain sound and the beeps are repetitive and unpleasant. Replace them with
  short warm effects, make rain depend on weather, and keep music, ambience and
  effects separate."
- "Resolve the remaining exit overlaps, using simple serialized departures if
  necessary, then verify on my actual Arch machine."
- "Record the real workflow. Do not reconstruct or stage fake development."
- "Write the README in simple natural English with a genuine screenshot, the
  measured cost, and an honest statement of what is still broken."

The useful pattern: name the outcome and the evidence, not the diff. "Verify on
my machine" produced different results from "make it work", because it forced a
real PipeWire device and a real compositor into the loop.

## Setup

```sh
git clone https://github.com/Kayleexx/mochida && cd mochida
cargo build --release --locked
bash scripts/install.sh --prefix "$HOME/.local"
```

Arch needs `base-devel rust sqlite alsa-lib wayland libxkbcommon
libxkbcommon-x11 libx11 libxcb libxi libxcursor libxrandr`; Debian/Ubuntu needs
the `-dev` equivalents. The agent's own loop on every change was:

```sh
cargo test --offline
cargo clippy --offline --all-targets -- -D warnings
cargo fmt --all -- --check
cargo build --release --offline
```

## Implementation decisions worth keeping

- **A stable body identity.** Creatures carry an id and an explicit
  arriving/active/departing life, so a rendered frame can be checked against the
  next one. That single decision is what made the continuity harness — and every
  later conversation about overlap — possible.
- **Roads, not lanes.** Bodies walk in and out along rows with a fixed spacing,
  so a crowd leaves through a bounded set of doors instead of across the meadow.
- **The synthesised sound.** No audio files: four voices and two filters in
  `src/audio.rs`. See [audio.md](audio.md) for the recipe.
- **Device fallback.** ALSA `default`, then `pipewire`, then `pulse`. On the
  verification machine `default` was broken and the app was silent without it.
- **Evidence over assertions.** `scripts/record.sh` records 200 s of real churn
  and `scripts/continuity.py` scores every frame; `MOCHIDA_STRESS=1 cargo test
  --offline churn_never_breaks` runs the same checks deterministically.

## Debugging lessons

- **A recorder is not a pass.** Early churn runs reported zero problems while
  bodies were being deleted to make room. The checker was tightened to require
  that a body leaves by walking off the picture, and the defect appeared
  immediately.
- **Fix the whole class, not the symptom.** Corridor ownership for leaving
  creatures was implemented three ways: row reservations, then visible waiting
  queues, then full route booking with segment-distance checks. The first two
  left the overlap count unchanged or worse, the third raised it to 2,325
  problems because the queue itself became the pile. It was reverted, and the
  residue is documented instead of hidden.
- **Measure on the machine you named.** The desktop reported 3.0% of one core
  and 31 MiB; the VM said 2.4% and 25 MiB for the same build. Both are true and
  they are not the same number.
- **Listen, do not assume.** The audio path was "available" in the capability
  report while nothing came out of the speakers. Capturing the sink monitor
  while the app rang its bell turned that into a fix.

## Measured results (release, ecaa93b/45d0d87)

| what | value |
| --- | ---: |
| CPU, village open, Arch desktop, Wayland | 3.0% of one core |
| resident memory | 31.1 MiB steady |
| processes observed | 480-488 |
| test suite | 251 tests |
| 200 s churn recording | 57 problems in 63,442 body-frames, all standing overlaps |
| unexplained appearances, disappearances, teleports | 0 |
| bell measured at the device | -5.9 dB peak against a -26.5 dB bed |

## Reproducing it

```sh
cargo test --offline                                  # unit and integration tests
MOCHIDA_STRESS=1 cargo test --offline churn_never_breaks   # deterministic continuity
bash scripts/record.sh "$HOME/village" 200            # 200 s recording + frame check
python3 scripts/continuity.py "$HOME/village/frames.jsonl"
mochida doctor --report                               # what this machine can offer
```

On a real desktop, verify sound with the sink monitor:

```sh
pactl get-default-sink                                 # e.g. alsa_output.pci-...
parec --device="$(pactl get-default-sink).monitor" --format=s16le --rate=48000 \
      --channels=2 --raw > bell.raw &                 # press / in mochida meanwhile
```

## What is still open

The standing-overlap residue: in 200 s of heavy churn, about 0.1% of body-frames
contain two creatures drawn on the same ground for roughly a second. It is a
visual defect, not a correctness one, and [performance.md](performance.md)
records what was tried.
