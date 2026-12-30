# ADR-0024: Beat Station channels are played live from the keyboard

Status: Accepted (owner's request of 2026-12-26); extends ADR-0021

## Context
A Beat Station channel sounded only from its steps and notes. The keyboard played an armed MIDI track of Studio Mode and nothing else,
so nobody could try a drum, a sample or a synth of the Beat Station before writing notes for it.

## Decision
1. **The keyboard plays the selected channel**, whatever it is: a drum, a sample, the synth or a hosted instrument.
2. **Which one is played**: in Beat Lab the selected channel, also when a MIDI track is armed in Studio Mode. In Studio Mode with the
   Beat Station page open, an armed MIDI track goes first. One target at a time (`StudioApp::live_rack_channel`).
3. **The sound enters the strip the channel plays into**, before its effects, with the volume and pan of the channel. A muted channel,
   or one silenced by another channel's solo, takes no notes.
4. A drum or sample plays one shot for each key press, as in a pattern: at the pitch of the key when the channel has a root, as
   recorded when it has none. At most 24 hits sound at once; the oldest gives way.
5. A channel nothing in the song plays has no strip in the engine. While it is the live channel it gets one marked `live_only`; the
   next renderer does not take over its state.
6. Everything is made when the renderer is built (`offline/live_voice.rs`). Playing allocates nothing in the audio callback.

## Consequences
- A held synth note goes on across an edit of the project: the voice is handed to the next renderer.
- Not done: playing two channels at once, one from each of two keyboards; recording the live notes into a pattern.
