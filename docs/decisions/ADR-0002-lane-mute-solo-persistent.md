# ADR-0002 — Lane Mute/Solo is persistent Project state

Status: Accepted. Date: 2026-12-09.

## Context
Today `Project.beat_lab_active` (`project.rs:276-279`, runtime, not saved) decides whether lane Mute/Solo affect playback, so switching workspace can change what is heard. Test `crates/yamaar-gui-tests/tests/beat_lab_lanes_ui.rs:666` encodes that. Lane headers (mute/solo) are saved in `Project.beat_lab_lanes`.

## Decision
Lane Mute/Solo is canonical Project state. It applies identically in both workspaces. Switching Studio ↔ Beat Lab must not change the audible result, the saved project, or routing.

## Consequences
- Remove `beat_lab_active` from the persistent model; the engine reads lane mute/solo unconditionally from the engine snapshot.
- Studio must *display* lane mute/solo state (an indicator on affected clips/tracks) so audible results are explainable; design of that indicator is subject to the Studio design-identity rule.
- Migration: v≤20 files keep their lane records; their mute/solo become effective in Studio playback. This is a **behaviour change for existing projects** that have muted lanes and are played from Studio; it must be announced in the changelog and covered by a test (`mode_audible_parity`).
- Test at `beat_lab_lanes_ui.rs:666` is rewritten, not deleted.

## Implementation status (2026-12-09, P1.8) - IMPLEMENTED
Lane Mute / Solo are project state that applies in every workspace. `Project::beat_lab_active` was removed; its only other job (isolated renders ignore lanes) is now the runtime flag `Project::lanes_bypassed` (stems, freezes, pattern audition). The engine's pattern-clip rule (`rack.rs`) now always honours a Pattern track's Mute. Tests: `mode_audible_parity` (yamaar-tests), `a_muted_lane_silences_its_clip_in_every_workspace` (yamaar-app), `a_lane_mute_silences_its_clip_in_every_workspace_and_switching_never_changes_the_sound` (gui). Migration reports every legacy lane header with Mute/Solo ("now applies in Studio Mode too") because such a file sounds different than before.
