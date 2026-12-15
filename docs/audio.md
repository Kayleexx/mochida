# Audio

Build with the `audio` feature and the ALSA development headers (`libasound2-dev` and `pkg-config` on Ubuntu). The module uses `alsa` 0.10 and the standard library. It needs no recordings, downloads or external player.

`Audio::default()` starts silent. Apply both volume settings with `set(ambient, effects, rain)`; each level is a percentage, capped at 100. Rain adds filtered noise to the ambient pad, so it follows ambient volume. `cue()` plays a brief two-tone chime at the effects level. Repeated triggers restart the chime rather than building a queue.

The first nonzero setting starts a worker. With only effects enabled, it sleeps without holding a device between chimes. The worker opens ALSA’s `default` playback device for 48 kHz, signed 16-bit stereo and synthesizes 10 ms blocks. All device work, including recovery and close, happens off the event loop. Setting both levels to zero or dropping `Audio` signals the worker to discard pending audio and exit asynchronously.

Changes to either volume in Preferences publish both levels and the rain flag atomically. Active playback reads the latest mix at the next 10 ms block without restarting the worker or reopening the device. While muted, resting or hidden with no visible pocket, edits only change the stored preferences. Playback resumes with the latest levels when sound is enabled and a window is visible again.

`error()` returns the last startup or playback failure for this session. Audio stays silent after a failure; set both levels to zero and then re-enable sound to retry. Check that ALSA has a working `default` playback device if the error persists.

## Testing

`cargo test --locked --lib audio` exercises the synthesizer, controls and Preferences updates without requiring hardware. For a silent integration run, create a temporary ALSA configuration containing only `pcm.!default { type null }` and set `ALSA_CONFIG_PATH` to its absolute path for the application process. Enable effects, trigger a cue, enable ambient sound and rain, change both levels rapidly, then mute both levels. Check that `error()` stays empty and the `mochida-audio` thread exits. The null sink verifies the playback path, not perceived sound quality.
