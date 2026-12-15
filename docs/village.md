# A living village

mochida's residents are cosmetic. Everything on this page is decoration on top
of measured observations; nothing here sends a signal, changes a priority or
claims that a process is doing what its sprite is doing.

## Architecture

Four independent layers, none of which can invent telemetry:

| Layer | Where | Cadence |
| --- | --- | --- |
| Telemetry | `src/telemetry.rs`, `src/identity.rs` | the configured sample interval (default 1 s) |
| Placement | `src/world.rs` | once per accepted sample |
| Cosmetic behaviour | `src/behaviour.rs` | staggered, 0.9–3.5 s per resident |
| Animation and input | `src/gui.rs`, `src/gui/view.rs` | ambient frame cap (4–30 FPS) |

`behaviour.rs` is a pure function library: no clock, no allocation per frame,
no window handle, no Linux assumption. It returns a `Mind` — routine, target,
segment, mood — from a stable seed, a personality, the resident's last
observation and a list of walkable points. That makes it reusable by a future
macOS or Windows port and testable without a display.

### Personalities

Each resident's traits (curious, shy, playful, sleepy, sociable, energetic) are
nibbles of one hash of its stable identity, so the same process always behaves
the same way, and the same application family keeps a consistent character
across restarts. Nothing is stored, so nothing can drift or grow.

### Routines

`Idle`, `Wander`, `Rest`, `Nap`, `Work`, `Explore`, `Play`, `Eat`, `Greet`.
The situation that shapes the choice comes from the observation that is already
on screen: busy CPU, recent storage I/O, GPU activity, sleeping state,
uninterruptible wait, stopped or zombie. A sleeping process naps or rests, a
busy one works, a zombie stays put. The wording in the panel is cosmetic
("napping"), and the technical view keeps saying exactly what the kernel said.

### Movement

Residents walk between the same walkable points the placement code already
uses: the meadow grid on the surface, the tunnel grid underground. A decision
never picks the point a resident already occupies or one another resident has
claimed, so creatures do not stack, and when every candidate is taken they
simply stay. Movement is a linear interpolation between two points over a
bounded duration (0.7–6 s), so a long pause cannot teleport anybody and a
telemetry update never resets a walk: `Resident::carry` keeps the cosmetic
state across samples.

### Interaction

| Action | Control | Bound |
| --- | --- | --- |
| Village care panel | `O` in the village | four rows, no new destination |
| Pet tool | care panel → Pet tool, or `P` while it is on | one pet per resident per 1.2 s, 64 remembered residents |
| Pet a resident | click while the pet tool is on | 2 hearts, closed eyes for 1.8 s, one quiet cue |
| Treat | care panel → Drop a treat at the cursor | at most 8, expiring after 45 s, 2 nearby residents nibble |
| Ball | care panel → Ball | one ball, moved rather than duplicated, expires after 90 s |
| Village bell | care panel → Ring the bell | one gathering of at most 6 nearby residents |
| Nickname a family | `N` with a resident selected, then type and `Enter` | 64 names, 16 characters each |
| Zen mode | `.` in the village | drops every panel; `Esc`, `.` or the corner line restores |

Inspection stays the default. The pet tool is explicit, the notice bar says so,
a small marker follows the pointer, and `Esc` returns to inspection. Petting
cannot select, inspect or affect a process; a resident that disappeared between
paint and click gets a notice instead of an action, and in replay every
cosmetic action is refused rather than invented.

A nickname hangs on the application family key, not on a PID, so it survives
restarts and PID reuse and never transfers to a different program; processes
with no reliable family fall back to their own name. Nicknames are cosmetic
labels only: the identity, the sample and every number stay untouched, and an
empty name restores the family's own. Zen mode hides the header, navigation and
inspector and keeps one small clickable line reading `Zen  .  or  Esc  restores`,
so the way back is always visible and never a hidden gesture.

Hearts, treats, the ball and the gathering are all bounded and expire. There is
no hunger, no currency, no streak and no penalty: ignoring the whole feature
leaves the monitor exactly as it was.

### Expressions

The sprite faces gained four cheap variants drawn with the existing primitives:
neutral, closed eyes (blink and contentment), nibbling, and surprised. Blinking
is derived from the stable seed and monotonic time, so it never depends on the
sample rate, and reduced motion keeps a single still frame.

