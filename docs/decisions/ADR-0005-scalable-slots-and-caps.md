# ADR-0005 — Hosted effect slots and other fixed caps must scale

Status: Accepted – design pending. Date: 2026-12-09.

## Context
Verified fixed caps in source: effect slots "3 per strip" (`PROGRESS.md` CP09h; strip UI in `yamaar-ui/src/mixer.rs`); rack `MAX_STEPS = 64`, `MAX_CHANNELS = 32`, `MAX_PATTERNS = 64` (`yamaar-ui/src/rack.rs:4-8`); `MAX_PARAMS = 512` (`hostparams.rs:14`); undo depth 60 (`app/history.rs:272`); menu limits `MAX_MENU_INSERTS = 30` (`lane_menu.rs:26`, UI only). `MAX_INSERT = 1_000_000_000` is a number *range* (`inserts.rs:15`), not a capacity.

## Decision
No arbitrary small fixed cap on effect slots, Inserts, patterns, rack channels or sends. Effect chains become `Vec`-backed ordered lists with stable slot IDs; limits derive from **measured resources** (CPU headroom, memory, plug-in process budget) and are reported, not hard-coded. UI uses scrolling/virtualised lists.

## Design constraints (to be detailed before implementation)
- Engine pre-allocates per chain on the control thread when a snapshot is built; the audio callback never allocates (`realtime_safety.rs`).
- Plug-in instance count budgeted per worker process; exceeding budget yields a visible warning and bypass, never a crash.
- Per-project soft limits live in settings, not constants; undo depth becomes memory-budgeted (bytes), not a count.
- Cap review list (P2): the constants above, each either removed or justified in a comment + ADR addendum.
## Unverified
Whether the effect-slot cap is enforced in model/engine or only in UI was not traced (audit L9).

## Final decision and implementation status (2026-12-09)
**O-3 decided: limits come from real resources, never a small fixed number.** Verified: Mixer Inserts have no count cap in the model or engine (`MAX_INSERT` is only the numeric id range, 1e9; the unused `limits::MAX_STRIPS = 128` is not referenced by any code). `the_number_of_mixer_inserts_is_not_capped_at_128` renders 300 sparse Inserts. NOT changed (out of scope, still original-app limits): `MAX_EFFECTS_PER_TRACK = 32`, `MAX_SENDS_PER_TRACK = 16`, `MAX_TRACKS = 512` (validation issue). Revisit with the effect-slot work.
