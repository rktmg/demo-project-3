# Nebula Synth (built-in instrument)

**Crate/source:** `crates/yamaar-engine/src/nebula.rs`; timeline integration in `crates/yamaar-engine/src/offline.rs` (`NebulaTrack`). Status: **PARTIALLY IMPLEMENTED**. The engine renders it and has headless tests; UI completeness is **UNVERIFIED** (the previous design note said there was no Plugins-tab knob row, no Device-tab row and no automation of its parameters; UI source files `yamaar-ui/src/browser.rs`, `app/browser_ui/inserts.rs`, `studio/views.rs` mention Nebula, and this was not re-checked). No comparison with the original's audio exists; the original cannot be run here.

## What the source defines (checked)

* `PARAM_COUNT` = 12 normalised (0..1) parameters stored in the effect's `params`: Wave, Attack, Decay, Sustain, Release, Cutoff, Resonance, Env > Filter, Volume, Tune, Fine, Mode.
* `yamaar_engine::nebula::MAX_VOICES` = 32 (`yamaar-audio-io/src/live_notes.rs` defines a separate `MAX_VOICES`, also 32).
* Per the earlier design note (read from the code, not re-run): waveforms sine, triangle, saw, square (saw and square with PolyBLEP); Poly and Mono modes (mono keeps a stack of held keys); exponential decay and release; TPT state-variable low-pass whose cutoff follows the envelope by up to 6 octaves; MIDI note on/off, sustain pedal (CC64), CC7, CC11, CC10 (equal-power pan), CC120/CC123 (all notes off), pitch bend of ±2 semitones.
* Deterministic: parameters and each voice's filter and pitch refresh on a 32-frame grid of the absolute timeline, events apply at their exact frame, so output is the same for different block sizes (a unit test checks bit-identical output).
* Real-time safe core: fixed arrays, no allocation in `render`.
* A MIDI track with an enabled Synth card renders through `NebulaTrack` instead of the built-in note renderer, in both export and live playback (both use `render_live`).
* After a seek or loop jump the synth resets and replays earlier controllers, bend, pedal and held keys; notes sounding at the jump re-attack from silence.

## Not implemented (per the earlier note)

Live keyboard/MIDI input into a Nebula track (live input goes to hosted instruments), modulation wheel, LFO, unison, second oscillator, internal effects, a 5 ms bypass fade (bypass silences at once), a 10 ms hard-stop fade at loop or project end, automation of the 12 parameters. The exact order of note-off versus note-on at the same frame was not matched to the original.

## Tests

`crates/yamaar-engine/src/nebula.rs` (unit tests: parameter table, defaults, block-size independence, harmonic content, sustain pedal) and `crates/yamaar-tests/tests/midi_render.rs` (`nebula_synth_card_plays_the_track_notes`). Run: `cargo test -p yamaar-engine nebula`, `cargo test -p yamaar-tests --test midi_render`.

See [AUDIO-ENGINE.md](AUDIO-ENGINE.md), [../user-guide/EFFECTS.md](../user-guide/EFFECTS.md).
