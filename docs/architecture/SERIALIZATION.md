# Project serialization, formats and migration

**Crates:** `yamaar-core` (the value tree), `yamaar-model` (typed model + `raw`), `yamaar-project` (JSON, migration, storage, recovery) · **Decisions:** ADR-0006 (v21), ADR-0008 (v22), ADR-0004, ADR-0013.

## File format

* A project is JSON text in a file with extension `.yamaarproject` (the fixtures in `fixtures/projects/` use it). The root has `"format": "YamAarStudioProject"` (`yamaar_model::project::FORMAT_TAG`) and an integer `"version"`.
* The JSON reader/writer is the crate's own (`crates/yamaar-project/src/json.rs`, nesting limited by `DEFAULT_MAX_DEPTH = 64`); values live in `yamaar_core::Value` / `Obj` (an **ordered** key/value list: `crates/yamaar-core/src/value.rs`).
* Entry points: `yamaar_project::read_project_str`, `read_project_bytes`, `write_project_string` (`crates/yamaar-project/src/lib.rs`).
* **Current written version: 22** (`yamaar_project::migrate::TARGET_VERSION`). **Highest version this build understands: 22** (`yamaar_model::project::MAX_KNOWN_VERSION`). A file with a higher version is **never written** by this build (`Project::is_newer_than_known`). Its edits stay in memory, but every write path refuses it: Save, the Save that follows a notes edit, Save As (the open project keeps its path), and any write to an existing file that already holds a newer-version project. The refusal is enforced in `yamaar_app::project_guard::check_write`, which `write_project_file` calls before any byte is written. Autosave writes recovery copies in the settings folder, never the project file, so it is not a project write. Nothing is overwritten and no `.bak` is created for a refused write.

## Round-trip fidelity (`raw`)

Every model object (`Project`, `Settings`, `Track`, `Clip`, `Effect`, `Asset`, rack entities...) keeps the ordered key/value list it was read from in a `raw` field. Writing starts from `raw` and touches only keys whose typed value really changed (`yamaar-model/src/raw.rs`, `Put`). Consequences you must preserve:

* unknown keys and key order survive load/save untouched;
* a key that only repeats a default is **not** written (so an undone edit returns the file byte for byte);
* when a project has an arrangement, the loaded `raw` object keeps the `assets`, `tracks` and `clips` keys in place but empty (the writer rewrites those lists from the model, so keeping a second copy only used memory);
* sections the model does not interpret (for example `audioClips` of version 1/2 files, plug-in state) stay in `raw`.

## Format versions that matter

| Version | What it added (constant or source) |
|---|---|
| 17 | Legacy lane data (`lane` keys, root `beatLabLanes`; `LANE_FORMAT_VERSION`) and stand-alone Mixer Inserts (`beatLabInserts`; `INSERT_FORMAT_VERSION`) |
| 18 | Insert channels with effects/sends (`beatLabInsertChannels`; `INSERT_CHANNEL_FORMAT_VERSION`) |
| 20 | Insert automation (`INSERT_AUTOMATION_FORMAT_VERSION`) |
| 21 | introduced by ADR-0006: canonical `Assignment` routing, typed ids, creation mode; the written version until v22 |
| 22 | typed Channel Rack (`yamaar_model::rack`: `Channel`, `Pattern`, `Row`, `Step`, `NoteSet`, `Output`), ADR-0008. **Current.** |

Optional keys added within version 22. A project that does not use the feature does not have the key; an older program keeps it and does not act on it:

| Key | Where | Decision |
|---|---|---|
| `arrangementMarkers` | root | ADR-0023 |
| `tempoChanges` | root | ADR-0026 |
| `takeGroups`; `takeGroup`, `joinIn`, `joinOut` | root; clip | ADR-0027 |
| `midiControls` | root | ADR-0028 |
| `automationTarget`, `automationPoints` with the clip type `automation` | clip | ADR-0025 |
| `instrument`, `sampleRoot`; `swing` | Channel Rack channel; pattern | ADR-0021 |

