# GUI workers

The second native window shares the event loop and latest observation. Watch
rule edits replace a single pending value without waiting on the sampler.
The sampling worker evaluates watches before it publishes or records a frame.
The archive worker handles preferences, optional notifications, onboarding
and bounded summaries. These share the existing queue: slow storage or desktop
services can delay delivery or cause drops, not block the event loop.

The GUI owns the current view. Two threads do the expensive work: one scans
procfs and one owns SQLite and local pack operations. The headless recorder
uses neither thread.

## Collection and recovery

The GUI takes observations without waiting. The mailbox holds at most one
error and one newer sample. An error invalidates a waiting older sample, not
the last view already shown. Even if collection recovers before the GUI polls,
it receives the stale signal first and the latest recovery on the next poll.
`skipped` counts merged mailbox entries, not missing archive records.

A failed scan preserves the collector's lifecycle state. Consecutive failures
double the normal start-to-start period up to 30 seconds. At the default
one-second period, retries are spaced 2, 4, 8, 16, then 30 seconds apart.
Success restores the configured cadence and marks the observation gap.
Sampling continues at the capped interval during a persistent I/O failure.

Each worker can reset its own state after **three** unwinding panics per
session. The fourth stops that worker and `Workers::failed()` reports it.
The sampler reconstructs the collector after backoff; the archive discards
the connection and reopens the existing store on the next history job.
An interrupted job is not replayed: it might already have changed a favorite
or committed a write. Recovery never deletes a database or replaces an
unreadable archive. This is not protection against aborts, process death,
exhausted memory, or blocked system calls.

## Recording and gaps

The job queue holds six requests, replies eight. Submission never waits for
capacity. A full queue can reject a UI request or drop a sample without
blocking the sampler. Replies can backpressure the archive, not collection.
Shutdown wakes a parked sampler and drains replies within a shared two-second
join deadline.

With recording enabled, each failed scan, paused observation, or rejected
record increments `lost` once. The sampler hands its pending count to the
next accepted record. The archive carries that count **plus the failed record**
forward across write failures, including when other records are already
queued. Only a successful write clears the archive's pending count. A normal
write error pauses new submissions; correct the underlying problem and use
`P` to resume. Jobs accepted before pause can finish. A final gap with no
subsequent write is not durable. No-history mode opens no history store and
does not accumulate gaps.

## Historical reads

`Recent` is an explicit request, not a sampler side effect. It consults the
newest 30 keys directly and returns a chronological suffix of at most 30 complete
observations and 5,000 process rows. It stops before the first frame that
would exceed the row budget, even if that is the newest frame.

`Trail` walks back at most 20 consecutive sequence numbers, including the
selected frame, and returns CPU readings oldest first. A different boot,
missing earlier checkpoint, or a gap before an observation ends the walk.
The gap-bearing observation itself remains eligible. A missing, reused or
stale process produces an unknown value, not zero. The response echoes the
process identity and selected key so the GUI can reject late replies.
Neither query infers order from wall-clock time.
