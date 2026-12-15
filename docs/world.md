# World simulation and process families

`World::update(&sample, ms)` consumes a complete snapshot, not the UI's filtered
list. Call it once per observation. `World::display(ms, reduced)` returns
centered actors in back-to-front order for the 960 × 540 canvas. It includes
each count and representative but leaves `members` empty. For inspection,
`World::visible(ms, reduced)` adds the exact memberships. Both clocks
are elapsed milliseconds from the same monotonic origin. Neither method reads
the host, the wall clock or a random source.

## Finding a process in a crowd

1. Partition live processes by species. Unknown kinds fall back to Mochi.
   The Mochida mascot is a separate species; Moguras live in the tunnels.
2. Within a species each distinct nonempty `app.key` requests one slot, as
   does each process without a key. Reserve one slot per populated species.
   Award remaining slots by demand divided by prospective slot count, up to
   36 live slots overall and 12 Mogura slots.
3. Keep the largest multi-process application families together first,
   breaking ties by oldest member (kernel start tick, then PID). Reserve a
   slot for overflow if necessary. Use spare slots for the newest individual
   processes and show the rest together, represented by their oldest member.
   With no app keys this is the original species-only grouping.

The key comes from the same observation, never from a past PID, a display
label or a color match. `accessory(&proc)` returns a stable XRGB accent for
a nonempty key, otherwise `None`. The accent is for the representative, not
proof that all members of an overflow group belong to one application.
Colors can collide. Neither shared identity hints nor proximity prove
ancestry, and grouping doesn't change the process tree.

In `visible`, a single process has `count == 1` and empty `members`. Otherwise
`members` contains **every** ID, including `actor.id`, exactly once. Resolve
these IDs against the same snapshot to inspect or expand the group. Do not
apply an action to a representative on behalf of its group.
`World::position(id)` returns the stable center of the corresponding live
actor, not its momentary animation offset. Selection can follow an individual
even when its group changes. Hit testing should use the drawn frame.

Placement reserves existing centers before filling vacancies. A replacement
representative can inherit its former group's spot. A stable hash of the
application key, or `seed(id)` from PID and start tick when absent, picks
a target near a species-specific habitat. The nearest free anchor wins.
The hand-placed meadow mask leaves the houses,
river, bridge and central mascot spot clear. Packs can guide non-moles into
the tunnels, so that layer can also accommodate all 36 representatives.
Moving and arriving actors can briefly overlap or cross landmarks.

## Reading the animation

- The largest member RSS determines logarithmic size (20–31 pixels), changing
  by at most one pixel per observation after initial placement. Speed follows
  the highest fresh member CPU, smoothed over elapsed time and capped at
  400% for visualization. Neither value is a resource total.
- A running member takes precedence over a waiting (`D`) member, then the
  representative's state is used. Sleepers breathe; stopped processes hold a
  pose; `D` uses a two-frame wait. Walkers take short excursions around
  their anchors. Nearby children can echo a parent's pace with a delay;
  this is cosmetic, not a scheduling or process-affinity measurement.
  Disk and GPU sparks each require at least one fresh positive measurement.
- The first sample establishes a baseline. A new representative arrives over
  a 650 ms arc, starting beside its observed parent when in the same habitat layer.
  A zombie (kind 6) is still a process. A departing spirit (kind 8) is not:
  it drifts upward and shrinks for 1.5 seconds and is not returned by `position`.
  Exits are sampled visually at most once per former actor, with 32 spirits
  retained. This is not an exit log. Degraded observations do not generate
  farewells.
- Reduced motion skips travel, breathing, frame cycling and rising. Timed
  spirits still expire. A boot change, backward snapshot time or backward
  update clock resets simulation history; reset `World` explicitly for
  unrelated forward replay seeks.

`ambience::decorate` paints before sprites, with a screen-space origin plus
integer-scaled world coordinates. Day petals, night fireflies and lantern
light, reeds and river glints are scenery, not pressure signals. Only the
observed `Wind`, `Rain` or `Fog` state adds weather effects. Disabled,
unknown and clear weather add none. `ambience::pose` adds timed blinks to
awake base-art faces and puts activity sparks in transparent tile corners.

The limit of 68 actors bounds sprite work, **not** membership storage.
Placement sorts in O(n log n) worst case. A sorted identity-to-actor index
makes `position` O(log n) and lets consecutive snapshots be compared in one
linear pass for farewells. The index, snapshot indices and exact memberships
need O(n) space. Only `visible` copies membership IDs;
`display` does not allocate per-group vectors. Camera transforms and culling
belong to the renderer.

## Family navigation

`tree(&sample, &collapsed)` emits `(sample index, depth)` in preorder. Roots
and siblings keep snapshot order. A collapsed ID remains visible but hides
its descendants. `parent(&sample, &proc)` resolves one link in the current
snapshot, never by consulting historical PIDs. For bulk traversal use `tree`
once rather than invoking `parent` on every row.

For motion, strictly increasing snapshot PIDs allow binary searches just for
visible representatives. Unsorted or duplicate PIDs and plausible same-tick
links use the full forest so the cycle and ambiguity rules still apply.

Both navigation paths reject missing, stale, self, zero, ambiguous and newer-than-child
parents. Equal start ticks are possible; the available fields cannot prove
ordering within a tick. Iterative cycle detection breaks a loop at the first
revisited node, making it a root. Iterative traversal uses explicit sibling
links, so even a 10,000-deep chain needs no recursive calls. Tree construction
uses expected O(n) time and O(n) space.

`cargo test world::tests` runs synthetic cases including 10,000-process
membership and depth, input reordering, malformed same-tick forests, collapse,
PID reuse, state transitions, replay resets and limited farewell lifetimes.

## Isolated update costs

On one x86-64 cloud VM (Rust 1.100.1, release, no default features), the
10,000-row synthetic `src/bench.rs` workload took **1,051/1,215 → 143/167 µs**
p50/p95 for `World::update` alone, comparing `9b8409b` with the new world
and `Proc.app` field. Building the complete parent forest alone took about
463 µs median before the change. The new path also avoids inserting and
looking up every ID in a position hash table.

These were five fresh worlds × 40 consecutive updates per case, pooled,
advancing 1,000 ms per update. The original fixture has no application keys.
Assigning every row `org.example.test{pid % 24}` took **354/393 µs**;
using a distinct `org.example.test{pid}` per row took **802/891 µs**.
Reversing the original rows took **713/747 µs** and giving all original
rows start tick 1 took **760/797 µs**; both require full parent resolution.
These are component timings, not real processes, collection, frame rendering
or end-to-end measurements. VM scheduling and process order affect results.
