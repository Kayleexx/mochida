# Building Mochida with Capy

I am a Capy Ambassador and receive Capy Max free. Capy was used to build Mochida. This account is based on
the Capy worktree, its implementation notes and the Git history.

## Capy implementation

Capy worked in a repository checkout with a Linux cloud environment for builds
and test harnesses and a paired Arch desktop for native Wayland and PipeWire
checks. The work moved through pull requests. The final warm-audio and
departure prototype was recovered from the Capy worktree at `99309d2`.

The recovered notes record these prompt excerpts.

- “Make the village feel alive: arrivals and departures should be visible, not
  popping in and out.”
- “The rain sound and the beeps are repetitive and unpleasant. Replace them with
  short warm effects, make rain depend on weather, and keep music, ambience and
  effects separate.”
- “Resolve the remaining exit overlaps, using simple serialized departures if
  necessary, then verify on my actual Arch machine.”
- “Record the real workflow. Do not reconstruct or stage fake development.”

Capy gave each body a stable identity and tracked arrivals, active residents and
departures in rendered frames. Early checks missed bodies deleted to make space.
The trace checker eventually required visible walks to the edge and exposed
the remaining overlap. One attempt to reserve whole routes produced 2,325
failures because waiting bodies bunched together.

The desktop measurements also caught an expensive proportional-memory scan.
Moving those reads to their own cadence brought ordinary scans from roughly
85–93 ms to 5–12 ms on the reference machine. Capy captured the output sink and
found an ALSA default that failed. The worker now tries ALSA default, PipeWire
and PulseAudio. [Historical measurements](performance.md)

## Codex launch pass

Codex recovered Capy’s warm synthesis and ALSA fallback, then tightened the
release behavior. Departing bodies stay where they were last drawn while
waiting for an exit. Moving exits reserve rows through the edge of the picture.
Terrain detours use their side of the village exclusively. Arrivals wait for a
clear entrance and share a limit of 48 bodies with the creatures already in the
field. Slow panel redraws advance up to three walking steps and keep a visible
edge frame for departures. Codex also finished the rain fade,
corrected when care actions play a sound, polished the first-run controls and verified sound on the Arch machine’s
PipeWire output. A further listening and animation pass lowered the rain bed,
removed the automatic sound preview, gave the audio buffer to ALSA’s device
clock and increased Balanced’s frame budget. Care movements now begin from the
position a reader actually sees.

The showcase was captured from a release candidate in an isolated
native Wayland session on Arch. It shows app use and carries the original
instrumental *Meadow at Dusk*, added during editing.

On Arch, the Balanced pacing change raised median ambient presentation from
7.75 to 12.0 fps in a paired Wayland test. Process CPU moved from 2.56% to 2.84%
of one core. The release benchmark scanned 550 live processes in 7.60 ms at
p50. [Measurement setup and results](performance.md)

## Smooth pacing and the second showcase

Review of the first release showed that Smooth still missed the intended
cadence. Codex separated the simulation step from painting, paced redraws
against absolute deadlines and let sustained rendering cost govern changes
in frame rate. The collector and history writer continued to run on their
workers. Navigation now checks the ground along movement segments, and the
header reserves the controls before drawing notices. Petting keeps the process
identity picked at button-down while the resident moves.

The new production used short KWin PipeWire window takes and an RTX 5050
NVENC H.264 capture. The edit keeps the captured timestamps, genuine history
playback and original music. Capture and verification live in `scripts/take.py`,
`scripts/build-film.py` and `scripts/check-trailer.py`.

## Stabilization after v0.1.1

Codex found that incomplete samples could remove visible residents and
that the pointer could use a planned position instead of the displayed
sprite. Partial enumerations now hold the visible membership. Farewells
require absence from a complete sample and start at the displayed pose.
The bridge and house outlines share their authored coordinates with
navigation. The original sprite artwork, placement anchors and animation
poses still define the village. Creature placement now checks ground
contact against the river, bridge and fences. Arrivals and departures
keep their identities, use bounded movement and reserve separate exit lanes.

The continuity verifier reads timestamped buffer submissions, including the
accepted positions, camera transforms and sprite stamps. A native
PipeWire capture is needed to verify compositor presentation and audio.

## Reproduce locally

Install the Linux build prerequisites from the README. Add `--offline` to
the Cargo commands after fetching the locked dependencies.

```sh
cargo build --release --locked
cargo build --no-default-features --locked
MOCHIDA_STRESS=1 cargo test --locked churn_never_breaks
python3 scripts/continuity_fixtures.py
CAPTURE_FRAMES=0 bash scripts/record.sh /tmp/mochida-churn 200
target/release/mochida benchmark
python3 scripts/profile.py --wayland --mode gui --seconds 30 --target 0
bash scripts/install.sh --no-build --prefix "$HOME/.local"
```

For PipeWire, monitor the default sink with `parec` while running the optional
hardware test. The fixture plays each effect into the normal ALSA device
selection and checks for playback errors.

```sh
parec --device="$(pactl get-default-sink).monitor" --format=s16le \
  --rate=48000 --channels=2 --raw > mochida-audio.raw
```

```sh
MOCHIDA_AUDIO_HARDWARE_TEST=1 cargo test --locked every_effect_reaches_the_device
```

## The smoothness pass and the 0.2.0 trailer

The 0.2.0 pass started from a person's report that the shipped film "lags and
gets freezes after 0:54". Capy timed every frame of the existing file, found the
container was constant 30 fps with no missing frames, and then found the cause in
the application's own source rather than in the encoder.

Prompt excerpts from that session:

- "the recorded video is good but after 0:54 it kinda lags and the frames kinda
  droppin a bit in mid and gets freezes and even during the replay area it kinda
  lags and freezes … diagnose the root cause … implement safest and permanent
  soln while handling all edge cases."
- "some creatures are still behaving a bit weird. so fix them a bit and dont
  touch anyuthing else pls."
- "Target stable 60 FPS on capable hardware in normal animated mode without
  regressing documented resource budgets."
- "Never use frame interpolation, duplicated frames, speed changes or selective
  editing to conceal runtime defects."

What survived review and what did not is on the record in
[performance.md](performance.md): the 60 fps ceiling, replay keeping its cosmetic
life, the seeded stir for sleeping residents and notice expiry all shipped; an
attempt to re-tune the budget guard's rate selection measured *worse* (13 → 10
fps at idle) and was reverted rather than kept. The trailer was cut from native
60 fps takes and scored with `check-trailer.py`, which counts duplicated frames
instead of trusting the export.
