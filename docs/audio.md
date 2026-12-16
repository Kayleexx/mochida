# The village's sound

Everything mochida plays is made from a handful of numbers in `src/audio.rs`.
There are no audio files, no decoders and no samples to ship: the app synthesises
its own sound at 48 kHz in one bounded worker thread, so it stays offline,
lightweight and unaffected by the machine's codec situation.

## What you hear

| sound | what it is | how it is made |
| --- | --- | --- |
| village bed | a slow meadow wind that swells and settles | two one-pole filters over a deterministic noise source, plus a very quiet 110 Hz body |
| rain | soft patter, only while the village is raining | a lighter filter over the same noise, gated by the weather the app already draws |
| pet | one warm plucked note | kalimba-like partials at 523, 1047 and 1574 Hz, 5 ms attack, 0.26 s decay |
| treat | two marimba notes a fifth apart, the second a beat later | 659 and 988 Hz with the strong fourth partial a struck bar has |
| ball | a small pluck that falls in pitch as it drops | 760 Hz falling to 560 Hz over 0.18 s |
| bell | a tubular chime | inharmonic partials at 1, 2.76, 5.40 and 8.93 times 523 Hz, 0.85 s decay |

Every note is struck, not switched on: a few milliseconds of attack, then an
exponential die-away. That is the whole difference between the old two-tone
beeps and these.

## Levels

`ambient` and `effects` are separate buses, each 0-100 in the config
(`ambient = 28`, `effects = 50` by default). A bus at 0 is released instead of
playing silence, and a worker with nothing to do stops. Rain has no control of
its own on purpose: it belongs to the weather, so it appears and fades with it.
There is no music bus because mochida generates no music; the soundtrack in the
launch video is an external edit and is labelled as such.

## Cost

One thread, two filters, four voices of at most 1.4 s, and a 10 ms block of
stereo samples (3.8 KiB). Nothing is allocated per frame and nothing grows.

## Device handling

The worker opens ALSA `default` first, then `pipewire`, then `pulse`, and keeps
the first device that accepts 48 kHz stereo S16. This matters on machines where
the `default` alias is broken by two conflicting sound-server configurations —
the Arch desktop used for verification was one of them, and sound was silent
there before the fallback existed. If no device opens, Settings says so in a
sentence instead of pretending.

## Attribution

All of it is original: the synthesis above is written for this project and
shipped under the same MIT licence as the rest of mochida. Nothing is sampled,
borrowed or downloaded, so there is no third-party audio licence to honour.
