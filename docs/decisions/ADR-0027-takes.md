# ADR-0027: Takes, and choosing the best parts of them

Status: Accepted (owner's request of 2026-12-26)

## Context
Recording over audio cut the old clips away under the new one; only Undo brought them back. With the loop on, recording ran straight on past the end
of the loop.

## Decision
1. **Recording over audio makes takes.** The clips that were there and the new recording become takes of one group
   (`yamaar_model::takes`). The newest is chosen. The strip under the tracks (ADR-0025) opens with one row for each take.
2. **Choosing**: a drag over a part of a row chooses that part, a double-click the take for the whole group. The rows' menu
   renames and deletes a take, and forgets the ones not chosen (*Keep what is chosen, forget the other takes*).
3. **What is chosen stands on the track as ordinary clips** with the key `takeGroup`. Playback, export, the mixer and both modes need to
   know nothing about takes. Each choice rebuilds those clips, as one undo step.
4. **Where two takes meet** both sound for 5 ms on each side, at an even loudness. The fade belongs to that edge: a clip cut or trimmed
   there afterwards plays its new edge without it.
5. Moving the clips of a group together moves the group. A group with no clip left on the track is over.
6. **Loop recording** (*Loop recording: every round of the loop is a take*, at the end of the Record menu): each full round becomes a
   take. It is off at first, and does nothing while a MIDI track is armed.
7. The files of all takes stay in the project, also of those that are not chosen.

## Storage
Root key `takeGroups`, clip keys `takeGroup`, `joinIn` and `joinOut`. The format version stays 22. Older versions keep the keys and
play the chosen clips, without the short fades.

## Consequences
- Not done: takes for MIDI, moving a joint by dragging it, a longer fade of its own for one joint.
- The last few milliseconds of a round are missing in its take when the input is late; the crossfade of the next choice covers that
  only where two takes meet.
