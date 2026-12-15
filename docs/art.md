# Built-in pixel art

`src/art.rs` paints an original spring valley and its inhabitants with the Rust standard library. It does not read telemetry, load files, access the clock, or initialize a display. The caller chooses the light, inhabitants, poses, and animation timing.

## Backdrop

`landscape(night: bool) -> Vec<u32>` returns a fully painted **960 × 540** image. Pixels are row-major `0x00RRGGBB` words; the origin is at the top left. The opening 640 × 300 crop starts at `(160, 120)`. Scale with nearest-neighbor sampling to keep one-pixel outlines crisp.

The image occupies 2,073,600 bytes. Generate it when the lighting changes, not for every viewport or frame. A fixed local generator scatters foliage, pebbles, flower clusters and ripples around hand-placed landmarks. Night uses the same geometry, a cooler palette, stars, fireflies, and pools of lantern light. The tunnel remains lit independently below the turf.

Useful world coordinates for foot placement:

| Area | Reference point or extent |
| --- | --- |
| Western forest clearing | `(151, 367)` |
| Cottage steps | `(303, 310)` |
| Meadow | `x=260..460`, `y=340..390` |
| Footbridge deck | `(589, 348)` |
| Workshop steps | `(719, 322)` |
| Eastern spirit gate | `(886, 360)` |
| Underground | Turf starts at `y=435`; floor follows `505 + round(15 × sin(x / 63))`, in radians |

These are art landmarks, not collision or process-classification rules.

## Creature tiles

`sprite(kind: u8, seed: u64, frame: u8, sleep: bool) -> [u32; 24 * 24]` paints a single **24 × 24** tile without heap allocation. The pixel format matches the backdrop, except zero means transparent. Skip those pixels rather than interpreting the high byte as alpha. An unscaled tile’s foot anchor is approximately `(12, 23)`. Draw any ground shadow before compositing the tile.

| Kind | Creature | Identifying details |
| ---: | --- | --- |
| 0 | Mochi | Round body, tiny ears |
| 1 | Crabbie | Alternating raised pincers |
| 2 | Shroomie | Spotted mushroom cap |
| 3 | Nekomata | Pointed ears, twin tails, collar bell |
| 4 | Dorami | Golden crest, small wings |
| 5 | Mogura | Miner’s lamp, digging paws |
| 6 | Zombie ghost | Stitched head and crossed eyes when awake |
| 7 | Mochida | Red scarf and leaf sprout |
| 8 | Farewell spirit | Floating halo |

Unknown kinds fall back to Mochi. The seed controls variations such as coat, ear shape, eyes and flowers. Use the same seed for all poses of the same identity. The low two bits of `frame` select the walking phase. With `sleep=true`, closed eyes and two slower breathing poses replace the walk. A static pose can use frame zero in either state.

Each tile is 2,304 bytes. Cache a bounded set of visible variants, rather than retaining all poses for every process. A complete set of eight poses for nine kinds at one seed costs 165,888 bytes. The built-in art does not handle external sprite packs or choose process state.

## Verification

Run `cargo test art::tests` for coverage of complete and repeatable landscapes, lighting transitions, canvas clipping, unknown kinds, species differences, animation and tile bounds. For a visual check, compare both lighting modes at the opening crop and inspect a sheet with one column per kind and a row per pose. Check that the walking feet stay inside their tiles, the two ghost forms are distinguishable without color, and the bright windows line up with the buildings after dark.
