# Traceability verification report

Date: 2026-12-10. Scope: [SOURCE-TRACEABILITY.md](SOURCE-TRACEABILITY.md) and every symbol reference in the documents it covers, checked against all 24 crates. Documentation only: no `.rs`, `Cargo.*`, test, dependency or build file was touched (see the end of this report).

## Method

A definition index was built from every `.rs` file of the 24 crates (source, tests and examples): functions, methods (with the enclosing `impl` type or trait), structs, enums, enum variants, struct fields, traits, constants, statics, type aliases, modules and macros, with module paths. Imports, comments and plain text matches were not accepted as definitions. Each documented reference was resolved against that index; qualified references (`Type::method`, `module::item`, `yamaar_crate::path::Item`) had to match owner, module and crate. As an independent second check, all 482 resolved definition lines were re-read from the source files and had to contain the symbol name (0 mismatches), and a sample of 40 qualified references was re-checked by searching for the enclosing `impl`/`enum`/`trait`.

## Result

524 references on 40 documents: 420 verified with one definition, 23 verified but defined in a different crate than the same line names (mostly a line that names a test crate next to the real definition), 42 verified as string literals (environment variables, format tags), 6 verified as test/example files, 21 confirmed as not source symbols, **12 existing but with several definitions (location UNVERIFIED)**, **0 unresolved**.

## Corrected references (first version of SOURCE-TRACEABILITY.md was wrong)

The first version resolved names by first match anywhere in the tree. Of its definition rows, 28 pointed at the wrong place. Corrected (old to new location):

| Reference | Old (wrong) | New (verified) | Rows |
|---|---|---|---:|
| `EngineBridge::poll` | `yamaar-window/src/x11.rs:20` | `yamaar-app/src/project_view/engine.rs:515` | 1 |
| `EngineBridge::take_error` | `yamaar-audio-io/src/coreaudio.rs:200` | `yamaar-app/src/project_view/engine.rs:477` | 1 |
| `FileFormat::ALL` | `yamaar-ui/src/glyphs.rs:88` | `yamaar-engine/src/export.rs:54` | 2 |
| `LiveEngine::process` | `yamaar-tests/tests/audio_live.rs:518` | `yamaar-audio-io/src/live.rs:423` | 3 |
| `Project::inserts` | `yamaar-ui/src/app/browser_ui.rs:13` | `yamaar-model/src/project.rs:272` | 1 |
| `ProjectManager::apply` | `yamaar-edit/src/manager.rs:454` | `yamaar-edit/src/manager.rs:818` | 2 |
| `ProjectManager::new` | `yamaar-media/src/vorbis.rs:98` | `yamaar-edit/src/manager.rs:529` | 1 |
| `ProjectManager::project` | `yamaar-ui/src/mixer_graph.rs:221` | `yamaar-edit/src/manager.rs:569` | 1 |
| `ProjectManager::undo` | `yamaar-ui/src/notes.rs:157` | `yamaar-edit/src/manager.rs:834` | 1 |
| `Rack::read` | `yamaar-media/src/alac.rs:77` | `yamaar-model/src/rack.rs:335` | 1 |
| `au::write` | `yamaar-media/src/flac.rs:283` | `yamaar-media/src/au.rs:49` | 2 |
| `caf::write` | `yamaar-media/src/flac.rs:283` | `yamaar-media/src/caf.rs:119` | 2 |
| `patterns::MAX_PATTERNS` | `yamaar-ui/src/rack.rs:8` | `yamaar-model/src/patterns.rs:12` | 2 |
| `rack::MAX_CHANNELS` | `yamaar-ui/src/rack.rs:7` (now `= yamaar_model::rack::MAX_CHANNELS`, 64) | `yamaar-model/src/rack.rs:21` | 2 |
| `recorder::session` | `yamaar-tests/tests/audio_live.rs:57` | `yamaar-engine/src/recorder/mod.rs:17` | 1 |
| `set_active` | `yamaar-ui/src/dock.rs:338` | `yamaar-ui/src/i18n.rs:158` | 1 |
| `take_error` | `yamaar-audio-io/src/coreaudio.rs:200` | `yamaar-app/src/project_view/engine.rs:477` | 1 |
| `yamaar_dsp::params` | `yamaar-plugin-host/src/vst3/mod.rs:16` | `yamaar-dsp/src/lib.rs:14` | 1 |
| `yamaar_model::rack` | `yamaar-ui/src/rack.rs:358` | `yamaar-model/src/lib.rs:19` | 2 |

