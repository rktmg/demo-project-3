# ADR-0030: Clips without a track: where they are and the ways back

Status: Accepted (owner's order of 2026-12-26). Builds on [ADR-0004](ADR-0004-deletion-preserves-content.md) (deleting a track keeps its clips) and [ADR-0018](ADR-0018-shared-studio-beat-lab-clips.md).

## Context
"Delete track" keeps the clips, but they were hard to find again: a list in the Browser, Studio Mode only, one clip at a time. A clip
without a lane of its own lost its Beat Lab lane with the track and was shown nowhere. Nothing said which track a clip came from.
The clips a frozen track holds back were lost with it (only Undo brought them back), and MIDI clips fell silent without a word.

## Decision
1. **They stay in the one clip list** (`Project::clips`, `track_id` -1). There is no second container and no hidden track behind them.
   `yamaar_model::unassigned` says which they are, what they need and whether they sound.
2. **Deleting a track** pins each clip to the lane it was shown on and writes one optional clip key, `unassignedFrom` = `{track, name}`, beside
   `keptUnassigned`. Both go as soon as the clip has a track. The format version stays 22; older versions keep the keys and ignore them.
3. **A frozen track gives its own clips back.** Of an audio track the render goes, because the clips take its place. Of a MIDI track the
   render stays as well, because the notes make no sound without the track.
4. **Two commands**: `AssignClips` (to a track that fits, moved together) and `AssignClipsToNewTrack` (a new track with the old one's name). All or
   nothing, one undo step each. Deleting them is the delete of every clip.
5. **One list in both modes, at their place in the song**: the strip under the tracks (ADR-0025), one row for each deleted track. It opens
   after a deletion that kept clips. Drag clips to a track, or right-click. In Beat Lab the clips are also on their lanes, with the
   same entries in their menu. The Browser's list stays.
6. **MIDI clips without a track are silent and the interface says so.** No hidden instrument plays them.

## Consequences
- Choosing another take of a group whose track was deleted keeps the clips where they are.
- A project saved before this change shows its clips under "No track".
- Assigning clips that need different kinds of tracks is refused; "Give every clip a new track" does it row by row.

## Guards
`crates/yamaar-model/src/unassigned.rs`, `crates/yamaar-edit/tests/typed_sparse.rs`, `crates/yamaar-gui-tests/tests/unassigned_strip_shell.rs`,
`crates/yamaar-gui-tests/tests/beat_lab_lanes_ui.rs`, `crates/yamaar-gui-tests/tests/unassigned_routing_shell.rs`.
