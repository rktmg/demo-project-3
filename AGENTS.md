# YamAarStudio: instructions for coding agents

This is the entry point for Claude Code and other coding agents. Source code and executable tests outrank every document, including this one. If the source contradicts a statement here, trust the source and fix the document in the same change. Status words used everywhere: **IMPLEMENTED**, **PARTIALLY IMPLEMENTED**, **PLANNED**, **UNVERIFIED**.

## 1. Mandatory reading order

1. This file, completely.
2. [VISION.md](VISION.md): product intent and the boundary between implemented and planned.
3. [docs/architecture/OVERVIEW.md](docs/architecture/OVERVIEW.md), then [docs/architecture/PROJECT-MANAGER.md](docs/architecture/PROJECT-MANAGER.md) and [docs/architecture/CRATE-REFERENCE.md](docs/architecture/CRATE-REFERENCE.md).
4. [docs/status/IMPLEMENTATION-STATUS.md](docs/status/IMPLEMENTATION-STATUS.md) and [docs/status/KNOWN-LIMITATIONS.md](docs/status/KNOWN-LIMITATIONS.md).
5. The subsystem page for the area you touch (`docs/architecture/`), the matching ADRs in [docs/decisions/](docs/decisions/README.md), and the crate's source and tests.
6. [docs/README.md](docs/README.md) for the full map.

Do not assume an old report describes the current source. Evidence reports under `docs/testing/evidence/` describe one checkpoint in one environment.

## 2. Repository structure

```
Cargo.toml, Cargo.lock      workspace (24 crates, no third-party crate)
crates/                     all code (see section 3)
docs/                       documentation (docs/README.md is the index)
fixtures/projects/          real legacy project files (versions 3-13) used by migration tests
scripts/                    check_platform.*, verify_external.* (evidence collection), check_layout_lock.sh
tools/compare_captures.py   image comparison helper
themes/                     theme files for the user to import (Graphite Pro.yamtheme)
ui-spec/                    captures of the original (a record; ADR-0019) and its measured bounds, used by a GUI test
.github/workflows/          ci.yml, tests.yml, gui-runtime.yml
clippy.toml, deny.toml      lint and cargo-deny configuration
```

## 3. Crate responsibilities

Full table with sizes and dependencies: [docs/architecture/CRATE-REFERENCE.md](docs/architecture/CRATE-REFERENCE.md). In one line each: `core` values/ids/limits/log; `model` the Project and its rules; `edit` ProjectManager and commands; `project` JSON, migration, storage; `fxparams` effect parameter tables; `dsp` effects; `media` audio file formats; `midi` MIDI files; `engine` rendering, export, recording; `audio-io` devices, live callback, transport; `midi-io` MIDI devices; `window` native windows; `gfx` software renderer; `ui` toolkit and screens; `app` binaries and the shell joining everything; `plugin-host`, `plugin-sandbox`, `plugin-worker`, `shm`, `plugin-engine` plug-in hosting (VST3, LV2, Audio Units); `test-plugins`, `test-x11`, `tests`, `gui-tests` test-only.

## 4. Architecture ownership rules

1. Application code stays **Rust**. No C++, JUCE, TypeScript, JavaScript, Node. Do not add a third-party crate or system dependency without an explicit owner decision (and update `docs/legal/DEPENDENCIES.md`).
2. Respect crate boundaries: GUI crates (`window`, `gfx`, `ui`) never depend on `engine`, `audio-io` or `dsp`; audio crates never depend on the GUI; only `yamaar-app` knows both. `crates/yamaar-gui-tests/tests/architecture.rs` enforces this.
3. Keep project data, UI projection, renderer snapshots and runtime-only state separate. Do not create a second persistent project authority.
4. Studio tracks, Mixer Inserts, Channel Rack channels, patterns, clips and the stored legacy lane numbers are **different concepts**. Creating, deleting or renumbering one must not implicitly change another without source evidence and an owner decision. Do not replace Unassigned clips (`track_id = -1`) with hidden processing tracks (ADR-0001/0004).
5. Studio is the only workflow (ADR-0032); do not reintroduce a second workspace or mode switch. Patterns and the Channel Rack (Beat Station) are Studio features. Keep reading, preserving and writing the legacy lane data (`beatLabLanes`, clip `lane`) and keep its Mute / Solo audible until the user clears it.
6. Do not describe bounded things as unlimited: `MAX_INSERT` = 1,000,000,000, rack 64 channels (creation only) / 64 patterns. Do not introduce new fixed caps casually (ADR-0013).
7. Init/Creation Mode is read only by `default_template` (ADR-0009).
8. Unsafe code only in the existing platform modules, following each crate's `[lints]` policy.

## 5. ProjectManager and typed commands

