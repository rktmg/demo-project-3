# ADR-0006 — Project format v21; v1–v20 stay readable

Status: Accepted. Date: 2026-12-09.

## Decision
- v21 is introduced when P1 needs `Assignment`, typed IDs, channels, patterns and creation mode in the file.
- Reader support for v1–v20 is permanent. Loading a ≤v20 file migrates in memory; **saving writes v21 only after an explicit user confirmation** and first writes a `.v20.bak` of the original beside the file (existing backup logic in `yamaar-project/src/store.rs` is reused).
- Compatibility with the original JUCE application is not a goal for v21. Unknown-key preservation (`raw`) is kept for forward tolerance.
- Newer-than-known files remain read-only/flagged (existing behaviour, `project.rs:8`).
## Consequences
Golden fixtures for every historic version; migration report type; downgrade is not supported and the UI says so before first v21 save.

## Final decisions O-5 and implementation status (2026-12-09) - IMPLEMENTED
**O-5 decided: new projects are v21 from their first save; legacy projects need confirmation.** `yamaar_project::migrate`: `migrate` (pure, validates, refuses cycles / duplicate ids / newer files, proves no loss with an `Inventory`), `save_upgraded` (keeps the original as `<file>.v<N>.bak`, never overwriting a backup; validates the text before it replaces anything; reads the file back and compares). Shell: the first Save of a legacy project only explains (version, backup name, lane/Unassigned notes) and writes nothing; the next Save confirms. The notes panel's automatic saves never upgrade. Autosave/recovery copies keep the project's own version. v21 content = v20 data + the semantics of ADR-0002..0004 (no new top-level keys were required). Tests: `p2_migration.rs` (36 real fixtures v3-v13 + synthetic v1, v2, v14-v20: only the version line changes, 5 save/load cycles byte-stable, idempotent), `p2_upgrade_confirmation.rs`, `p2_new_project_v21.rs`.

## v22 supersedes v21 as the written version (2026-12-09)
`TARGET_VERSION = 22` (see ADR-0008): the Channel Rack is typed. Everything above still holds: v1-v21 stay readable, a legacy file is only upgraded on an explicit second Save, and the original is kept as `<file>.v<N>.bak` (never overwritten). A v21 file now shows the same upgrade prompt and `.v21.bak`. New projects are v22. The reader still refuses files newer than v22 for writing.
