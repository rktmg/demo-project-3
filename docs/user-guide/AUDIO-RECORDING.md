# Audio recording

Status: **IMPLEMENTED with test doubles; UNVERIFIED on real hardware.** Recording has been exercised with scripted inputs, ALSA's `null` device, and on Linux with real sound servers (PulseAudio, PipeWire) whose microphones were virtual. No microphone or sound card has been used in any recorded test.

## How it works

1. Choose an **Audio Input Device** in **Options > Audio Settings...** (Settings > Audio). Capture channels are limited to 32 (`MAX_CAPTURE_CHANNELS`); on Windows the back-end has run under Wine only, on macOS never.
2. Arm an **audio track** and choose its input (the track's IN menu lists the capture inputs).
3. Press **Record**. The Record button's right-click menu (`app/record_menu.rs`): Punch, Pre-roll, Show the recordings folder, **Count-in** none / 1 bar / 2 bars (saved with the project), **MIDI overdub / replace** (saved as `midiReplace`), and **Loop recording: every round of the loop is a take** (not saved; it does nothing while a MIDI track is armed, because MIDI is recorded in one straight pass).
4. The recorder writes the take to disk while recording (`yamaar-engine/src/recorder/`); on stop the pass becomes clips on the armed tracks as **one undoable edit**; recorded files stay on disk after undo.
5. Recording over audio keeps what was there: old and new become **takes**, and the best parts are chosen in the strip under the tracks ([PLAYLIST.md](PLAYLIST.md)).
6. **Input monitoring** and the **metronome** are available; the metronome click is mixed only in live playback, never in an export. Count-in and the click were tested with test doubles, not heard on hardware.

## Safety behaviour (tested with doubles)

* A recording comes from the chosen input only. If that input is unplugged, or the system would switch to another one, the recording stops, the take is kept and the status line says why.
* Choosing another input, No Input, another output, sample rate or buffer size while recording also stops the recording cleanly, with the reason. Press Record again to go on with the new device.
* The input and the output device may be two different ones, each with its own clock: monitoring follows the clock of the input, so it does not run dry or fall behind in a long session (one short gap is possible, when the two clocks first drift apart). On a busy computer the delay grows until the sound is steady; the status line says how long it is. While a track is monitored, choosing another input switches to it at once. An input that comes back is heard again without a click.
* Settings > Audio says which input is open now ("Active input") and through which driver.
* Tests: `recording_device_loss_shell.rs`, `audio_device_transitions.rs` and `recording_real_server.rs` in `crates/yamaar-gui-tests/tests/`; what happens with real hardware is **UNVERIFIED** ([../testing/EXTERNAL-VERIFICATION.md](../testing/EXTERNAL-VERIFICATION.md) H3, H4, H13 to H18).
* Free disk space is checked before recording (`yamaar-audio-io/src/disk_space.rs`; the Windows/macOS free-space calls never ran).

## Not present / limited

Rec. offset editing is by buttons only; punch and pre-roll are not saved; no per-track input channel naming; a render-time free-space check is absent.

See [MIDI.md](MIDI.md) for MIDI recording and [../development/DEBUGGING.md](../development/DEBUGGING.md).