Versions 1 to 21 are **always readable** (permanent decision). The real fixtures cover versions 3 to 13; synthetic golden files cover 1, 2 and 14 to 20 (`crates/yamaar-project/tests/p2_migration.rs`).

## Migration (`crates/yamaar-project/src/migrate.rs`)

| Function | Behaviour |
|---|---|
| `needs_upgrade_confirmation(&Project)` | true when `version < TARGET_VERSION` |
| `plan(&Project) -> MigrationReport` | read-only preview (routing resolution, `lanes_now_always_applied`, `rack_issues`) |
| `migrate(&Project) -> (Project, MigrationReport)` | pure; validates; **refuses** routing cycles, duplicate track ids, duplicate/invalid rack ids and newer-than-known files; dangling references are *kept* and reported |
| `save_upgraded(path, &Project)` | the only place a legacy file is written as the new version: keeps `<file>.v<N>.bak` (never overwriting an older backup), migrates, writes, reads back and compares an `Inventory` of tracks, clips, assets, effects, sends, notes, inserts, lanes and rack content; any difference stops the save |

User-visible rule (implemented in `StudioShell::save_if_requested`): opening a legacy file never rewrites it; the first Save only explains, the **second** Save confirms the upgrade. Downgrade is not supported.

Note: the doc comments in `migrate.rs` were corrected to say v22 in Campaign 11.1 (comments only); ADR-0006 keeps its original wording and a "v22 supersedes" paragraph.

## Storage and recovery (`crates/yamaar-project/src/store.rs`, `recovery.rs`)

* `write_atomic(target, bytes)`: temp file, flush, rename. Directory fsync is done on Unix only; **Windows/macOS behaviour is UNVERIFIED**.
* `save_project` / `load_project(path, stamp)`: an unreadable main file is moved to `<path>.damaged-<stamp>` and `<path>.bak` is tried (`LoadNote::RecoveredFromBackup`).
* Recovery copies (auto-save) use the codec in `crates/yamaar-project/src/recovery.rs`: header `YAMAAR-RECOVERY 1`, project JSON, trailer with an FNV-1a 64-bit hash; two alternating slots per project (`newest_valid`). The application side is `crates/yamaar-app/src/autosave.rs`.

## Rules for changing the format

1. Do not change `TARGET_VERSION`, key names, or what a version means without an ADR and golden fixtures.
2. Never drop unknown keys. Never rewrite a legacy file silently.
3. New persisted data needs: model field + `raw` handling, migration/inventory coverage, a round-trip test (byte-stable), and a version decision.
4. Keep `MAX_KNOWN_VERSION` and `TARGET_VERSION` equal unless a deliberate newer-version policy (for example the never-written rule above) is documented.

## Tests

`crates/yamaar-project/tests/p2_migration.rs`, `p0_persistence_characterization.rs`, `crates/yamaar-tests/tests/project_fixtures.rs`, `data_safety_c10.rs`, `rack_caps_data_safety.rs`, `crates/yamaar-app/tests/p2_new_project_v21.rs` (the file name keeps the old version number), `crates/yamaar-gui-tests/tests/p2_upgrade_confirmation.rs`, `open_save_safety.rs`, `autosave_shell.rs`.
Run: `cargo test -p yamaar-project`.

## Debugging project load/migration errors

* "unreadable project": `YamAarError` text from `read_project_bytes`; check JSON depth and the `format` tag.
* A file that opens but looks different: compare `MigrationReport` (`plan`) fields `routing`, `rack_issues`, `lanes_now_always_applied`.
* Use `yamaar render file.yamaarproject out.wav` to see whether the engine accepts a file without the GUI.

See also [MIXER-ROUTING.md](MIXER-ROUTING.md), [../decisions/README.md](../decisions/README.md).
