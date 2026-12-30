# Documentation rebuild audit

Date of rebuild: 2026-12-10. Scope: documentation only. No Rust source, test, manifest, script, fixture, asset or format file was changed (proof below).

## Backup of the old documentation

The old tree was backed up **outside** the repository before anything was removed: `doc-backup-20261210-133607/` next to the source tree, holding `docs-backup.tar` (SHA-256 `44db61f7d178f369bfaeb71ed3af76f41620fdcd30071ba7f5123dab2644aaa2`), `doc-inventory.txt` (345 files), `git-status.txt`, `git-head.txt` and `source-sha256-before.txt`. The backup was extracted and compared with the originals (345 files, 0 differences) before deletion.

## Old to new disposition

| Old location | Disposition | New location |
|---|---|---|
| `README.md`, `AGENTS.md`, `VISION.md` (root) | rewritten from source | same names |
| `PROGRESS.md` (root) | removed: a running diary mixing verified and unverified claims | [IMPLEMENTATION-STATUS](IMPLEMENTATION-STATUS.md), [../../CHANGELOG.md](../../CHANGELOG.md) |
| `docs/CHANGELOG.md` | moved unchanged to root with a new header | `CHANGELOG.md` |
| `docs/README.md` | rewritten | [../README.md](../README.md) |
| `docs/ARCHITECTURE.md`, `CODEBASE_GUIDE.md`, `PROJECT_STRUCTURE.md`, `MODULE_DEPENDENCY_MAP.md`, `APPLICATION_FLOW.md`, `GUI_RENDERING_FLOW.md` | rewritten from source | [../architecture/](../architecture/) (OVERVIEW, PROJECT-MANAGER, DATA-FLOW, GUI-ARCHITECTURE, CRATE-REFERENCE) |
| `docs/ERROR_HANDLING.md`, `DEBUGGING_GUIDE.md` | facts re-checked and folded | [../development/CODE-STYLE.md](../development/CODE-STYLE.md), [../development/DEBUGGING.md](../development/DEBUGGING.md) |
| `docs/CODEC_STATUS.md` | partly stale (CAF export claim); re-checked | [../architecture/MEDIA-CODECS.md](../architecture/MEDIA-CODECS.md) |
| `docs/NEBULA_SYNTH.md` | folded | [../architecture/NEBULA-SYNTH.md](../architecture/NEBULA-SYNTH.md) |
| `docs/PLUGIN_HOSTING_PLAN.md`, `PLUGIN_THIRD_PARTY_COMPAT.md`, `CP09F_DESIGN.md`, `PLATFORM_BACKENDS.md` | content that matches source folded; plans dropped | [../architecture/PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md), [../platforms/](../platforms/) |
| `docs/CI.md` | folded | [../development/CI.md](../development/CI.md) |
| `docs/CHECK_ON_MAC_AND_WINDOWS.md`, `MACBOOK_BUILD_TEST_INSTRUCTIONS.md`, `WINDOWS_BUILD_TEST_INSTRUCTIONS.md`, `PLATFORM_TESTING.md`, `CAMPAIGN_10/BUILD_AND_RUN.md` (wrong `--bin yamaar_gui`) | replaced | [../getting-started/BUILD.md](../getting-started/BUILD.md), [../platforms/](../platforms/), [../testing/EXTERNAL-VERIFICATION.md](../testing/EXTERNAL-VERIFICATION.md) |
| `docs/RELEASE_SIGNING_AND_INSTALLERS.md` | folded | [../development/RELEASE-PROCESS.md](../development/RELEASE-PROCESS.md) |
| `docs/REALTIME_MEASUREMENTS.md`, `PERFORMANCE_BENCHMARKS_roadmap.md`, `CAMPAIGN_10/PERFORMANCE_BENCHMARK_C10.md`, `CAMPAIGN_11/CALLBACK_BENCHMARK_COMPARISON.md` | facts folded; unrerun numbers marked historical | [../development/PERFORMANCE.md](../development/PERFORMANCE.md), [../testing/evidence/campaign-11-1/BENCHMARK_INVESTIGATION.md](../testing/evidence/campaign-11-1/BENCHMARK_INVESTIGATION.md) |
| `docs/TEST_REPORT.md`, `CAMPAIGN_11/TEST_RESULTS.md`, `LINUX_VALIDATION_REPORT_roadmap.md`, `MIGRATION_VERIFICATION_roadmap.md`, `PLATFORM_VALIDATION_roadmap.md`, `CAMPAIGN_11/PLATFORM_MATRIX.md`, `CAMPAIGN_10/PLATFORM_COMPATIBILITY.md` | superseded by the Campaign 11.1 records | [../testing/VERIFICATION.md](../testing/VERIFICATION.md), [../testing/TEST-MATRIX.md](../testing/TEST-MATRIX.md), [../platforms/](../platforms/) |
| `docs/CAMPAIGN_11_1/*` | kept as evidence (reports) | [../testing/evidence/campaign-11-1/](../testing/evidence/campaign-11-1/), [../testing/EXTERNAL-VERIFICATION.md](../testing/EXTERNAL-VERIFICATION.md), [../legal/](../legal/) |
| `docs/CAMPAIGN_10/SECURITY_FINDINGS.md`, `CAMPAIGN_11/SECURITY_REMEDIATION.md`, `SECURITY_UNSAFE_AUDIT_roadmap.md` | superseded by the closure report | [../testing/evidence/campaign-11-1/SECURITY_CLOSURE_REPORT.md](../testing/evidence/campaign-11-1/SECURITY_CLOSURE_REPORT.md) |
| `docs/APPROVED_DEPENDENCIES.md`, `REJECTED_DEPENDENCIES.md`, `CAMPAIGN_10/DEPENDENCY_LICENSE_AUDIT.md`, `CAMPAIGN_11/DEPENDENCY_LICENSE_REPORT.md`, `DEPENDENCY_LICENSE_AUDIT_roadmap.md`, `LICENSE_AUDIT_REPORT.md`, `THIRD_PARTY_NOTICES.md` | consolidated; notices and audit kept | [../legal/](../legal/) (`THIRD_PARTY_NOTICES.md` unchanged) |
| `docs/CURRENT_IMPLEMENTATION_STATUS.md`, `COMPLETE_CORE_DAW_PROGRESS.md`, `FULL_IMPLEMENTATION_REPORT.md`, `JUCE_*` (5 files), `UI_FIDELITY_GAP_REPORT.md`, `BEAT_LAB_G04_MATRIX.md` | removed: progress claims and parity audits not re-verifiable; replaced by a status table checked against source | [IMPLEMENTATION-STATUS](IMPLEMENTATION-STATUS.md), [ROADMAP](ROADMAP.md) |
| `docs/KNOWN_LIMITATIONS.md`, `CAMPAIGN_11_1/REMAINING_LIMITATIONS.md` | merged | [KNOWN-LIMITATIONS](KNOWN-LIMITATIONS.md) |
| `docs/BEAT_LAB_LANES.md`, `PIANO_ROLL_LANE_TRACEABILITY.md`, `SENDS_TRACEABILITY.md`, `APP_MENU_TRACEABILITY.md`, `SIDEBAR_*`, `SETTINGS_PANEL_TRACEABILITY.md`, `RENDER_EXPORT_TRACEABILITY.md`, `CAMPAIGN_11/BEAT_STATION_SCALABILITY.md`, `CAMPAIGN_11/HARDWARE_AND_PLUGIN_EVIDENCE.md`, `CAMPAIGN_11/EXTERNAL_VERIFICATION.md`, `DOCUMENTATION_AUDIT_11_1.md`, `DOCUMENTATION_UPDATE_MANIFEST.md` | feature traceability diaries; the checked facts were folded | [../user-guide/](../user-guide/), [../architecture/MIXER-ROUTING.md](../architecture/MIXER-ROUTING.md), this audit |
| `docs/LANGUAGES.md` | kept unchanged (a user-visible UI string points to it, `crates/yamaar-ui/src/settings/state.rs`) | [../LANGUAGES.md](../LANGUAGES.md) |
| `docs/adr/*` (16 files) | kept unchanged; index added with ADR-0015 | [../decisions/](../decisions/) |
| `docs/MASTER_ARCHITECTURE/*` (14 files) | not retained in the active tree (planning specification and campaign audits); binding content is in the ADRs | backup only |
| `docs/archive/*` (66 files, per-feature traceability and historical checkpoints) | not retained: historical diaries; replaced by [SOURCE-TRACEABILITY](SOURCE-TRACEABILITY.md) | backup only |
| `docs/evidence/*` (159 listed files) | raw per-checkpoint logs and screenshots-notes; not retained as documentation; Campaign 11.1 reports kept | backup only |
| `fixtures/projects/INDEX.txt`, `crates/yamaar-engine/tests/fixtures/warp/README.md`, `ui-spec/original-bounds.txt`, `scripts/*`, `tools/*` | not documentation; untouched | unchanged |