## What this costs

Measured with `scripts/matched.py` against the same binary without the behaviour
layer, five interleaved 60-second GUI runs at ~300 processes with default
features:

| build | CPU median | min | max | spread | RSS median | PSS median |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| with the living village | 2.00% | 1.83% | 2.10% | 0.27 pp | 22,340 KiB | 17,351 KiB |
| same build, behaviour layer off (previous head) | 1.87% | 1.72% | 2.05% | 0.33 pp | 22,292 KiB | 17,284 KiB |

Headless, three interleaved 20-second runs: 1.30% and 8,972 KiB with the
feature, 1.30% and 8,782 KiB without — the collector does not initialise any
cosmetic state, and the extra 190 KiB is a few sprites' worth of expression
variants.

Read honestly: the cosmetic layer costs about 0.13 pp of one core in the GUI,
just outside the 0.10 pp noise band, and no measurable resident memory. Both
builds sit at the 2% GUI target rather than clearly under it, which is the same
place the hardening pass left them; the sampling worker remains the dominant
cost.

## Frame pacing

The tagline of the first village pass was "the meadow only moves as fast as the
budget allows"; it was a 4 fps floor, because the CPU guard was a fixed step
down. It is now a closed loop:

* every frame is timed (`draw` and `present` separately), and a rolling average
  sets the ambient rate from a 6 ms-per-second presentation share;
* the application reads its own share of one core from `/proc/self/stat` once
  per sample and moves a rate cap by one frame either way, so it settles on the
  highest rate that holds the budget on the machine in front of it;
* an interaction keeps 30 fps for 1.2 s after the last event, then the ambient
  rate takes over again;
* reduced motion and the pocket window keep their own ceilings.

What that produced in the release matrix (`scripts/matrix.py`, 15 s per
scenario, ~300 processes, this 4-vCPU VM):

| scenario | CPU | fps | frame p50 | frame p95 | RSS |
| --- | ---: | ---: | ---: | ---: | ---: |
| idle village | 1.86% | 8.0 | 752 µs | 840 µs | 20,908 KiB |
| autonomous movement | 2.13% | 4.8 | 802 µs | 910 µs | 21,584 KiB |
| petting and treats | 2.07% | 4.0 | 790 µs | 944 µs | 21,792 KiB |
| bell gathering | 2.06% | 5.0 | 746 µs | 1,034 µs | 21,808 KiB |
| night | 2.00% | 4.0 | 643 µs | 912 µs | 21,672 KiB |
| continuous interaction | 4.35% | 29.7 | 725 µs | 947 µs | 22,000 KiB |
| churn | 4.16% | 29.7 | 765 µs | 1,084 µs | 21,240 KiB |
| pocket | 2.20% | 4.0 | 86 µs | 108 µs | 17,244 KiB |
| reduced motion | 1.66% | — | — | — | 21,680 KiB |
| low power | 1.33% | 6.0 | 662 µs | 782 µs | 20,484 KiB |
| rest | 0.67% | 25.3 | 378 µs | 493 µs | 20,832 KiB |
| headless | 1.60% | — | — | — | 9,068 KiB |

Interaction latency measured inside the application (input timestamp to
present): 1.2–33 ms with a median around 15 ms while a key is being held, and
197 µs in the pocket. The interaction rows deliberately run at 30 fps and cost
about twice the ambient budget while they last; that is the burst the brief
asks for, reported separately rather than folded into the steady state.

Honest caveat: at 300–400 processes this VM spends 1.0–1.6% of a core just
collecting, so the animation budget is what is left. A machine with fewer
processes or faster syscalls will settle at a higher frame rate; the closed loop
is what decides, not a constant in the source.

## Deliberate limits

* No pathfinding beyond the walkable points; residents do not cross the river,
  enter buildings or leave their habitat band.
* No social model beyond the bell gathering and brief greetings: two creatures
  greeting each other still says nothing about their processes.
* No nicknames or accessories yet; personalization is planned separately so it
  can key on application families rather than process lifetimes.
* Nothing cosmetic is written to the journal or the archive, so replay shows
  recorded observations only.
