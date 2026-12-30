# ADR-0012: The gesture boundary — the view proposes, the ProjectManager decides

Status: Accepted (Campaign 8); point 2 (the copies B and W) and the cost paragraph are changed by [ADR-0029](ADR-0029-one-project-copy-on-write.md). Supersedes the "mirrored" paragraphs of ADR-0010 for clip, note, track, asset, settings and Beat Lab edits.

## Context
Until Campaign 7 the Studio view edited its own copy of the project and a "mirror" copied the result into the manager. Two owners of one project; a stale view could overwrite newer manager state; history entries were unnamed.

## Decision
1. `ProjectManager` is the only owner of the project and the only history (`undo` / `redo`).
2. A gesture (drag, resize, note draw, paste, duplicate, freeze, ...) still draws into the view's working copy W, because direct manipulation needs a live preview. The view also keeps B, the copy of the manager's project it started from. W is never authoritative.
3. At the end of the frame `derive(B, W)` turns the difference into typed `ProjectCommand`s (`AddClips`, `RemoveClips`, `SetClips`, `SetClipMidi`, `AddTrack`, `RemoveTracks`, `SetTracks`, `SetTrackOrder`, `SetClipOrder`, `SetAssets`, `SetSettings`, `SetBeatLabData`, `SetRawKeys`, `SetProjectInfo`, plus the older typed track / rack commands).
4. `apply_derived` applies the list to the MANAGER's project with validation (`validate()` may not add a new kind of problem; note pitch 0..=127, velocity 0..=127 finite, positive length, clip geometry, Master not removable, permutations, unique asset ids). The list is atomic through an undo log: any refusal restores the project exactly; the view is reset from the manager and the user is told "That change was refused: ...".
5. One gesture = one undo step, named after the typed command (a batch of several is `Batch`).
6. Host-originated edits (recording, freeze, bounce, import) use `edit_checked` (one step, derived and proven total); `maintain` is for non-history housekeeping (notes text, plug-in state capture, version stamp).
7. `load` / `replace` bump an epoch; a view whose epoch is old is rebuilt from the manager, so a stale view cannot overwrite newer state.

## Consequences
- The legacy mirror is gone; `crates/yamaar-tests/tests/legacy_mirror_elimination.rs` guards the shape of `sync_to_model`.
- Cost: B and W are persistent copies; an idle frame on the 5000-clip / 100k-note benchmark project went from about 208 ms (per-frame clone) to about 40 ms (release, Linux).
- Remaining non-project-backed demo Studio (no project to own) keeps its own `Mix` undo stack.

## Current verified behaviour
`crates/yamaar-edit/tests/gesture.rs` (15, including a random-proposal fuzz), `crates/yamaar-gui-tests/tests/gesture_commands_shell.rs` (7) and the strengthened undo-policy tests assert typed names, one step, zero unnamed steps and exact undo / redo. Automated, Linux only.
