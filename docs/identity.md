# Application and service evidence

`Proc.app` is optional. A missing value means **no usable evidence**, not a
background task, an idle process, or a new family. The process remains
individually addressable by boot ID, PID and start tick. Identity is collected
with the sample, never looked up while drawing or retroactively during replay.
Old observations without `app` still decode.

Compare `app.key`, not the label, to group rows. It describes a product or a
particular service unit, **not** a window, login, distinct browser profile,
launch or installation. Multiple launches and users of one product can share
a key. Two unrelated services can display the same generic label but retain
different keys. Native and Flatpak installations use separate key spaces.

## First matching rule wins

1. **Executable** (`verified: true`). Exact `/proc/PID/exe` target in a short
   list of common native paths for Firefox, Google Chrome, Chromium, Brave,
   Visual Studio Code and Mochida. A browser renderer using the same executable
   belongs to the product even if its short name differs. A copy with the same
   basename elsewhere is not a match. The list is `known` in `src/identity.rs`.
2. **Flatpak scope** (inferred). A systemd `app-flatpak-ID-INSTANCE.scope`
   or `app-flatpak-ID[@INSTANCE].service` with a dotted ID (at least three
   nonempty components). Group by ID without the instance. Show a built-in
   public name, the indexed system desktop name, or `Flatpak app`. This
   recognizes a scope, not proof of package provenance or containment.
3. **Desktop entry + executable** (verified). The target exactly matches a
   unique eligible desktop launch command. The key uses the desktop file ID.
   No basename search, PATH lookup, command expansion or launcher execution.
4. **Application scope** (inferred). If the executable is unavailable, match
   the desktop ID in `app-ID-INSTANCE.scope` or `app-ID[@INSTANCE].service`
   against a built-in alias or an indexed system entry. Accept `gnome-` and
   `KDE-` launcher prefixes. A readable but unrecognized executable in another
   application's scope is not enough: e.g. a terminal's shell and its child
   servers do not become the terminal. Scope instances must be nonempty
   hexadecimal strings; unit escapes are not decoded.
5. **Service cgroup** (verified membership). A leaf `.service` under
   `/system.slice/` or `/user.slice/`, excluding the `user@` manager and
   `app-` launchers. The full cgroup, including any instance and user slice,
   determines the key. `service` says `System service` or `User service`.
   Only selected well-known units have specific labels; others use the
   generic service type. Processes in one service can be different programs.
6. **Helper executable + parent** (inferred). Only Firefox's `plugin-container`
   and Chrome/Chromium's `chrome_crashpad_handler` at specific installed paths
   can inherit a key, and only from a directly identified matching browser
   parent observed in this scan. Both UIDs must be known and equal, and the
   parent must not be younger. No recursive or short-name inheritance.

`verified` means direct matching evidence, **not** authentication. Paths,
unit names, namespaces and desktop metadata can be misleading. A short
`comm`, a tree edge alone, a species, CPU usage or a GPU client never
establishes app identity. Polling can miss transitions, especially execs
that leave the same visible metadata.

## Privacy and limits

The sampling worker reads a bounded `exe` link (under 1 KiB), and where
needed `cgroup` (unified `0::` or v1 `name=systemd`) and `stat` (8 KiB
each). It uses a single directory descriptor per probe and checks PID,
start tick, short name and parent against the sampled row again before
assigning evidence. These are not atomic snapshots. No target binary,
command line, environment, home-directory desktop file or process root
is opened. No raw paths, unit strings or launch commands go in `app`.
Labels come from a fixed vocabulary or the system's public desktop names.
Keys are opaque 64-bit hashes, not encryption, guaranteed unique IDs or
an anonymity boundary. They can be correlated or guessed and the hash
algorithm may change between Rust versions. Protect exports as sensitive.

At most 16,384 rows per scan are considered in rotating order. Skipped,
stale, kernel-thread and zombie rows receive no attribution. Positive
matches and helper links are checked anew each scan, including same-name
execs. A deleted executable link is not a match. Losing an executable
that established identity cannot substitute a weaker scope match.

Separate from displayed identity, the resolver remembers at most one
prior key per listed PID (65,536 in the collector), guarded by boot and
start tick. If the same lifetime loses attribution, the old key goes in
`uncertain_families`, not `Proc.app`. This persists across repeated probe
failures, skipped probes and desktop index changes, even after a listed
but unreadable PID's stale row expires. A fresh match replaces that
evidence; absence, PID reuse, gaps and boot changes discard it.

Only complete negative lookups for previously unidentified non-helpers
can be reused. They must match PID, start tick, short name, UID and parent.
One PID bucket out of four refreshes each scan, and entries expire after
12 seconds. Sleeping or idle rows with zero measured CPU instead refresh
after 8–12 seconds (staggered by PID). These delays can postpone discovery,
not keep a stale positive match. The collector checks `stat` every scan.
Gaps, boot changes and changed desktop indexes clear negative entries.

The resolver rebuilds its `/usr/share/applications` index no more often
than once a minute, reading 16 directory entries per scan, up to 512
entries, without recursion. Only regular, non-symlink `.desktop` files
up to 16 KiB are accepted. The previous index remains active until the
pass finishes; the first scans may have no desktop matches. If truncated,
the index disables command matching rather than assuming uniqueness.
Only the main `Desktop Entry` section, `Type=Application`, non-hidden
entries and simple unlocalized `Name` values of at most 64 bytes qualify.
For direct matching, `Exec` must be a simple `/usr/` or `/opt/` command
(bare names map to `/usr/bin/`), optionally with `%f`, `%F`, `%u` or
`%U` fields. Common interpreters, wrappers and generic server names are
excluded. Quoting, actions, complex commands and custom packaging can
leave genuine applications unidentified.

## Reproduce the resolver-only timing

```sh
cargo test --release --locked --no-default-features --lib identity::tests -- --include-ignored --nocapture
```

The ignored timing fixture runs 100 passes over 300 synthetic stat,
symlink and cgroup records (100 recognized browser executables and
200 unrelated sleepers) in a temporary directory. It checks the attribution
count on each pass. These are wall times on cached ordinary files, not
live procfs, desktop index construction, total scan times or CPU percentages.
On the same Ubuntu build guest, one release run at `80d380b` measured
**0.758 ms median / 1.168 ms p95**. Rechecking every positive instead of
reusing it for up to three scans measured **1.872 / 3.183 ms**. Both runs
include the first pass. The extra filesystem reads prevent a cached positive
from masquerading as fresh evidence.
