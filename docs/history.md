# History, Petdex and journal

The history worker owns one synchronous `Store`. Recording is independent of
rendering. Each accepted sample becomes one independently seekable gzip/JSON
checkpoint, not a frame of animation. SQLite indexes its sequence number,
observation time and jump marker. Sequence numbers disambiguate identical
timestamps and remain ordered across wall-clock corrections. The checkpoint
contains actual process identities, parent PIDs, metrics (including unknown
values), stale flags, weather, health and the collector's events. No interpolation
or process control occurs in the store.

The collector supplies **per-observation**, not cumulative, dropped counts.
The next successful write includes a recording-gap event and adds the count to
that observation's journal day. A gap cannot reveal what happened between observations.
If there is no subsequent write, for example after a full disk, no durable
checkpoint can describe that final gap.

## Recording continuity

Consecutive frame numbers and nearby wall times do not prove the monitor
was running. Each writer remembers its last committed frame key. Before a
write attempt it takes that key out of circulation; only a successful commit
installs a new one. Inside the write transaction it checks that the latest
row is still that writer's predecessor on the same boot. A reopen, failed
write, intervening writer, dropped observation or collector discontinuity
therefore breaks the chain. The first good reading after a break can start
another interval.

Live samples carry an in-memory monotonic observation time, independent of
archive queue delays. Elapsed time must be positive, no more than 30 seconds,
and agree with advancing whole-second UTC timestamps to within one second
(timestamp rounding). The collector also checks for suspend and records a
discontinuity. For an explicitly supplied sequence without live clock readings,
the writer can establish recording order but the overview still requires
advancing wall times. Switching clock sources breaks continuity.

The indexed `frames.significant` integer retains the jump marker in bit 0.
The remaining bits encode the incoming edge: 0 unknown (legacy), 2 verified
predecessor, 4 break, 6 initial frame, 8 ordered samples only. This last case
is for callers supplying samples without monotonic clocks when wall times
are repeated, reversed or more than 30 seconds apart. Their raw observations
remain in recording order, but the timeline, replay and export mark a clock
break and the overview credits no duration. No schema upgrade or rewrite is needed.
An older reader may treat all new frames as jump targets. Replay navigation
also marks unknown edges and holes left by pruning, without decoding the
whole timeline. Export preserves original observations and adds a separate
`recording_boundary` boolean. Loading a break for replay adds `Discontinuity` evidence
if the sample has no existing gap; this stops replay trails without changing
measured values, inventing a dropped count or rewriting the stored payload.
Legacy observations still provide individual readings but no covered time.

## Recent overview

Open **Journal → Away** or run `mochida history summary`. Positive numbers
in the CLI are replay keys; a zero identifies a note, not a checkpoint.

The overview answers “what did I miss?” from **retained observations**, not
elapsed time since you last looked. It reads newest first and stops after
300 checkpoints or the checkpoint bringing the decoded JSON total to 16 MiB,
whichever comes first. The first row links to the oldest included record
and gives the first and last UTC timestamps **in recording order**, number
of samples, seconds covered and breaks within that window. Clocks can jump.
Older observations may still be available in Replay.

- New arrivals and departures count only recorded `FirstSeen` and `LastSeen`
  events and link to a recent example. Initial enumerations aren't arrivals;
  disappearing isn't proof of exit. The collector's event cap and missed
  samples can hide changes. Up to five recent watch alerts link to their
  observations. The journal also counts watch alerts by day.
- System CPU is machine-wide; memory used is total minus available. CPU,
  memory and I/O pressure are measured PSI `some avg10`, not utilization.
  A high episode is a consecutive run of readings at or above 15%, 2% or
  5%, respectively. A single high sample qualifies. No proxy fills in PSI.
- Ungrouped processes have individual CPU, RSS and storage-rate peak links
  for positive observations. They are never merged by name. The summary
  does not extrapolate total work from a peak or from missing intervals.
- Top three applications by peak CPU and by peak RSS are ranked separately
  using recorded application keys, **not** the Petdex's name groups.
  CPU is summed percent of one core; RSS sums resident bytes, potentially
  counting shared pages repeatedly. Incomplete process enumeration excludes
  all families. A stale or unresolved previous member excludes its own
  group, not unrelated known groups. Missing CPU excludes that group's CPU
  total only. Missing application identities in older recordings aren't
  reconstructed. A changed set of PID/start-tick pairs starts a new run
  for both metrics; the separate totals can still set peaks.
- Peaks link to their most recent occurrence. A time-weighted mean uses each
  later reading times the seconds since its preceding reading, divided by
  the included seconds. Both endpoints must be known in adjacent records.
  No interval crosses missing frame keys, unknown or broken recording
  continuity, a boot change, a non-advancing clock or a jump over 30 seconds.
  Isolated readings can set peaks but have no weight. Application change rows link to the end
  of the last uninterrupted run and compare its endpoints, not every instant
  in between. Absent data is never averaged as zero.

## What survives

- Petdex groups by sanitized process name. It remembers first/last observation,
  latest observed kind, greatest observed process age, encounter count and
  favorite status. Multiple instances of a name in one sample count individually;
  sampling the same boot ID, PID and kernel start tick again does not. A changed
  identity counts again. Stale records are replayable but never discoveries.
  Age comes from the collector, not subtraction of wall-clock timestamps.
- Variants count distinct built-in appearances per family, across all recorded
  species. The ledger uses the same PID/start-tick seed and style as the world,
  including only traits drawn for that species (coat, eyes, shape, ears,
  sprout and flower). It checks each non-stale observation, even when grouped;
  two identities with the same look add just one variant. Pose, sleep, custom
  packs and farewell effects do not create variants.