`yamaar_edit::manager::ProjectManager` owns the authoritative `Project`. A user edit is a typed `ProjectCommand` applied with `apply` (or `apply_in_gesture` + `record_step` for gestures). View-authored edits go through `propose`, which derives typed commands and applies them all-or-nothing. Host changes use `edit_checked`, non-undoable maintenance uses `maintain`. **Never** mutate the project another way; `project_mut` is test support. Ownership is **PARTIALLY IMPLEMENTED**: the GUI still mirrors some state (ADR-0007, ADR-0012). Preserve the bridge and its tests until the migration is complete. Details: [docs/architecture/PROJECT-MANAGER.md](docs/architecture/PROJECT-MANAGER.md).

## 6. Undo/redo requirements

One user gesture is one undo step. A command touching several model parts is atomic and validated; a refused command leaves no partial edit, no history entry and no revision change. A new command needs its inverse, `derive` coverage and a test; an undone edit gives the project file back byte for byte where the model promises it. Undo history is bounded by memory, not by a count.

## 7. Audio-thread safety

In `LiveEngine::process` and everything it calls: no allocation, no blocking lock (`try_lock` only), no file or network I/O, no logging, no unbounded loop. Control arrives through lock-free rings/atomics; new renderers are built off-thread and swapped. Inspect the actual callback path before changing it. Keep live and offline rendering aligned and add parity tests for anything that changes sound. See [docs/architecture/AUDIO-ENGINE.md](docs/architecture/AUDIO-ENGINE.md).

## 8. Project compatibility

Versions 1 to 22 stay readable; the written version is 22 (`TARGET_VERSION`). Never drop unknown keys (`raw`), never rewrite a legacy file silently (confirmation Save + `.v<N>.bak`), never claim support for writing a newer version. A format change needs an ADR, migration, golden fixtures, backup behaviour and compatibility tests. See [docs/architecture/SERIALIZATION.md](docs/architecture/SERIALIZATION.md).

## 9. Testing requirements

Add or update tests at the right layer (model/edit, engine render, app integration, headless GUI, platform). **Never weaken, skip or delete a test or assertion to get a pass.** Run targeted tests first, then `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, then the workspace tests as the environment allows. Record exact commands and results; never say a check passed if it was skipped or unavailable. X11 tests need `xvfb-run -a`. Clean the temp directories tests leave in `/tmp`. See [docs/testing/TESTING-GUIDE.md](docs/testing/TESTING-GUIDE.md).

## 10. Debugging workflow

Reproduce headlessly first (`yamaar render`, `yamaar-gui --studio-screenshot`, a unit test). Use `YAMAAR_LOG=debug` outside real-time code. Read the symptom table in [docs/development/DEBUGGING.md](docs/development/DEBUGGING.md) and the subsystem "Debugging" section before changing code. Fix the cause, add a regression test, and keep the old failing behaviour reproducible in the test.

## 11. Documentation maintenance

Update the affected pages in the same change: architecture page, user guide, `docs/status/IMPLEMENTATION-STATUS.md`, `CHANGELOG.md`. Rules: describe only what the source does; mark anything not run on its platform or hardware as `UNVERIFIED`; do not invent symbols, commands or flags (check with `grep` or by running); use repository-relative paths; keep one source of truth per fact and link to it. Historical records (ADRs, evidence reports) are not rewritten; supersede them with a new record. Check links and referenced paths before finishing.

## 12. Backup and checkpoint procedures

Never delete or overwrite a user checkpoint or delivered archive. Before a destructive file operation or a large documentation/source rewrite, make a separate backup **outside** the repository and verify it (byte comparison or checksum). Keep delivered ZIPs and their SHA-256 files. A deliverable archive records its SHA-256 and the `unzip -t` result.

## 13. Prohibited Git operations

Do not commit, push, stage, unstage, reset, rebase, amend, stash-drop or rewrite history unless the user explicitly asks. Read-only commands (`git status`, `git diff`, `git log`) are fine. A ZIP existing is not a push. Do not choose a project licence and do not create a `LICENSE` file without an explicit decision.

## 14. Final reporting format

End each task with: what changed (files, grouped as source / tests / documentation); the exact commands run with their exit status and the environment; what was **not** run or not verifiable here (Windows, macOS, hardware, third-party plug-ins, full test suite); known risks; the SHA-256 and integrity check of any archive delivered; and an explicit statement of whether application source was modified. Never claim "production ready", full-suite success or platform verification without logs.

## Useful commands

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                       # xvfb-run -a on Linux
cargo build --release -p yamaar-app          # all application binaries
cargo build --release -p yamaar-app --bin yamaar-gui
cargo check -p yamaar-window -p yamaar-audio-io -p yamaar-midi-io --features check-foreign-backends
```
(`--offline` is harmless because there are no third-party crates.) Platform evidence scripts: `scripts/check_platform.sh|ps1`, `scripts/verify_external.sh|ps1`.