Anything not listed explicitly falls under the row for its folder; the complete old file list is `doc-inventory.txt` in the backup.

## Source comments that point to removed documents

No source was edited. These comments name documents that no longer exist; they remain as written and the replacement is given here (23 references in source, checked by `grep` over `crates/`):

| Source reference | Replacement |
|---|---|
| `docs/PLUGIN_HOSTING_PLAN.md` (`yamaar-plugin-host/src/lib.rs`) | [PLUGIN-HOST](../architecture/PLUGIN-HOST.md) |
| `docs/PLUGIN_THIRD_PARTY_COMPAT.md` (`plugin-host/tests/third_party.rs`) | [PLUGIN-HOST](../architecture/PLUGIN-HOST.md) |
| `docs/CP09F_DESIGN.md` (`yamaar-shm/src/lib.rs`) | [PLUGIN-HOST](../architecture/PLUGIN-HOST.md), ADR-0014/0015 |
| `docs/NEBULA_SYNTH.md` (`yamaar-engine/src/nebula.rs`) | [NEBULA-SYNTH](../architecture/NEBULA-SYNTH.md) |
| `docs/CODEC_STATUS.md` (`yamaar-media/tests/alac_read.rs`) | [MEDIA-CODECS](../architecture/MEDIA-CODECS.md) |
| `docs/KNOWN_LIMITATIONS.md`, `KNOWN_LIMITATIONS.md` (media, mixer, insert_mixer, insert_strips, write_track, beat_lab_lanes_ui) | [KNOWN-LIMITATIONS](KNOWN-LIMITATIONS.md) |
| `docs/PLATFORM_TESTING.md` (`cocoa.rs`, `win32.rs`) | [../platforms/](../platforms/), [../testing/EXTERNAL-VERIFICATION.md](../testing/EXTERNAL-VERIFICATION.md) |
| `docs/CHECK_ON_MAC_AND_WINDOWS.md` (`platform_report.rs`) | [../testing/EXTERNAL-VERIFICATION.md](../testing/EXTERNAL-VERIFICATION.md) |
| `docs/APP_MENU_TRACEABILITY.md`, `SIDEBAR_TRACEABILITY.md`, `SETTINGS_PANEL_TRACEABILITY.md`, `RENDER_EXPORT_TRACEABILITY.md`, `SIDEBAR_COMPLETION_REPORT.md` | [../user-guide/](../user-guide/) and [SOURCE-TRACEABILITY](SOURCE-TRACEABILITY.md) |
| `docs/BEAT_LAB_LANES.md`, `docs/CAMPAIGN_11/BEAT_STATION_SCALABILITY.md` | [../user-guide/BEAT-LAB.md](../user-guide/BEAT-STATION.md), [../architecture/MIXER-ROUTING.md](../architecture/MIXER-ROUTING.md), ADR-0005/0013 |
| `docs/MASTER_ARCHITECTURE/CAMPAIGN_7_AUDIT.md` (`yamaar-ui/src/app.rs`) | [../decisions/](../decisions/) |
| `docs/evidence/08av/HARDWARE.md` (`audio_midi_devices.rs`) | [../platforms/LINUX.md](../platforms/LINUX.md) (no hardware evidence exists) |
| `PROGRESS.md`, `docs/PROGRESS.md`, `docs/R2-UNDO-AND-FILE-SAFETY.md`, `CHANGES-BEATLAB-PAT-SONG.md`, `P0_CHARACTERIZATION_TESTS.md` | already missing before this rebuild; see [IMPLEMENTATION-STATUS](IMPLEMENTATION-STATUS.md), ADR-0007, ADR-0012 |
| `docs/LANGUAGES.md` | kept |

