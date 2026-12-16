# The village's sound

Everything mochida plays is made from a handful of numbers in `src/audio.rs`.
There are no audio files, no decoders and no samples to ship: the app synthesises
its own sound at 48 kHz in one bounded worker thread, so it stays offline,
lightweight and unaffected by the machine's codec situation.

## What you hear

| sound | what it is | how it is made |
| --- | --- | --- |
| village bed | a slow meadow wind that swells and settles | low-pass noise with a slow swell |
| rain | soft patter, only while the village is raining | filtered noise that fades with the village’s storage-pressure weather |
| pet | one warm plucked note | kalimba-like partials at 523, 1047 and 1574 Hz, 5 ms attack, 0.26 s decay |
| treat | two marimba notes a fifth apart, the second a beat later | 659 and 988 Hz with the strong fourth partial a struck bar has |
| ball | a small pluck that falls in pitch as it drops | 760 Hz falling to 560 Hz over 0.18 s |
| bell | a tubular chime | inharmonic partials at 1, 2.76, 5.40 and 8.93 times 523 Hz, 0.85 s decay |

Each note has a short attack, an exponential decay and a tapered tail.

## Levels

`ambient` and `effects` are separate buses, each 0-100 in the config
(`ambient = 28`, `effects = 50` by default). Set the levels in Preferences
(`8`). Sound starts off and can be enabled in Settings (`6`, then `s`).
With both levels at zero the worker stops. In effects-only mode the device
opens for a note and closes when the notes finish. Rain fades in and out with
observed system pressure. The Weather effects setting also controls the rain
layer. The showcase uses a separately edited instrumental.

## Cost

One thread, two filters, four voices of at most 1.4 s and a 10 ms stereo
synthesis block (1.9 KiB). The worker fills the device buffer when ALSA can
take more samples. Care cues come from completed interactions.

## Device handling

The worker opens ALSA `default` first, then `pipewire`, then `pulse`, and keeps
the first device that accepts 48 kHz stereo S16. This matters on machines where
the `default` alias is broken by two conflicting sound-server configurations —
the Arch desktop used for verification was one of them, and sound was silent
there before the fallback existed. Settings shows a playback error if device setup fails.

## Attribution

All of it is original: the synthesis above is written for this project and
shipped under the same MIT licence as the rest of mochida. Nothing is sampled,
borrowed or downloaded, so there is no third-party audio licence to honour.
