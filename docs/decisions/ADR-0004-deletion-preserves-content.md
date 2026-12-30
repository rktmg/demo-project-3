# ADR-0004 — Deleting a Track or Mixer Insert never silently destroys clips or assets

Status: Accepted. Date: 2026-12-09.

## Context
`delete_track` removes the track's clips with it (`yamaar-ui/src/app/tracks.rs:767-769`, "its clips go with it"), undoable through UI snapshots. Insert deletion has no explicit operation; effect on clips routed to a deleted strip was not traced (audit F/L13).

## Decision
`DeleteTrack` and `DeleteInsert` are commands that:
1. Keep every affected clip. Clips lose their playlist track (Studio) or channel binding and become explicit `Unassigned` (visible in the Studio Unassigned Content Area), with a status message listing counts.
2. Never delete a shared Asset or Pattern Source (reference counted; unreferenced assets are removed only by an explicit "clean up unused assets" command).
3. Remove only things that cannot be meaningful without the target: sends *into* a deleted Return, sidechain keys pointing at a deleted track, effects *owned by* the deleted channel — each listed in the command's result and **restored by Undo**.
4. A user may separately choose "Delete track and its clips" (explicit, confirmable, undoable).

## Consequences
New model state `Clip.track: Option<TrackId>`, `Assignment::Unassigned`. Tests: delete→undo→redo round-trips, save/load of the post-delete project, engine renders unassigned clips per rule in ADR-0001 (silent until assigned *or* routed to Master — see open item O-1).
## Open item O-1
Audible behaviour of Unassigned clips (muted vs. to Master). Proposed default: **to Master with no strip processing**, so material is never silently inaudible; to be confirmed in P1 design review.

## Final decision O-1 and implementation status (2026-12-09)
**O-1 decided: an Unassigned audio clip plays to the Master on a render-only unity strip with no processing** (`inserts::is_unassigned_audio`, `route_inserts`), so material is never silently inaudible. It stays so until the user assigns it.
Implemented: Studio "Delete track" keeps every clip of the track as Unassigned (`track_id = -1`, so a new track can never take its id), shows a status message with the count, and Undo/Redo restore the track with its clips (`delete_track_keeps_clips_unassigned`). Assets are kept while any clip uses them. A clip that vanishes with an UNDONE track creation (undone Duplicate track) is not kept (not user content). Sends into a deleted Return and sidechain keys to a deleted track are still removed and restored by Undo (T7).
NOT done: a visible "Unassigned Content Area" in Studio, an "assign" action, an explicit "Delete track and its clips" command, Insert deletion command. Until then an Unassigned clip is preserved, saved and audible but has no drawn row (it reappears on Undo). Pattern/MIDI clips without a track still have no instrument and stay silent (documented limitation).

## Clarification (2026-12-17): Beat Lab lane placements stay Unassigned

This clarifies the decision above and does not change it. The Beat Lab lane path follows the Unassigned model: a clip added, imported or dropped on a Playlist lane has `track_id = -1` (`alt_row` = none), is shown on the clicked lane, and creates no Studio track and no Mixer Insert. Its sound goes to the Master, as O-1 decided for every Unassigned audio clip.

JUCE's Beat Lab differs on purpose. Its lane clips are played through a usable Studio track of their type and refused when none exists. That routing is not adopted, and the project keeps the Unassigned model. Adopting JUCE's routing would need a new ADR that supersedes this one and ADR-0001 for lane placements. The divergence is recorded in [../user-guide/BEAT-LAB.md](../user-guide/BEAT-STATION.md) under Lanes.
