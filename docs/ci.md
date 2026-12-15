# Linux CI

The [workflow](../.github/workflows/linux.yml) runs on pull requests, pushes
to `main` and tags. A push to a feature branch with an open PR starts only the
PR run. A newer run for the same ref cancels the old one.

`verify` uses Ubuntu 24.04 and Rust 1.100.1 with rustfmt and Clippy. Formatting
runs before native package installation. Dev and test builds omit debug info;
the release profile is unchanged. Packaging builds the release binary once for
the benchmark and both display tests. The Xvfb and nested Weston sessions keep
screenshots on the runner and don't record video. `audit` checks the lockfile
in parallel using a checksum-verified cargo-audit binary.

## Caches

- [Swatinem/rust-cache](https://github.com/Swatinem/rust-cache) restores Cargo
  registry and Git dependencies, not `target/` or Cargo's installed binaries.
  Only successful `main` runs save this cache.
- [sccache](https://github.com/mozilla-actions/sccache-action) reuses eligible
  Rust compilations via GitHub Actions cache. Incremental compilation is off
  for CI. Linking still runs locally. GitHub scopes PR writes to the PR merge
  ref; they cannot replace `main` entries. No repository secrets are needed.

Check the rust-cache restore log and the sccache post-run statistics separately.
A registry hit doesn't guarantee compiler hits: toolchain, feature or profile
changes can cause misses. Compare consecutive runs on the same PR with the
same lockfile before drawing timing conclusions.

For local checks, follow the [reproduction guide](reproduce.md). Neither cache
is required. Run the display tests on isolated displays, not your desktop.