- The writer remembers up to 16,384 non-stale identities, names and kinds
  from its last successful commit. An exact repeat on the same boot avoids
  a redundant identity lookup and variant insert; age, bucket refresh and
  family statistics still update. A commit by another connection invalidates
  this shortcut via SQLite's data version. A failed write never populates it.
- **The Architect** (Crabbie), **Ghost Hunter** (Ghost) and **The Immortal**
  (observed age of at least seven days) unlock independently. A later change
  in a family's species or the removal of a checkpoint never revokes a title.
- A small identity index survives restart. Its five-minute buckets expire after
  more than twelve buckets of absence; an identity returning after such an
  absence can start another encounter. A renamed process can unlock a new
  family, but renaming it back is not another start. Names are not verified
  executable identities.
- Daily journal counters aggregate discoveries, recorded alerts, weather changes
  and dropped observations. The Diary groups counters and one-off milestones
  by local calendar date, using the system zone resolved by the storage worker
  on open and the offset at each observation, including daylight-saving changes.
  Restart to pick up a zone change; it won't move previously recorded entries.
  If the zone is unavailable, new entries are grouped and labeled UTC. Unix
  timestamps and a parallel UTC journal remain available. Counters
  link to their latest contributing frame; milestones link to the first.
  Summaries survive frame pruning for up to 366 dates per calendar. An expired link
  keeps its original key and is labeled `(expired)` rather than silently
  pointing at an unrelated observation.

## Capacity and failure behavior

`history.sqlite3` uses system SQLite, application ID `MOCH`, schema version 2.
Opening a version 1 database upgrades it transactionally. Back it up first if
you may need the old binary. Existing favorites, encounters, frame keys and
UTC notes are preserved. The Diary shows old summaries as UTC: aggregate
counters cannot be split reliably across local dates. Titles are recovered
from the saved kind and maximum age. Variant counts start at zero until new
observations arrive; the upgrade doesn't decompress the replay archive or
guess which appearances were seen. A failed migration rolls back.

Only an empty database is initialized. A 200 ms busy timeout bounds SQLite lock
waits; filesystem latency itself is not bounded. Each observation, changes to
the collection and journal, and expiry commit together in an immediate
transaction. SQLite's rollback journal is deleted after commit. There is no
WAL backlog, no separate periodic WAL checkpoint, and no on-disk SQLite temp
store. Full auto-vacuum returns freed pages at commit.

Age retention is relative to the newest recorded Unix timestamp, not a job
running while the app is closed. On open and write, records outside the configured
window expire. When live database pages exceed the configured MiB budget,
oldest checkpoints are removed in batches toward 90% occupancy. The timeline
also keeps at most the last 1,000,000 frame keys to bound list construction.
The byte cap can shorten the time window considerably on busy machines. Petdex
entries, variants, titles and favorites are not evicted. If the newest record
and summaries alone exceed the budget, or a discovery would exceed 65,536
families, the write fails instead of deleting the collection.

SQLite's hard main-file page limit is 125% of the configured budget, at most
640 MiB at the largest 512 MiB setting. Decoded checkpoints are limited to
16 MiB each. This is **not** a filesystem quota: reserve additional headroom
for a transient rollback journal (old versions of modified pages plus headers,
potentially about another database during a large prune or clear). The size
counter sums the main file and any `-journal`, `-wal` and `-shm` sidecars by
file length; it excludes user exports. Compressed records use checksummed gzip
members. A missing key, malformed payload, disk-full condition or lock failure
returns an error to the caller rather than a plausible but fake observation.

The page cache is bounded to 1 MiB (`PRAGMA cache_size=-1024`) instead of
SQLite's 8 MiB default, and the JSON, gzip and decode buffers are reused across
commits. With an unbounded cache a recording session grew resident memory by
about 5 MiB over fifteen minutes as the cache filled; with the bound the
resident set plateaus after warmup. Reads and writes are small enough that the
smaller cache costs nothing measurable, and no observation is dropped to keep
memory low.

## Privacy, export and recovery

The database is `$XDG_DATA_HOME/mochida/history.sqlite3`, normally
`~/.local/share/mochida/history.sqlite3`. New
directories use mode `0700`; database and export files use `0600`. The store
rejects a symlink at the target, a multiply linked database, a group/other
writable directory, and overly permissive database files. It assumes trusted
parent directories and does not defend against a compromised login or root.
Compression is not encryption. Process names, user IDs, boot IDs, timing and
resource usage can be identifying, as can application labels, grouping keys,
service hints and watch events. Command lines, environment and executable
paths are not fields in recorded samples. Text is bounded and stripped of
control characters; path-like process names are redacted. This does not make
arbitrary text safe for a shell.

`mochida history export PATH` writes **only retained observations** in sequence
order, one JSON object per line, to a new file. It never overwrites a file.
Do not share an export without inspecting it. On an export error discard any
partial output before retrying with a fresh filename.

Close other instances before clearing data. A **history-only clear**
(`Store::clear_history`) removes all checkpoints, local and UTC diary entries
and the recent identity index transactionally. It keeps Petdex discoveries,
including their names, first and last times, counts, ages, favorites, variants
and titles. An active process can count again after clearing the index.
An explicit **full reset** (`Store::clear`) also deletes the entire collection.
Neither reuses frame keys or removes exports or backups. SQLite secure
deletion is enabled; this cannot erase filesystem
snapshots, SSD wear-leveling copies or backups.

SQLite checks the database on open. Unknown versions, foreign schemas and
damaged databases are not silently replaced. **Stop all instances** before
recovery. Preserve a private copy of the database and any matching sidecars
together. Restore a known-good set, or move the damaged set aside and restart
to create an empty history. Do not mix sidecars from different copies. For a
full disk, free space before retrying recording; deleting a journal mid-write
can prevent SQLite recovery.