Known cases from the request: `Rack::read` is `yamaar-model/src/rack.rs:335` (an `impl Rack` function; the old page pointed into `yamaar-media`), `caf::write` is `yamaar-media/src/caf.rs:119`, `au::write` is `yamaar-media/src/au.rs:49` (the old page pointed both at `flac.rs`), `LiveEngine::process` is `yamaar-audio-io/src/live.rs:423` (the old page pointed at a test). `Rack::read` converts from `Project.raw["rack"]`, `caf::write`/`au::write` are the writers named in the documents, as read from the source.

## Corrections made in the documents

| Document | Fix |
|---|---|
| `architecture/GUI-ARCHITECTURE.md` | `ProjectBridge` is defined in `yamaar-ui/src/app.rs`, not in `yamaar-app/src/project_view/`; the shell only installs it (`gui/studio_shell.rs`). `EngineBridge` is in `project_view/engine.rs`. |
| `architecture/CRATE-REFERENCE.md` | "Own tests" column now counts the `.rs` files under each crate's `tests/` directory recursively (several crates were off by one; `yamaar-gui-tests` 123 to 124). Dependency columns and line counts were re-checked against all 24 `Cargo.toml` files and `src/` trees: no change. |
| `architecture/MIXER-ROUTING.md` | the delete commands are `ProjectCommand` variants in `yamaar-edit/src/manager.rs`; `delete.rs` in `yamaar-model` holds the functions they call. |
| `architecture/PROJECT-MANAGER.md` | `depth`, `can_undo`, `typed_count`, `derived_count` named as `ProjectManager` methods (the bare names also exist on `History`, `UndoStack` and `StudioApp`). |
| `architecture/NEBULA-SYNTH.md` | `MAX_VOICES` qualified: `yamaar_engine::nebula::MAX_VOICES`; `yamaar-audio-io/src/live_notes.rs` has a separate constant of the same name. |
| `status/KNOWN-LIMITATIONS.md` | `rack::MAX_CHANNELS` and `patterns::MAX_PATTERNS` qualified as `yamaar_model::...` (a second `MAX_CHANNELS`/`MAX_PATTERNS` pair exists in `yamaar-ui/src/rack.rs`). |
| `development/ADDING-FEATURES.md` | `VERSION` names the two real constants: `yamaar_plugin_sandbox::protocol::VERSION` and `yamaar_shm::link::VERSION`; test path made explicit. |
| `user-guide/EFFECTS.md` | `tuneeditor.rs` is in `yamaar-ui/src/`, not `yamaar-dsp`. |
| `development/DEBUGGING.md`, `architecture/SERIALIZATION.md` | file names given with their crate path (`yamaar-audio-io/src/pump.rs`, `yamaar-project/src/recovery.rs`). |
| `testing/evidence/campaign-11-1/FAILURE_ROOT_CAUSE_REPORT.md` | the two editor tests are defined in `yamaar-plugin-engine/tests/editor.rs`, not `yamaar-plugin-host`; added a note that the quoted line numbers belong to the failing run. |
| `status/DOCUMENTATION-AUDIT.md` | the `yamaar-gfx` "full redraw" row no longer claims a source comment (none exists); `pianoroll.rs` header quote shortened to what is there. |

Also re-checked and found correct: the workspace dependency column and line counts of CRATE-REFERENCE, the binary names (`yamaar`, `yamaar-gui`, `yamaar-plugin-scan`, `yamaar-plugin-run`, `yamaar-plugin-worker`) against the `[[bin]]` tables, 227 exact crate-qualified source paths (all exist), and every crate name used in the documents (the three strings `yamaar-plugin-`, `yamaar-worker-tests-`, `yamaar-app-pm-tests-` are temporary-directory prefixes used by tests, not crates).

## Unresolved or not determinable (UNVERIFIED)

The following references exist in the source, but the document does not say which definition is meant. No candidate was guessed; they are marked "EXISTS, location UNVERIFIED" in SOURCE-TRACEABILITY.md.