No test reads a document at run time (checked by searching the test sources for file reads of `docs/`).

## Stale statements in source comments (reported, not edited)

| File | Stale text | Actual |
|---|---|---|
| `crates/yamaar-app/src/lib.rs:5` | Studio Mode and Beat Lab screens "are NOT implemented" | both screens exist (`yamaar-ui`, `yamaar-app`) |
| `crates/yamaar-project/src/lib.rs:1` | reads "v1–v20" | `MAX_KNOWN_VERSION` is 22 |
| `crates/yamaar-model/src/project.rs:7` | "the original writes up to 20" | the build knows up to 22 |
| `crates/yamaar-midi/src/lib.rs:1` | devices, recording, count-in "NOT STARTED" | device I/O lives in `yamaar-midi-io`; recording exists (see [../user-guide/MIDI.md](../user-guide/MIDI.md)) |
| `crates/yamaar-plugin-engine/src/lib.rs:8` | live out-of-process audio "does not exist yet" | implemented (`remote.rs`, worker) |
| `crates/yamaar-edit/src/lib.rs:4` | "The GUI does not use it yet" | `ProjectManager` owns the project in the GUI |
| `crates/yamaar-ui/src/pianoroll.rs:4` header | "STATUS: static painter" | editing is implemented in `app/piano_edit.rs` |
| (older document, not a source comment) | "full redraw per frame" for `yamaar-gfx` | `crates/yamaar-gfx` has a `dirty.rs`; no such sentence exists in the crate source |
| old `docs/CAMPAIGN_10/BUILD_AND_RUN.md` | `--bin yamaar_gui` | the binary is `yamaar-gui` |
| old SECURITY_CLOSURE evidence | cites symbol `is_frameless` | not found in the crates; kept as a historical record |

