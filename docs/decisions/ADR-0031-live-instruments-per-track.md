# ADR-0031: Live notes play the instrument of their track; monitoring follows the input's clock

Status: Accepted (owner's order of 2026-12-26). Extends [ADR-0024](ADR-0024-live-beat-station-keyboard.md).

## Context
Live notes had one instrument for the whole program: the plug-in of the first armed track that listens to every input. All other
armed tracks were silent or played by one built-in voice that went past the mixer, so a track sounded different live than in playback. A track
that listens to one device or channel never played its plug-in. While recording, every armed MIDI track recorded every
device. And a monitored input, whose device has its own clock, ran out of samples (or fell behind) after some minutes.

## Decision
1. **Every MIDI track that listens** (armed, or "play the input without arming") **has its own live instrument**: its plug-in, its Synth
   with the settings of the card, or the built-in note sound. The sound enters the track's strip before its effects, so effects, sends, fader,
   Mute and Solo apply as they do in playback. A track whose instrument is missing or switched off is silent, as its clips are.
2. **A live event carries the id of its track** through the ring to the audio thread (`NoteSender::send_to`, `Renderer::live_to`). The device
   thread sends it once for each track whose input choice (device, channel) lets it through. The computer keyboard plays the first track
   that listens to every input, as before.
3. **Notes without an address** (the MIDI Editor's preview, no project) play as before.
4. **A track records what it listens to**, not what every device sends.
5. **Held keys survive an edit**: a rebuilt renderer takes over the voices of the same instrument.
6. The built-in sound knows the sustain pedal and CC7 / CC10 / CC11 live, as it does in a clip.
7. **Input monitoring follows the clock of the input** (`MonitorRing`): the playback side reads it a trace faster or slower, by a smooth curve
   between the samples, so that the small cushion stays where it is. While the clocks agree the samples are not touched, and the
   delay is as small as before. That they differ shows when the callbacks of the two devices change places: the cushion loses a whole
   block at once. From then on one block more is kept, so only the first such moment can be heard. A cushion that runs dry again within
   five seconds is too small for this computer and grows by a block, up to a quarter of the ring.

## Consequences
- While a MIDI track is armed the graph is rendered with the transport stopped too, which costs processor time. Before, this was so for plug-ins.
- Nothing is allocated, locked or logged in the audio thread for any of this.
- Tested with scripted MIDI devices and with simulated clocks. No real device was used.

## Guards
`crates/yamaar-tests/tests/live_midi_tracks.rs`, `crates/yamaar-gui-tests/tests/midi_multi_shell.rs`, `crates/yamaar-gui-tests/tests/audio_device_transitions.rs`, the unit tests of
`yamaar-engine/src/live_keys.rs`, `yamaar-audio-io/src/monitor_ring.rs` and `yamaar-audio-io/src/live_notes.rs`.
