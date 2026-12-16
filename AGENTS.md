# Working on mochida

This repository is developed with Capy, an agentic coding tool. The workflow,
the prompts, the decisions and the measurements behind the current code are
written down in [docs/building-with-capy.md](docs/building-with-capy.md).

## Rules that hold for any change

- Linux only for now. The collector, identity evidence and capability probes are
  Linux-specific behind `cfg(target_os)`; a port needs real discovery, stable
  identities and measured budgets before it can claim support.
- Read only. mochida never signals, renames, pauses or stops a process.
- No fabricated values. `--` means unavailable and `?` means unverified, and that
  distinction is load-bearing in the UI and in the tests.
- First-party code contains no `unsafe`, no `unwrap`, no `expect` and no
  recoverable panics. Bounded allocations, no per-frame allocation in paint.
- No audio files and no new dependencies without a defect that needs them. The
  sound is synthesised; see [docs/audio.md](docs/audio.md).
- Cross-platform work stays deferred.

## Before you push

```sh
cargo test --offline
cargo clippy --offline --all-targets -- -D warnings
cargo fmt --all -- --check
cargo build --release --offline
cargo build --offline --no-default-features
```

CI runs the same four gates plus `scripts/audit.py` (walks every screen on a
private display) and `scripts/gui.py` (the village harness). `scripts/record.sh
OUT SECONDS` records the village under real churn and scores every frame with
`scripts/continuity.py`; `MOCHIDA_STRESS=1 cargo test --offline churn_never_breaks`
runs the same continuity checks deterministically.

## Honesty rules for results

- A green CI run is not evidence that a feature works; render it and look at it.
- Numbers in the README come from a measured run on the machine named there.
- Known defects stay written down. The standing-overlap residue recorded in
  [docs/performance.md](docs/performance.md) is one of them.