## Verification performed for this rebuild

* A script checked every Markdown link (271 at the last full run), every backticked path (302) and every backticked identifier (417) against the staged tree. Links: 0 broken after this audit and the traceability page were added (see the final run in the delivery report). Paths still reported are the legitimate ones: build outputs under `target/`, the runtime `recovery/` directory, and evidence log folders cited by historical reports that are not in the tree. Identifiers still reported: the word `LICENSE` (intentional, no licence file exists), two test-file stems, and `is_frameless` (historical).
* Commands in the documents were checked against `Cargo.toml` files, `[[bin]]` names, `[features]`, the argument parser in `yamaar-gui`, `yamaar-app` and `yamaar-plugin-sandbox`, and `.github/workflows/*.yml`.
* Source file hashes were recomputed after the rebuild and compared with `source-sha256-before.txt`.

* The first version of [SOURCE-TRACEABILITY](SOURCE-TRACEABILITY.md) resolved names by first text match and contained wrong definitions; it was regenerated from a definition-level index of all 24 crates. See [TRACEABILITY-VERIFICATION](TRACEABILITY-VERIFICATION.md) for corrected, verified and unresolved references.

## Not verified

* **No `cargo build` or `cargo test` was run for this rebuild.** Test numbers in the documents are the earlier recorded results (2182 passed, 0 failed, 1 ignored on Linux) and are labelled as such. The source `#[test]` count (2184) is a text count, not a run.
* Windows, macOS, real audio hardware, real MIDI devices and third-party VST3 plug-ins were not tested; cross-check results are compile-only.
* The checker confirms existence of a path or identifier, not that the sentence describing it is true; those sentences were read against the source by hand, and statements carried forward from old documents without re-checking are labelled UNVERIFIED or "carried forward".
* Historical "CI succeeded" and "owner native build" statements have no logs and are treated as UNVERIFIED.
* No LICENSE file was created and no licence was chosen; see [../legal/LICENSE-DECISION.md](../legal/LICENSE-DECISION.md).
