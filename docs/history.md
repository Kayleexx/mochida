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

## Privacy, export and recovery

The database is `$XDG_DATA_HOME/mochida/history.sqlite3`, normally
`~/.local/share/mochida/history.sqlite3`. New
directories use mode `0700`; database and export files use `0600`. The store
rejects a symlink at the target, a multiply linked database, a group/other
writable directory, and overly permissive database files. It assumes trusted
parent directories and does not defend against a compromised login or root.
Compression is not encryption. Process names, user IDs, boot IDs, timing and
resource usage can be identifying. Command lines, environment and executable
paths are not fields in recorded samples. Text is bounded and stripped of
control characters; path-like process names are redacted. This does not make
arbitrary text safe for a shell.

`mochida history export PATH` writes **only retained observations** in sequence
order, one JSON object per line, to a new file. It never overwrites a file.
Do not share an export without inspecting it. On an export error discard any
partial output before retrying with a fresh filename.

`mochida history clear --yes` deletes all checkpoints, local and UTC notes,
identity records, Petdex entries, variants, titles and favorites transactionally,
without reusing old frame keys. Exports and backups
are separate. SQLite secure deletion is enabled; this cannot erase filesystem
snapshots, SSD wear-leveling copies or backups.

SQLite checks the database on open. Unknown versions, foreign schemas and
damaged databases are not silently replaced. **Stop all instances** before
recovery. Preserve a private copy of the database and any matching sidecars
together. Restore a known-good set, or move the damaged set aside and restart
to create an empty history. Do not mix sidecars from different copies. For a
full disk, free space before retrying recording; deleting a journal mid-write
can prevent SQLite recovery.
