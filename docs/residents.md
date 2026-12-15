# Reading Residents

The three views describe **one observation**. In replay they use that
observation's identities and readings, not the current process table.

- **Applications** groups by the recorded family key, not by visible name
  or parent PID. Two groups can have the same label. Expand a group to see
  its actual processes. Processes without a key (including older recordings)
  appear individually; a missing identity is not a new application.
- **Processes** lists individual tasks. Tree order uses observed parent
  relationships, rejecting stale, ambiguous and implausibly young parents.
  Filtering ignores folds and starts a new branch wherever a parent is
  absent from the results.
- **Services** shows observed system and user service groups plus individual
  kernel workers identified by `PF_KTHREAD`. A familiar name or long lifetime
  isn't enough. This is not a list of installed or stopped services.

Search matches a substring of the decimal PID, short process name, application
label or service description, ignoring case. Search, species and exact member
filters intersect **before** counting and totaling. A match on one worker
therefore need not include its siblings. Clearing a filter restores the
other members, if still present.

Resource sorts put larger values first, then unknowns. PID order is ascending;
groups use the lowest matching PID. Tree order in grouped views sorts labels
and keeps expanded members under their group. A selected row follows its
family key or PID **and start tick** while visible. If the row disappears
or the boot changes, the old activation is invalid. Select again; the
first row isn't an automatic substitute.

## Working with a running system

- A drawn row is bound to the displayed identity. A changed target between
  press and release cancels the click. If the process is no longer observed,
  the inspector won't silently open a different PID. A changed boot or
  historical frame invalidates the prior scene.
- **Space / Freeze** retains the displayed observation. The sampler, archive
  and live watches continue. The visible list remains searchable and sortable.
  Actions check the latest observation. Resume with Space. The **Past** button
  uses the bounded recent live trail and recorded last-seen events; absence is
  not proof of exit. Its historical profiles cannot edit watches.
- Right-click or press **O** for a menu. **I** profile, **G** family, **L**
  locate, **V** watch lifetime, **Y** watch app, **F** favorite by Petdex
  name, **P** copy PID, **S** copy readings. App headers have fold and family
  watch actions. Favorite stars follow the Petdex's short name, not a verified
  product. Favorites require recording and a discovered name.
- Copy is explicit and optional. The archive thread runs `/usr/bin/xclip`
  on X11 or `/usr/bin/wl-copy` on Wayland with data over stdin, not a shell.
  One foreground helper owns the clipboard until replacement, loss of
  ownership or application shutdown. A clipboard manager may retain a copy.
  The summary includes PID, start tick, state, CPU and RSS, not process name,
  paths, user names, command line or boot ID.
- `sort` accepts `tree`, `pid`, `cpu`, `rss`, `io`, `gpu`, `age`, `threads`.
  `species_filter` is 0 (all) or a species number 1–8. `dense` is boolean.
  Columns offers presets via Preferences. Edited sort, density and filter
  become defaults only with **8 → Save → Confirm**. Queries and frozen
  observations are not saved as preferences.

## What adds up

Group readings are **observed subtotals**, not system totals. Each matching
process contributes once, even when expanded. Don't add group headers and
their children. Stale members count toward group size but contribute no
metrics. State labels distinguish stale and mixed rows. If no member
has a reading for a metric, it is unavailable, not zero.

- CPU adds percentages of one logical core and can exceed 100%.
- RSS adds resident bytes, **including shared pages in each process**. It
  is neither unique memory nor an estimate of RAM freed upon exit.
- I/O adds measured kernel storage reads and writes per second. Some
  processes may not have been polled for I/O this interval.
- GPU adds [DRM engine time deltas](gpu.md) from the last GPU probe, not
  device usage percentages or context memory. Don't sum across frames.
- Threads are summed; age is the oldest matching non-stale process, not the
  installation time or verified application launch time.

See [Linux telemetry](telemetry.md) for sampling intervals and limitations.

## Synthetic refresh benchmark

```sh
cargo test --locked --release --lib --no-default-features residents::tests::benchmark_10k -- --ignored --nocapture
```

This measures 40 list refreshes per case on a balanced 10,000-process
fixture with 100 family keys. It excludes collection, identity inference,
painting and storage. It neither launches processes nor reads host telemetry.

One isolated cloud run (4 vCPUs, Rust 1.100.1, release, model fixture only)
produced these timings. They are not end-to-end frame times or budgets.

| View and order | Rows | p50 ms | p95 ms |
| --- | ---: | ---: | ---: |
| Applications, CPU, collapsed | 100 | 0.93 | 1.65 |
| Applications, CPU, expanded | 10,100 | 2.35 | 4.10 |
| Processes, tree | 10,000 | 1.19 | 1.68 |
| Processes, CPU | 10,000 | 0.82 | 0.86 |
