# ADR-0023: Arrangement markers, crossfades, and the real waveform in every clip

Status: Accepted (owner's request of 2026-12-25)

## Context
The arrangement drew an invented waveform, marked "(silent demo)", in every audio clip, also in real projects. Clips that overlap
both played in full. The song had no named places.

## Decision
1. **A clip shows the audio it plays**: the peaks of its file, through its edit (pieces, reverse, gain, tempo) and its fades. The host
   reads one file at a time on a thread (`studio_shell/clip_waves.rs`), 200 slices for each second. A clip whose file is gone says
   "(file missing)". Only the built-in demo, which has no audio, keeps the drawn waveform and the words "(silent demo)".
2. **A crossfade is two fades.** *Crossfade overlap* in the clip menu sets the fade-out of the clip that ends and the fade-in of
   the clip that begins to the length of the overlap, as one undo step. Places and lengths stay. The curve keeps the loudness of two
   different recordings (the squares of the gains add up to 1 within 0.1 dB). It is a command and not automatic, so that no project
   sounds different after an update, and layering clips on purpose stays possible.
3. **Arrangement markers** (`yamaar_model::markers`) are named beats. A marker also names the section up to the next one. They are on the
   ruler, the same in both modes. The ruler's right-click menu adds, renames, loops and deletes; a click goes there, a drag moves it.
4. Markers are stored in the optional root key `arrangementMarkers`: a list of `{id, beat, name}`. Older versions keep the key. A
   project without markers does not have it. The format version stays 22.
5. **The first edit of an audio clip starts at the edit.** The edit holds the part of the file the clip plays, so the clip's offset
   into the file becomes 0. It was kept, and skipped a second time: the right half of a split clip lost audio as soon as it was
   edited in any way.

## Consequences
- A fade is stored in seconds. After a tempo change a crossfade no longer matches the overlap; use the command again.
- `crates/yamaar-gui-tests/layout/labels.txt`: 13 recorded labels lost the words "(silent demo)". Nothing else in the record changed.
- Not done: moving or copying a whole section, colours of markers, a tempo or signature track.