| Where | Reference | Candidate definitions |
|---|---|---|
| `docs/architecture/GUI-ARCHITECTURE.md:9` | `scale_factor` | `yamaar-window/src/cocoa.rs:709`; `yamaar-window/src/win32.rs:814`; `yamaar-window/src/x11.rs:721` |
| `docs/architecture/GUI-ARCHITECTURE.md:9` | `poll_events` | `yamaar-window/src/cocoa.rs:712`; `yamaar-window/src/win32.rs:818`; `yamaar-window/src/x11.rs:724` |
| `docs/architecture/GUI-ARCHITECTURE.md:9` | `wait_events` | `yamaar-window/src/cocoa.rs:716`; `yamaar-window/src/win32.rs:830`; `yamaar-window/src/x11.rs:745` |
| `docs/architecture/MIXER-ROUTING.md:33` | `Step` | `yamaar-ui/src/rack.rs:37`; `yamaar-model/src/rack.rs:53`; `yamaar-engine/src/disk_stream.rs:199` |
| `docs/architecture/PLUGIN-HOST.md:24` | `Mapping` | `yamaar-shm/src/map_other.rs:9`; `yamaar-shm/src/map_unix.rs:92` |
| `docs/architecture/SERIALIZATION.md:48` | `load_project` | `yamaar-project/src/store.rs:70`; `yamaar-app/src/main.rs:132`; `yamaar-app/src/gui/studio_shell/project_io.rs:12` |
| `docs/development/ADDING-FEATURES.md:22` | `VERSION` | `yamaar-plugin-sandbox/src/protocol.rs:12`; `yamaar-shm/src/link.rs:16` |
| `docs/development/CODE-STYLE.md:30` | `Unsupported` | `yamaar-window/src/lib.rs:189`; `yamaar-core/src/error.rs:13` |
| `docs/development/PERFORMANCE.md:20` | `futex_wake` | `yamaar-shm/src/map_other.rs:48`; `yamaar-shm/src/map_unix.rs:403` |
| `docs/platforms/LINUX.md:8` | `dlopen` | `yamaar-midi-io/src/alsa_rawmidi.rs:16`; `yamaar-window/src/x11.rs:18`; `yamaar-test-plugins/src/editor.rs:13`; `yamaar-audio-io/src/alsa.rs:18` |

Not source symbols (confirmed, not counted as unresolved): `LICENSE` (file name; no such file exists by design (see docs/legal/LICENSE-DECISION.md)); `REALTIME_MEASUREMENTS` (name of a removed document; kept only in the documentation backup); `SKIPPED` (status word printed by the platform report example); `UNVERIFIED` (status word used by the documents); `allow` (rustc lint level, not a project item); `common_window` (AAC syntax-element name used in a source comment (yamaar-media/src/aac.rs); not a Rust item); `forbid` (rustc lint level, not a project item); `match_original` (test-name filter fragment (tests named `*matches_original*` / `*match_the_original*`)); `matches_original` (test-name filter fragment (tests named `*matches_original*`)); `try_lock` (std `Mutex::try_lock` (used in `yamaar-audio-io/src/live.rs`); not a project item); `vst3_pluginterfaces` (upstream SDK component name, not a symbol of this repository).

### Historical documents (not edited)

ADRs (`docs/decisions`, kept unchanged by design) and the Campaign 11.1 evidence reports were scanned the same way but are not part of SOURCE-TRACEABILITY.md: 218 references, 16 unresolved. The unresolved ones, all UNVERIFIED and left as written because they are dated records: ADR-0002 `beat_lab_active` and `Project::beat_lab_active` (no such item in the source now), ADR-0003 test name `migration_damaged_clip_is_reported_not_dropped` (no such test), ADR-0007 `ProjectManager::edit` (the method is `edit_checked`), ADR-0008 `ChannelId`/`PatternId` (exist; generated by the `typed_id!` macro in `yamaar-model/src/ids.rs`, which the index cannot see), ADR-0013 `try_reserve` (a `std` method), ADR-0014/0015 `memfd_create`, `vm_remap` (operating-system calls), and in the security closure report `is_frameless` (no such item; the window code has a `frameless` field in `yamaar-window/src/cocoa.rs`), `EEXIST`, `try_from`, `checked_mul`, `is_null` (OS constant and `std` methods).

## Limits of this check

* It proves existence and location of definitions, not that the sentences about them are true.
* Macro-generated items (such as the typed id structs) and items defined only inside function bodies are not indexed; none of the main documents refer to such an item that failed to resolve.
* Line numbers are valid for this source tree only.
* The index does not understand `#[cfg]`: platform-specific duplicates (for example `Mapping` in `map_unix.rs` and `map_other.rs`) appear as several candidates.
* No `cargo` command was run.
