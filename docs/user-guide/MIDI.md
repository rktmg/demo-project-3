# MIDI

Status: **IMPLEMENTED with scripted devices; UNVERIFIED with real MIDI hardware.**

* **MIDI files:** import and export (File > Export MIDI File... needs a MIDI track): `yamaar-midi`, `yamaar-app/src/export_midi.rs`.
* **Live input:** Options > MIDI Settings... chooses input devices and channel filters; armed or monitoring MIDI tracks hear the input. **Each of them plays its own instrument** (its plug-in, its Synth or the built-in sound) through its own effects, sends and fader, so it sounds live as it will play back. Give each track its own input device or channel to play several instruments at once, or the same one to layer them. The sustain pedal and the volume, pan and expression controllers work on the built-in sound too. Keys that are held go on sounding while you edit. Linux ALSA raw MIDI is implemented; WinMM and CoreMIDI are written and type-checked only (`yamaar-midi-io`).
* **MIDI recording:** an armed track records what its own input choice lets through; `yamaar-engine/src/midi_recorder.rs`, `yamaar-app/src/midi_recording.rs`; overdub or replace (Record menu); controllers and pitch bend are stored.
* **MIDI output:** live notes of an armed MIDI track can go to a chosen output (`midi_out.rs`); the Linux write was never run against a real port.
* **Computer keyboard as MIDI keyboard:** notes reach the engine while a stream is running and a MIDI track is armed or a Beat Station channel is selected ([BEAT-STATION.md](BEAT-STATION.md)).
* **MIDI learn:** right-click a knob or fader, *MIDI learn: move a knob of your controller*, and turn one. It moves that control from now on, and is saved in the project. Esc cancels; *Forget this MIDI knob* takes it off. One movement is one undo step. With Automation Write on, it records automation. A learned knob does not reach the instruments any more. Notes, buttons, relative encoders and 14-bit controllers cannot be learned.
* **Hosted instruments** (VST3, LV2, Audio Units) receive notes, pitch bend, CC, pressure and program changes.

See [PIANO-ROLL.md](PIANO-ROLL.md) and [AUDIO-RECORDING.md](AUDIO-RECORDING.md).
