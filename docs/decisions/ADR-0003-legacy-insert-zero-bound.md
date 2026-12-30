# ADR-0003 — Legacy `insert_index = 0` migrates to `Bound(own track channel)`

Status: Accepted. Date: 2026-12-09.

## Context
`Clip.insert_index == 0` means "the clip's own track strip" (`clip.rs:193-195`), a real routing. Writer emits the key only when `> 0` (`clip.rs:~292`).

## Decision
During v20→v21 migration every clip with `insert_index == 0` becomes `Assignment::Bound(channel_of(clip.track))`, where the track's own Mixer Channel is created (stable ID) if it does not exist. `insert_index > 0` becomes `Bound(channel for Insert N)`: the track strip carrying `Track.insert_number == N`, else the stand-alone Insert record N, else a new Insert channel created and reported by the migration report. **No legacy value is ever migrated to `Unassigned`.** Unassigned exists only from explicit v21 operations.

## Consequences
- Migration is deterministic, idempotent and reports every created channel.
- A clip whose track is missing (damaged file) is reported by validation and kept (not dropped) as Unassigned **only if** the clip's `track_id` is invalid *and* the user is shown the repair report — this is the single exception, made explicit and tested (`migration_damaged_clip_is_reported_not_dropped`).
- Golden test: every project in `fixtures/` migrates and renders sample-identical to the v20 render (same engine output before/after).

## Implementation status (2026-12-09) - IMPLEMENTED as a pure resolution + one defect fix
* `yamaar_model::routing::resolve_assignments` is the ADR-0003 rule (insert 0 -> `Bound(TrackStrip(own))`; N -> strip / stand-alone record / implied channel; invalid track -> reported `Unassigned`). It never mutates, is idempotent, and reports everything (`RoutingReport`). The stored form is unchanged (`Clip::insert_index`), so v20 and v21 files stay byte-compatible in the clip data.
* P1.7 defect fixed: a shared Insert's strip is freed only when its LAST user leaves (`inserts::strip_still_used` counts every clip, `free_own_strip` frees the carrier wherever it is). T0 was inverted to `shared_insert_keeps_strip`.
* NOT done: persisted `Channel` entities with their own ids (the strip is still a track / Insert record). See IMPLEMENTATION_STATUS.md.
