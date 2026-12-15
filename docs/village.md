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

Inspection stays the default. The pet tool is explicit, the notice bar says so,
a small marker follows the pointer, and `Esc` returns to inspection. Petting
cannot select, inspect or affect a process; a resident that disappeared between
paint and click gets a notice instead of an action, and in replay every
cosmetic action is refused rather than invented.

Hearts, treats, the ball and the gathering are all bounded and expire. There is
no hunger, no currency, no streak and no penalty: ignoring the whole feature
leaves the monitor exactly as it was.

### Expressions

The sprite faces gained four cheap variants drawn with the existing primitives:
neutral, closed eyes (blink and contentment), nibbling, and surprised. Blinking
is derived from the stable seed and monotonic time, so it never depends on the
sample rate, and reduced motion keeps a single still frame.

## What this costs

Measured with `scripts/matched.py` against the same build without the behaviour
layer, five interleaved 60-second runs, ~300 processes, default features.
Numbers live in [reproduction](reproduce.md); the short version is that the
cosmetic layer adds no measurable sampling cost because it runs at most once
per resident per decision interval and never allocates in the draw path.

## Deliberate limits

* No pathfinding beyond the walkable points; residents do not cross the river,
  enter buildings or leave their habitat band.
* No social model beyond the bell gathering and brief greetings: two creatures
  greeting each other still says nothing about their processes.
* No nicknames or accessories yet; personalization is planned separately so it
  can key on application families rather than process lifetimes.
* Nothing cosmetic is written to the journal or the archive, so replay shows
  recorded observations only.
