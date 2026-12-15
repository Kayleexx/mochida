# Local sprite packs

Mochida's marketplace is a local catalog. There is no server, account, downloader
or payment system. The two built-ins are [Kiln kit](../packs/kiln.toml) and
[Lantern bee](../packs/pollen.toml). They can be exported but not replaced or
removed. [Lagoon drop](../packs/lagoon.toml) is a complete, installable example.

From the repository root, with `mochida` on your path:

```sh
mochida packs list
mochida packs install packs/lagoon.toml
mochida packs activate lagoon
mochida packs export lagoon my-copy.toml
mochida packs reset
mochida packs remove lagoon
```

Preview the catalog in GUI tab 5. Use the pack **ID**, not the name of the
imported file, for activation, export and removal. Activation selects one
pack; reset returns to the default art. Removing the active pack also resets
the selection. Export creates a new file in an existing directory, never
overwriting a file. It preserves the original manifest, including comments.
Inspect comments for private information before sharing.

## Make a species

Copy `packs/lagoon.toml`, change its `id`, `species`, `alt`, `author` and
`license`, then edit its pixel rows. For animation, copy the entire
`[[frames]]` section, change some pixels and adjust `ms`. See `packs/kiln.toml`
for an example of a slow blink. Keep the silhouette recognizable without
animation or color, avoid flashing, and describe the character in `alt`.
Only share artwork you have permission to distribute.

**Version 1** is one UTF-8 `.toml` file, no larger than 8,192 bytes. A pack
defines one species with one shared palette, one inline atlas, one habitat and
one or more process rules. All fields are required; unknown fields are rejected.

| Field | Meaning |
| --- | --- |
| `format` | Integer `1`. Other versions are rejected. |
| `id` | Unique, 1–40 characters. Start with `a`–`z`; continue with lowercase ASCII letters, digits or `-`. |
| `author`, `license` | Creator and license, preferably an SPDX identifier. The loader does not verify ownership or legal terms. |
| `species`, `alt` | Species name and plain-text visual description. Each of the four metadata strings must be nonblank, at most 160 UTF-8 bytes and free of controls, line/paragraph separators and bidirectional overrides. |
| `processes` | Array of 1–32 rules, each 1–64 ASCII bytes. Letters, numbers, `.`, `-`, `_`, `+`, and optionally a final `*`. Matching ignores ASCII case. `cargo` matches only that name, `clang*` also matches `clang-18`, and `*` matches every name. No regexes, shell or command lines. |
| `habitat` | Integer 0–6: forest, workshop, caves, village, grove, sanctuary, tunnels, respectively. |
| `[palette]` | 1–16 case-sensitive letter or digit keys (ASCII), each mapped to a six-digit RGB hex string without `#`. `.` is transparent. `000000` is reserved; use e.g. `010101` for near-black. |
| `[[frames]]` | 1–8 frames, played in file order and looped. Each contains `ms` (integer 150–10,000) and `rows` (24 strings of 24 pixels, top to bottom, left to right). Only `.` and declared palette symbols are valid. Every frame needs at least one visible pixel. |

## Validation and recovery

There are no archive entries, compressed payloads, image references, scripts,
or external files to extract or load. Both file size and bytes read are capped
before TOML parsing. Each decoded pack has at most 4,608 XRGB pixels (18 KiB).
The catalog allows 64 installed filenames in addition to the built-ins.
Damaged or mismatched manifests are omitted from browsing and cannot be activated
or exported. To replace a pack, export a backup first, remove it, then install
the revised file. For a safer trial, use a different ID and keep the original.

Supply ordinary paths without `..` or symlinks, including in parent directories.
Linux directory descriptors and no-follow opens keep file operations anchored
to the selected directory. New directories use mode `0700`, files `0600`
(subject to umask). A writer takes an advisory lock for catalog mutations;
retry if another writer is busy. A validated import is staged in the same
directory, synced and published with an atomic no-replace rename. A failed or
interrupted write can leave an ignored `.pack-*` temporary file, not a partial
installed pack. `.active` records only the selected ID. Reset clears it.

Use a private local catalog and a trusted export directory. This design treats
pack bytes as untrusted, not an attacker with write access to your account.
Manual edits can bypass catalog limits or invalidate a selection. If that
happens, reset the selection and move surplus or damaged `.toml` files out of
the catalog. Filesystems without Linux locking or atomic no-replace support
may reject writes rather than silently overwrite data.
