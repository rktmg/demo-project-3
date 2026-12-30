# Piano roll (MIDI Editor)

Open it from **View > MIDI Editor** or the **MIDI Editor** tab of the lower zone. Status: **IMPLEMENTED** for note editing (headless-tested); some elements the original has are absent. The header comment of `crates/yamaar-ui/src/pianoroll.rs` still says "static painter ... no input"; that comment is older than `app/piano_edit.rs`, which implements the editing (see [../status/DOCUMENTATION-AUDIT.md](../status/DOCUMENTATION-AUDIT.md)).

## Tools and gestures (`crates/yamaar-ui/src/app/piano_edit.rs`)

* Tools: **Draw, Select, Erase, Slice, Chord** (keys **1 to 5**).
* Move, resize, marquee-select, delete, copy / cut / paste / duplicate, transpose, nudge, quantize, legato, grid menu.
* Properties row, key/scale snap, ghost notes, audition and horizontal scroll: `app/piano_extra.rs`. Context menus: `app/piano_menus.rs`.
* Controller lane: add, move and delete events (`app/piano_lane.rs`, `pianoroll_lane.rs`); recorded controllers (CC, pitch bend, pressure) are stored in the clip.
* Every edit changes the clip's real notes; each gesture is one undo step.

## Pattern notes

With a pattern clip selected, or when opened from a channel of the Beat Station, the Piano Roll edits the notes of that channel in the pattern; steps are edited in the Beat Station ([BEAT-STATION.md](BEAT-STATION.md)). Tests: `crates/yamaar-gui-tests/tests/studio_pattern_features.rs`, `pianoroll_lane_edit.rs`.
## Sound

Notes sound through the built-in synth voices (`yamaar-engine/src/legacy_synth.rs`; `nebula.rs` for the Nebula synth). Pitch bend and pressure do not reach every instrument (earlier note, not re-verified). Hosted instruments receive notes, pitch bend, CC and pressure when the plug-in maps them ([../architecture/PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md)).

Tests: `crates/yamaar-gui-tests/tests/` files with `piano` in the name; `crates/yamaar-tests/tests/midi_render.rs`.
