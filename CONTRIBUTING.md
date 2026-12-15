# Working on mochida

Read [the build decisions](docs/decisions.md) and [reproduction guide](docs/reproduce.md). Prefer small modules; don't put procfs, storage, network requests or blocking device work in paint callbacks. No fabricated values or CPU/pressure equivalence. Preserve unknowns, boot identity and start ticks. Keep packs declarative.

Run the checks in `.github/workflows/linux.yml`, including GUI scripts under **isolated** Xvfb, not a personal session. Use temporary XDG directories, owned children and synthetic fixtures. Never commit private exports, real command lines or identifying screenshots. Include before/after measurements for hot-path changes. New dependencies need feature, license and audit review. Keep Cargo.lock current.
