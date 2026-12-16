# Working on Mochida

Mochida is a native Linux monitor with a read-only collector and an original
pixel-art village. See [Building with Capy](docs/building-with-capy.md) for the
implementation history and [performance notes](docs/performance.md) for the
measurement setup.

- Keep telemetry, identity evidence and cosmetic state distinct. Display `--`
  for unavailable values and `?` for unverified values.
- Keep collections bounded and dependencies minimal. Keep procfs, database and
  network I/O out of paint callbacks. Preserve offline operation.
- Use typed errors for recoverable failures. First-party Rust forbids unsafe
  code, unwrap, expect and recoverable panics.
- Preserve creature identity and motion across samples. Use frame traces to
  check new lifecycle behavior.

Use the lockfile and add `--offline` when dependencies are cached.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-features
cargo test --locked --no-default-features
cargo build --locked --release
cargo build --locked --no-default-features
MOCHIDA_STRESS=1 cargo test --locked churn_never_breaks
```

The Linux workflow also exercises the X11 and native Wayland windows and
validates the packaged application. Run device checks on hardware when making
a hardware support claim.
