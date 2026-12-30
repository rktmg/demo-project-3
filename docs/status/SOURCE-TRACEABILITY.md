# Source-to-documentation traceability

Status of this page: generated and checked against the Rust source in this repository (all 24 crates under `crates/`). It was regenerated on 2026-12-10 after the first version was found to contain wrong definitions (for example it pointed `Rack::read` at `yamaar-media`, `caf::write` and `au::write` at `flac.rs`, and `LiveEngine::process` at a test file). See [TRACEABILITY-VERIFICATION.md](TRACEABILITY-VERIFICATION.md) for what was corrected.

## How the references were checked

* Every `.rs` file of the 24 crates (source, `tests/`, `examples/`) was parsed for **definitions**: `fn`, `struct`, `enum`, `trait`, `type`, `const`, `static`, `mod`, `macro_rules!`, enum variants and struct fields, each with its enclosing `impl` block, trait or enum, and its module path. Text matches, `use` imports and comments do not count as definitions.
* A documented reference such as `Rack::read` resolves only if a function `read` exists inside an `impl Rack` block; `caf::write` only if `write` is a function in module `caf`; `Type::Variant` only if the enum has that variant; `yamaar_x::path::Name` only if the definition is in crate `yamaar-x`.
* When a name has several definitions, the line of the document is used as a hint (a crate name, a file name or a module on the same line, or an owner type named on the line). If the hints still leave more than one candidate the reference is marked **EXISTS, location UNVERIFIED** and all candidates are listed; no candidate is guessed.
* Line numbers are those of the source tree this page ships with; they move when the source changes. The script that produced this page is not part of the repository.
* This proves that the referenced item exists where stated. It does not prove that the sentence around it is correct; those sentences were read against the source while writing.
* Not included: ADRs (`docs/decisions`, historical text kept unchanged), `docs/testing/evidence` (historical reports), `docs/legal/THIRD_PARTY_NOTICES.md`, `CHANGELOG.md`, and this audit family.

## Totals

524 references on 40 documents (480 distinct per document). VERIFIED: 420, VERIFIED (string literal): 42, VERIFIED (defined in another crate than the line names): 23, NOT A SOURCE SYMBOL: 21, EXISTS, location UNVERIFIED (several definitions): 12, VERIFIED (test/example file): 6.

Crate coverage of verified definitions (first definition of each reference): `yamaar-app` 19, `yamaar-audio-io` 34, `yamaar-core` 15, `yamaar-dsp` 1, `yamaar-edit` 154, `yamaar-engine` 43, `yamaar-gfx` 2, `yamaar-media` 4, `yamaar-model` 76, `yamaar-plugin-engine` 13, `yamaar-plugin-host` 1, `yamaar-plugin-sandbox` 3, `yamaar-project` 28, `yamaar-shm` 8, `yamaar-test-x11` 3, `yamaar-tests` 1, `yamaar-ui` 28, `yamaar-window` 10. Crates with no documented symbol reference in this set: `yamaar-fxparams`, `yamaar-gui-tests`, `yamaar-midi`, `yamaar-midi-io`, `yamaar-plugin-worker`, `yamaar-test-plugins`.


## AGENTS.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 41 | `MAX_INSERT` | VERIFIED | `yamaar-model/src/inserts.rs:15` const |
| 42 | `default_template` | VERIFIED | `yamaar-model/src/creation.rs:50` fn |
| 47 | `yamaar_edit::manager::ProjectManager` | VERIFIED | `yamaar-edit/src/manager.rs:494` struct |
| 47 | `Project` | VERIFIED (defined in another crate than the line names) | `yamaar-model/src/project.rs:259` struct |
| 47 | `ProjectCommand` | VERIFIED | `yamaar-edit/src/manager.rs:29` enum |
| 47 | `apply_in_gesture` | VERIFIED | `yamaar-edit/src/manager.rs:791` fn of `ProjectManager` |
| 47 | `record_step` | VERIFIED | `yamaar-edit/src/manager.rs:674` fn of `ProjectManager` |
| 47 | `edit_checked` | VERIFIED | `yamaar-edit/src/manager.rs:639` fn of `ProjectManager` |
| 47 | `project_mut` | VERIFIED | `yamaar-edit/src/manager.rs:782` fn of `ProjectManager` |
| 55 | `LiveEngine::process` | VERIFIED | `yamaar-audio-io/src/live.rs:423` fn of `LiveEngine` |
| 55 | `try_lock` | NOT A SOURCE SYMBOL | std `Mutex::try_lock` (used in `yamaar-audio-io/src/live.rs`); not a project item |
| 59 | `TARGET_VERSION` | VERIFIED | `yamaar-project/src/migrate.rs:24` const |
| 71 | `UNVERIFIED` | NOT A SOURCE SYMBOL | status word used by the documents |
| 79 | `LICENSE` | NOT A SOURCE SYMBOL | file name; no such file exists by design (see docs/legal/LICENSE-DECISION.md) |

## README.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 41 | `LICENSE` | NOT A SOURCE SYMBOL | file name; no such file exists by design (see docs/legal/LICENSE-DECISION.md) |

## docs/LANGUAGES.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 24 | `parse_pack` | VERIFIED | `yamaar-ui/src/i18n.rs:77` fn |
| 24 | `set_active` | VERIFIED | `yamaar-ui/src/i18n.rs:158` fn |
| 26 | `lcd::draw_text` | VERIFIED | `yamaar-ui/src/lcd.rs:31` fn |

## docs/architecture/AUDIO-ENGINE.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 9 | `Renderer` | VERIFIED | `yamaar-engine/src/offline.rs:337` struct |
| 9 | `RenderSettings` | VERIFIED | `yamaar-engine/src/offline.rs:34` struct |
| 9 | `RenderResult` | VERIFIED | `yamaar-engine/src/offline.rs:56` struct |
| 9 (+1) | `render_project` | VERIFIED | `yamaar-engine/src/offline.rs:577` fn |
| 9 | `render_project_with` | VERIFIED | `yamaar-engine/src/offline.rs:587` fn |
| 10 (+1) | `LiveEngine::process` | VERIFIED | `yamaar-audio-io/src/live.rs:423` fn of `LiveEngine` |
| 10 | `LiveControl` | VERIFIED | `yamaar-audio-io/src/live.rs:136` struct |
| 10 (+1) | `RendererSwap` | VERIFIED | `yamaar-audio-io/src/live.rs:60` struct |
| 10 | `LiveSession` | VERIFIED | `yamaar-audio-io/src/session.rs:8` struct |
| 10 | `TransportHandle` | VERIFIED | `yamaar-audio-io/src/transport.rs:249` struct |
| 10 | `TransportState` | VERIFIED | `yamaar-audio-io/src/transport.rs:9` enum |
| 10 | `Play` | VERIFIED | `yamaar-audio-io/src/transport.rs:17` variant of `Command` |
| 10 | `Pause` | VERIFIED | `yamaar-audio-io/src/transport.rs:18` variant of `Command` |
| 10 | `Stop` | VERIFIED | `yamaar-audio-io/src/transport.rs:19` variant of `Command` |
| 10 | `Seek` | VERIFIED | `yamaar-audio-io/src/transport.rs:21` variant of `Command` |
| 10 | `LoopStart` | VERIFIED | `yamaar-audio-io/src/transport.rs:22` variant of `Command` |
| 10 | `LoopEnd` | VERIFIED | `yamaar-audio-io/src/transport.rs:23` variant of `Command` |
| 10 | `LoopEnabled` | VERIFIED | `yamaar-audio-io/src/transport.rs:24` variant of `Command` |
| 10 | `FreeRun` | VERIFIED | `yamaar-audio-io/src/transport.rs:26` variant of `Command` |
| 11 | `AudioBackend` | VERIFIED | `yamaar-audio-io/src/device.rs:104` trait |
| 11 | `OutputStream` | VERIFIED | `yamaar-audio-io/src/device.rs:91` trait |
| 11 | `InputStream` | VERIFIED | `yamaar-audio-io/src/device.rs:77` trait |
| 11 | `AudioCallback` | VERIFIED | `yamaar-audio-io/src/device.rs:66` trait |
| 11 | `devices::Manager` | VERIFIED | `yamaar-audio-io/src/devices.rs:47` struct |
| 11 | `PumpStream` | VERIFIED | `yamaar-audio-io/src/pump.rs:37` struct |
| 11 | `CaptureStream` | VERIFIED | `yamaar-audio-io/src/capture.rs:36` struct |
| 13 | `HostedFx` | VERIFIED | `yamaar-engine/src/hosted.rs:105` trait |
| 13 | `PluginProvider` | VERIFIED | `yamaar-engine/src/hosted.rs:140` trait |
| 14 | `Curve` | VERIFIED | `yamaar-engine/src/automation.rs:32` struct |
| 14 | `Node` | VERIFIED | `yamaar-engine/src/automation.rs:25` struct |
| 14 | `Shape` | VERIFIED | `yamaar-engine/src/automation.rs:18` enum |
| 14 | `Param` | VERIFIED | `yamaar-engine/src/automation.rs:37` enum |
| 14 (+1) | `MixValues` | VERIFIED | `yamaar-engine/src/param_lane.rs:12` struct |
| 15 | `PdcPlan` | VERIFIED | `yamaar-engine/src/pdc.rs:55` struct |
| 15 | `DelayLine` | VERIFIED | `yamaar-engine/src/pdc.rs:15` struct |
| 16 | `RackPlan` | VERIFIED | `yamaar-engine/src/rack.rs:20` struct |
| 17 | `StreamingSources` | VERIFIED | `yamaar-engine/src/disk_stream.rs:839` struct |
| 17 | `StreamProducer` | VERIFIED | `yamaar-engine/src/disk_stream.rs:209` struct |
| 17 | `StreamConsumer` | VERIFIED | `yamaar-engine/src/disk_stream.rs:332` struct |
| 18 | `FileFormat` | VERIFIED | `yamaar-engine/src/export.rs:40` enum |
| 18 | `Aiff` | VERIFIED | `yamaar-engine/src/export.rs:42` variant of `FileFormat` |
| 18 | `Flac` | VERIFIED | `yamaar-engine/src/export.rs:43` variant of `FileFormat` |
| 18 | `ExportSettings` | VERIFIED | `yamaar-engine/src/export.rs:155` struct |
| 18 | `StemSettings` | VERIFIED | `yamaar-engine/src/export.rs:553` struct |
| 18 | `caf::write` | VERIFIED | `yamaar-media/src/caf.rs:119` fn |
| 18 | `au::write` | VERIFIED | `yamaar-media/src/au.rs:49` fn |
| 18 | `YAMAAR_FFMPEG` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-engine/src/export/lossy.rs:55 |
| 18 | `PATH` | VERIFIED (string literal) | environment variable name; string literal at crates/yamaar-engine/src/export/lossy.rs:54 |
| 18 | `FileFormat::ALL` | VERIFIED | `yamaar-engine/src/export.rs:54` const of `FileFormat` |
| 19 | `recorder::session` | VERIFIED | `yamaar-engine/src/recorder/mod.rs:17` mod |
| 26 | `try_lock` | NOT A SOURCE SYMBOL | std `Mutex::try_lock` (used in `yamaar-audio-io/src/live.rs`); not a project item |
| 26 | `yamaar_core::diag` | VERIFIED | `yamaar-core/src/lib.rs:6` mod |
| 35 | `RtStatus` | VERIFIED | `yamaar-audio-io/src/rt_priority.rs:17` enum |
| 35 | `YAMAAR_LOG` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-core/src/diag.rs:95 |
| 44 | `Handoff` | VERIFIED | `yamaar-audio-io/src/handoff.rs:17` struct |
| 51 | `EngineBridge::take_error` | VERIFIED (defined in another crate than the line names) | `yamaar-app/src/project_view/engine.rs:477` fn of `EngineBridge` |
| 55 | `Renderer` | VERIFIED (defined in another crate than the line names) | `yamaar-engine/src/offline.rs:337` struct |
| 55 | `yamaar_core::limits::CHUNK_FRAMES` | VERIFIED | `yamaar-core/src/limits.rs:5` const |
| 68 | `YAMAAR_RT_PRIORITY` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-tests/tests/audio_live.rs:578 |

## docs/architecture/CRATE-REFERENCE.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 7 | `Value` | VERIFIED | `yamaar-core/src/value.rs:5` enum |
| 7 | `YamAarError` | VERIFIED | `yamaar-core/src/error.rs:5` enum |
| 7 | `YAMAAR_LOG` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-core/src/diag.rs:95 |
| 8 | `Project` | VERIFIED | `yamaar-model/src/project.rs:259` struct |
| 9 | `ProjectManager` | VERIFIED | `yamaar-edit/src/manager.rs:494` struct |
| 9 (+1) | `ProjectCommand` | VERIFIED | `yamaar-edit/src/manager.rs:29` enum |
| 9 | `History` | VERIFIED | `yamaar-edit/src/lib.rs:104` struct |
| 16 | `LiveEngine` | VERIFIED | `yamaar-audio-io/src/live.rs:88` struct |

## docs/architecture/DATA-FLOW.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 9 | `yamaar_project::store::load_project` | VERIFIED | `yamaar-project/src/store.rs:70` fn |
| 10 | `yamaar_project::read_project_bytes` | VERIFIED | `yamaar-project/src/lib.rs:25` fn |
| 11 | `StudioShell::load_project` | VERIFIED | `yamaar-app/src/gui/studio_shell/project_io.rs:12` fn of `StudioShell` |
| 12 | `ProjectManager::new` | VERIFIED | `yamaar-edit/src/manager.rs:529` fn of `ProjectManager` |
| 14 | `EngineBridge::open_with` | VERIFIED | `yamaar-app/src/project_view/engine.rs:113` fn of `EngineBridge` |
| 17 | `yamaar_project::migrate::needs_upgrade_confirmation` | VERIFIED | `yamaar-project/src/migrate.rs:146` fn |
| 17 | `migrate::save_upgraded` | VERIFIED | `yamaar-project/src/migrate.rs:242` fn |
| 24 | `ProjectManager::apply` | VERIFIED (defined in another crate than the line names) | `yamaar-edit/src/manager.rs:818` fn of `ProjectManager` |
| 25 | `ProjectManager::propose` | VERIFIED | `yamaar-edit/src/manager/derive.rs:325` fn of `ProjectManager` |
| 26 | `Change::Committed` | VERIFIED | `yamaar-edit/src/manager.rs:488` variant of `Change` |
| 27 | `EngineBridge::request_update` | VERIFIED | `yamaar-app/src/project_view/engine.rs:266` fn of `EngineBridge` |
| 30 (+1) | `request_update` | VERIFIED | `yamaar-app/src/project_view/engine.rs:266` fn of `EngineBridge` |
| 32 | `yamaar_engine::MixValues` | VERIFIED | `yamaar-engine/src/param_lane.rs:12` struct |
| 33 | `BuildJob` | VERIFIED (defined in another crate than the line names) | `yamaar-app/src/project_view/engine.rs:48` struct |
| 33 | `yamaar_engine::Renderer` | VERIFIED | `yamaar-engine/src/offline.rs:337` struct |
| 33 | `EngineBridge::poll` | VERIFIED (defined in another crate than the line names) | `yamaar-app/src/project_view/engine.rs:515` fn of `EngineBridge` |
| 33 | `pump_build` | VERIFIED (defined in another crate than the line names) | `yamaar-app/src/project_view/engine.rs:309` fn of `EngineBridge` |
| 39 | `LiveEngine::process` | VERIFIED | `yamaar-audio-io/src/live.rs:423` fn of `LiveEngine` |
| 42 | `EngineBridge::take_peaks` | VERIFIED | `yamaar-app/src/project_view/engine.rs:482` fn of `EngineBridge` |
| 48 | `StudioShell::save_if_requested` | VERIFIED | `yamaar-app/src/gui/studio_shell/project_io.rs:206` fn of `StudioShell` |
| 49 | `ProjectManager::maintain` | VERIFIED | `yamaar-edit/src/manager.rs:658` fn of `ProjectManager` |
| 52 | `yamaar_project::migrate::save_upgraded` | VERIFIED | `yamaar-project/src/migrate.rs:242` fn |
| 53 | `yamaar_project::write_project_string` | VERIFIED | `yamaar-project/src/lib.rs:19` fn |
| 55 | `store::write_atomic` | VERIFIED | `yamaar-project/src/store.rs:20` fn |
| 62 | `yamaar_engine::recorder` | VERIFIED | `yamaar-engine/src/lib.rs:29` mod |
| 62 | `ProjectManager::edit_checked` | VERIFIED (defined in another crate than the line names) | `yamaar-edit/src/manager.rs:639` fn of `ProjectManager` |
| 62 | `yamaar_engine::midi_recorder` | VERIFIED | `yamaar-engine/src/lib.rs:22` mod |
| 68 | `CommandError` | VERIFIED | `yamaar-edit/src/manager.rs:350` enum |
| 68 | `ProjectManager::apply` | VERIFIED | `yamaar-edit/src/manager.rs:818` fn of `ProjectManager` |
| 68 | `Refused` | VERIFIED | `yamaar-edit/src/manager.rs:355` variant of `CommandError` |
| 69 | `view_epoch` | VERIFIED | `yamaar-ui/src/app.rs:170` field of `StudioApp` |
| 69 | `StudioApp` | VERIFIED | `yamaar-ui/src/app.rs:127` struct |
| 70 | `EngineBridge::build_pending` | VERIFIED | `yamaar-app/src/project_view/engine.rs:294` fn of `EngineBridge` |
| 70 | `take_error` | VERIFIED | `yamaar-app/src/project_view/engine.rs:477` fn of `EngineBridge` |
| 71 | `EngineBridge::take_plugin_rebuild` | VERIFIED | `yamaar-app/src/project_view/engine.rs:502` fn of `EngineBridge` |

## docs/architecture/GUI-ARCHITECTURE.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 9 | `Backend` | VERIFIED | `yamaar-window/src/lib.rs:297` trait |
| 9 | `scale_factor` | EXISTS, location UNVERIFIED (several definitions) | `yamaar-window/src/cocoa.rs:709` fn of `CocoaWindow`; `yamaar-window/src/win32.rs:814` fn of `Win32Window`; `yamaar-window/src/x11.rs:721` fn of `X11Window` |
| 9 | `poll_events` | EXISTS, location UNVERIFIED (several definitions) | `yamaar-window/src/cocoa.rs:712` fn of `CocoaWindow`; `yamaar-window/src/win32.rs:818` fn of `Win32Window`; `yamaar-window/src/x11.rs:724` fn of `X11Window` |
| 9 | `wait_events` | EXISTS, location UNVERIFIED (several definitions) | `yamaar-window/src/cocoa.rs:716` fn of `CocoaWindow`; `yamaar-window/src/win32.rs:830` fn of `Win32Window`; `yamaar-window/src/x11.rs:745` fn of `X11Window` |
| 9 | `events_live` | VERIFIED | `yamaar-window/src/cocoa.rs:730` fn of `CocoaWindow` |
| 9 | `WindowEvent` | VERIFIED | `yamaar-window/src/lib.rs:97` enum |
| 10 | `Canvas` | VERIFIED | `yamaar-gfx/src/canvas.rs:42` struct |
| 10 | `Pixmap` | VERIFIED | `yamaar-gfx/src/pixmap.rs:7` struct |
| 11 | `Widget` | VERIFIED | `yamaar-ui/src/widget.rs:160` trait |
| 11 | `WidgetEvent` | VERIFIED | `yamaar-ui/src/widget.rs:40` enum |
| 11 (+3) | `StudioApp` | VERIFIED | `yamaar-ui/src/app.rs:127` struct |
| 12 (+1) | `StudioShell` | VERIFIED | `yamaar-app/src/gui/studio_shell.rs:48` struct |
| 12 | `EngineBridge` | VERIFIED | `yamaar-app/src/project_view/engine.rs:12` struct |
| 12 | `yamaar_ui::app::ProjectBridge` | VERIFIED | `yamaar-ui/src/app.rs:120` struct |
| 12 | `from_project` | VERIFIED | `yamaar-ui/src/app.rs:122` field of `ProjectBridge` |
| 16 | `TransportRequest` | VERIFIED | `yamaar-ui/src/app.rs:253` enum |
| 16 | `plugin_requests` | VERIFIED | `yamaar-ui/src/app.rs:140` field of `StudioApp` |
| 16 | `project_requests` | VERIFIED | `yamaar-ui/src/app.rs:227` field of `StudioApp` |
| 34 | `StudioApp` | VERIFIED (defined in another crate than the line names) | `yamaar-ui/src/app.rs:127` struct |
| 34 | `YAMAAR_SCALE` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-window/src/lib.rs:424 |
| 40 | `studio::state` | VERIFIED | `yamaar-ui/src/studio.rs:31` mod |
| 40 | `studio::model` | VERIFIED | `yamaar-ui/src/studio.rs:30` mod |
| 40 | `shown` | VERIFIED | `yamaar-ui/src/app.rs` field of `StudioApp` (`history::Shown`) |
| 40 | `ProjectManager` | VERIFIED | `yamaar-edit/src/manager.rs:494` struct |
| 44 | `forbid` | NOT A SOURCE SYMBOL | rustc lint level, not a project item |

## docs/architecture/MEDIA-CODECS.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 21 | `caf::write` | VERIFIED (defined in another crate than the line names) | `yamaar-media/src/caf.rs:119` fn |
| 21 | `au::write` | VERIFIED (defined in another crate than the line names) | `yamaar-media/src/au.rs:49` fn |
| 21 | `YAMAAR_FFMPEG` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-engine/src/export/lossy.rs:55 |
| 21 | `FileFormat::ALL` | VERIFIED | `yamaar-engine/src/export.rs:54` const of `FileFormat` |
| 26 | `common_window` | NOT A SOURCE SYMBOL | AAC syntax-element name used in a source comment (yamaar-media/src/aac.rs); not a Rust item |

## docs/architecture/MIXER-ROUTING.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 9 | `Track` | VERIFIED | `yamaar-model/src/track.rs:93` struct |
| 9 | `parent_id` | VERIFIED | `yamaar-model/src/track.rs:98` field of `Track` |
| 9 | `TrackKind` | VERIFIED | `yamaar-model/src/track.rs:6` enum |
| 10 | `InsertNo` | VERIFIED | `yamaar-model/src/ids.rs:48` struct |
| 10 | `Project::inserts` | VERIFIED | `yamaar-model/src/project.rs:272` field of `Project` |
| 10 | `InsertRec` | VERIFIED | `yamaar-model/src/inserts.rs:238` struct |
| 10 | `Project::insert_channels` | VERIFIED | `yamaar-model/src/project.rs:275` field of `Project` |
| 11 | `Project::beat_lab_lanes` | VERIFIED | `yamaar-model/src/project.rs:270` field of `Project` |
| 11 | `LaneInfo` | VERIFIED | `yamaar-model/src/project.rs:197` struct |
| 11 | `Clip::beat_lab_lane` | VERIFIED | `yamaar-model/src/clip.rs:193` field of `Clip` |
| 11 | `Track::beat_lab_lane` | VERIFIED | `yamaar-model/src/track.rs:122` field of `Track` |
| 17 | `yamaar_model::inserts::MAX_INSERT` | VERIFIED | `yamaar-model/src/inserts.rs:15` const |
| 17 | `rack::MAX_CHANNELS` | VERIFIED | `yamaar-model/src/rack.rs:21` const (64, creation only) |
| 17 | `patterns::MAX_PATTERNS` | VERIFIED | `yamaar-model/src/patterns.rs:12` const |
| 19 | `Assignment` | VERIFIED | `yamaar-model/src/routing.rs:30` enum |
| 21 | `yamaar_model::routing::Assignment` | VERIFIED | `yamaar-model/src/routing.rs:30` enum |
| 21 | `Bound` | VERIFIED | `yamaar-model/src/routing.rs:31` variant of `Assignment` |
| 21 | `Unassigned` | VERIFIED | `yamaar-model/src/routing.rs:33` variant of `Assignment` |
| 21 | `resolve_assignments` | VERIFIED | `yamaar-model/src/routing.rs:103` fn |
| 21 | `validate_routing` | VERIFIED | `yamaar-model/src/routing.rs:114` fn |
| 21 (+1) | `RoutingReport` | VERIFIED | `yamaar-model/src/routing.rs:38` struct |
| 25 | `DeleteInsert` | VERIFIED | `yamaar-edit/src/manager.rs:47` variant of `ProjectCommand` |
| 25 | `DeleteTrack` | VERIFIED | `yamaar-edit/src/manager.rs:272` variant of `ProjectCommand` |
| 25 | `DeleteTrackAndClips` | VERIFIED | `yamaar-edit/src/manager.rs:268` variant of `ProjectCommand` |
| 25 | `ProjectCommand` | VERIFIED | `yamaar-edit/src/manager.rs:29` enum |
| 25 | `delete_insert` | VERIFIED | `yamaar-model/src/delete.rs:51` fn |
| 25 | `delete_track` | VERIFIED | `yamaar-model/src/delete.rs:194` fn |
| 25 | `delete_track_and_clips` | VERIFIED | `yamaar-model/src/delete.rs:229` fn |
| 25 | `delete_clip` | VERIFIED | `yamaar-model/src/delete.rs:161` fn |
| 29 | `lanes::clip_silenced_by_lane` | VERIFIED | `yamaar-model/src/lanes.rs:193` fn |
| 29 | `Project::lanes_bypassed` | VERIFIED | `yamaar-model/src/project.rs:279` field of `Project` |
| 33 | `yamaar_model::rack` | VERIFIED | `yamaar-model/src/lib.rs:19` mod |
| 33 | `Rack` | VERIFIED | `yamaar-model/src/rack.rs:98` struct |
| 33 | `Rack::read` | VERIFIED | `yamaar-model/src/rack.rs:335` fn of `Rack` |
| 33 | `Channel` | VERIFIED | `yamaar-model/src/rack.rs:38` struct |
| 33 | `Pattern` | VERIFIED | `yamaar-model/src/rack.rs:80` struct |
| 33 | `Step` | EXISTS, location UNVERIFIED (several definitions) | `yamaar-ui/src/rack.rs:37` type; `yamaar-model/src/rack.rs:53` struct; `yamaar-engine/src/disk_stream.rs:199` enum |
| 33 | `NoteSet` | VERIFIED | `yamaar-model/src/rack.rs:74` struct |
| 33 | `NoteRec` | VERIFIED | `yamaar-model/src/rack.rs:66` struct |
| 33 | `ChannelParams` | VERIFIED | `yamaar-model/src/rack.rs:771` struct |
| 33 | `RackPlan` | VERIFIED | `yamaar-engine/src/rack.rs:20` struct |
| 37 | `ProjectCommand::AddSend` | VERIFIED | `yamaar-edit/src/manager.rs:55` variant of `ProjectCommand` |
| 37 | `CommandError::Cycle` | VERIFIED | `yamaar-edit/src/manager.rs:357` variant of `CommandError` |
| 38 | `PdcPlan` | VERIFIED | `yamaar-engine/src/pdc.rs:55` struct |
| 39 | `ProjectCommand::SetSidechain` | VERIFIED (defined in another crate than the line names) | `yamaar-edit/src/manager.rs:164` variant of `ProjectCommand` |
| 48 | `yamaar_model::routing::resolve_assignments` | VERIFIED | `yamaar-model/src/routing.rs:103` fn |
| 53 | `default_template` | VERIFIED | `yamaar-model/src/creation.rs:50` fn |

## docs/architecture/NEBULA-SYNTH.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 3 (+1) | `NebulaTrack` | VERIFIED | `yamaar-engine/src/nebula.rs:794` struct |
| 7 | `PARAM_COUNT` | VERIFIED | `yamaar-engine/src/nebula.rs:20` const |
| 8 | `yamaar_engine::nebula::MAX_VOICES` | VERIFIED | `yamaar-engine/src/nebula.rs:21` const |
| 8 | `MAX_VOICES` | VERIFIED | `yamaar-audio-io/src/live_notes.rs:10` const |
| 12 | `render_live` | VERIFIED | `yamaar-engine/src/offline/live.rs:263` fn of `Renderer` |
| 21 | `nebula_synth_card_plays_the_track_notes` | VERIFIED | `yamaar-tests/tests/midi_render.rs:127` fn |

## docs/architecture/OVERVIEW.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 30 | `yamaar_edit::manager::ProjectManager` | VERIFIED | `yamaar-edit/src/manager.rs:494` struct |
| 30 (+1) | `Project` | VERIFIED (defined in another crate than the line names) | `yamaar-model/src/project.rs:259` struct |
| 30 | `ProjectCommand` | VERIFIED | `yamaar-edit/src/manager.rs:29` enum |
| 32 | `LiveEngine::process` | VERIFIED | `yamaar-audio-io/src/live.rs:423` fn of `LiveEngine` |

## docs/architecture/PLUGIN-HOST.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 14 | `YAMAAR_THIRD_PARTY_VST3` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-plugin-host/tests/third_party.rs:22 |
| 22 | `YPW1` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-plugin-sandbox/src/protocol.rs:3 |
| 22 | `VERSION` | VERIFIED | `yamaar-plugin-sandbox/src/protocol.rs:12` const |
| 22 | `MAX_PAYLOAD` | VERIFIED | `yamaar-plugin-sandbox/src/protocol.rs:15` const |
| 24 | `Mapping` | EXISTS, location UNVERIFIED (several definitions) | `yamaar-shm/src/map_other.rs:9` struct; `yamaar-shm/src/map_unix.rs:92` struct |
| 24 | `Protection` | VERIFIED | `yamaar-shm/src/map_unix.rs:45` enum |
| 24 | `shm_name` | VERIFIED | `yamaar-shm/src/map_unix.rs:55` fn |
| 24 | `SHM_PREFIX` | VERIFIED | `yamaar-shm/src/map_unix.rs:41` const |
| 24 | `YAS1` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-shm/src/link.rs:15 |
| 24 | `shm_open` | VERIFIED | `yamaar-shm/src/map_unix.rs:30` fn |
| 25 (+1) | `PluginRegistry` | VERIFIED | `yamaar-plugin-engine/src/registry.rs:99` struct |
| 25 | `PluginManager` | VERIFIED | `yamaar-plugin-engine/src/manager.rs:274` struct |
| 25 (+1) | `PluginProcessor` | VERIFIED | `yamaar-plugin-engine/src/processor.rs:21` trait |
| 25 | `Vst3Processor` | VERIFIED | `yamaar-plugin-engine/src/processor.rs:171` struct |
| 25 | `RemoteProcessor` | VERIFIED | `yamaar-plugin-engine/src/remote.rs:153` struct |
| 25 (+1) | `choose_backend` | VERIFIED | `yamaar-plugin-engine/src/lib.rs:48` fn |
| 25 | `Backend` | VERIFIED | `yamaar-plugin-engine/src/registry.rs:91` enum |
| 25 | `LiveProvider` | VERIFIED | `yamaar-plugin-engine/src/registry.rs:887` struct |
| 25 | `OfflineProvider` | VERIFIED | `yamaar-plugin-engine/src/registry.rs:921` struct |
| 30 (+1) | `YAMAAR_PLUGIN_WORKER` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-plugin-engine/tests/cli.rs:12 |
| 34 | `YAMAAR_CONFIG_DIR` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-plugin-engine/src/bin/yamaar-plugin-run.rs:39 |
| 35 | `ProjectCommand::AddHostedEffect` | VERIFIED (defined in another crate than the line names) | `yamaar-edit/src/manager.rs:84` variant of `ProjectCommand` |
| 36 | `HostedFx` | VERIFIED | `yamaar-engine/src/hosted.rs:105` trait |
| 38 | `PluginRegistry::capture_state` | VERIFIED | `yamaar-plugin-engine/src/registry.rs:760` fn of `PluginRegistry` |
| 38 | `ProjectManager::maintain` | VERIFIED | `yamaar-edit/src/manager.rs:658` fn of `ProjectManager` |
| 46 | `ComPtr` | VERIFIED | `yamaar-plugin-host/src/vst3/com.rs:10` struct |
| 69 | `DISPLAY` | VERIFIED (string literal) | environment variable name; string literal at crates/yamaar-window/src/x11.rs:377 |

## docs/architecture/PROJECT-MANAGER.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 7 | `ProjectManager` | VERIFIED (defined in another crate than the line names) | `yamaar-edit/src/manager.rs:494` struct |
| 7 | `yamaar_model::Project` | VERIFIED | `yamaar-model/src/project.rs:259` struct |
| 7 (+2) | `Project` | VERIFIED | `yamaar-model/src/project.rs:259` struct |
| 7 | `ProjectManager::project` | VERIFIED (defined in another crate than the line names) | `yamaar-edit/src/manager.rs:569` fn of `ProjectManager` |
| 10 (+1) | `Inverse` | VERIFIED | `yamaar-edit/src/manager.rs:400` enum |
| 10 | `Track` | VERIFIED | `yamaar-edit/src/manager.rs:401` variant of `Inverse` |
| 10 (+1) | `DeleteInsert` | VERIFIED | `yamaar-edit/src/manager.rs:47` variant of `ProjectCommand` |
| 10 | `Insert` | VERIFIED | `yamaar-edit/src/manager.rs:402` variant of `Inverse` |
| 10 (+1) | `DeleteClip` | VERIFIED | `yamaar-edit/src/manager.rs:51` variant of `ProjectCommand` |
| 10 | `Clip` | VERIFIED | `yamaar-edit/src/manager.rs:403` variant of `Inverse` |
| 10 (+1) | `Delta` | VERIFIED | `yamaar-edit/src/manager.rs:405` variant of `Inverse` |
| 10 (+1) | `ProjectManager::new` | VERIFIED | `yamaar-edit/src/manager.rs:529` fn of `ProjectManager` |
| 10 | `yamaar_core::capacity::history_budget_bytes` | VERIFIED | `yamaar-core/src/capacity.rs:93` fn |
| 10 | `with_budget` | VERIFIED | `yamaar-edit/src/manager.rs:534` fn of `ProjectManager` |
| 10 | `with_limit` | VERIFIED | `yamaar-edit/src/manager.rs:551` fn of `ProjectManager` |
| 11 | `ProjectManager::snapshot` | VERIFIED | `yamaar-edit/src/manager.rs:607` fn of `ProjectManager` |
| 12 | `take_events` | VERIFIED | `yamaar-edit/src/manager.rs:622` fn of `ProjectManager` |
| 18 (+1) | `ProjectCommand` | VERIFIED | `yamaar-edit/src/manager.rs:29` enum |
| 18 | `Track` | VERIFIED | `yamaar-edit/src/manager.rs:31` variant of `ProjectCommand` |
| 18 | `SetInsertSettings` | VERIFIED | `yamaar-edit/src/manager.rs:33` variant of `ProjectCommand` |
| 18 | `AssignClipInsert` | VERIFIED | `yamaar-edit/src/manager.rs:38` variant of `ProjectCommand` |
| 18 | `ClearClipInsert` | VERIFIED | `yamaar-edit/src/manager.rs:43` variant of `ProjectCommand` |
| 18 | `AddClips` | VERIFIED | `yamaar-edit/src/manager.rs:278` variant of `ProjectCommand` |
| 18 | `RemoveClips` | VERIFIED | `yamaar-edit/src/manager.rs:282` variant of `ProjectCommand` |
| 18 | `SetClips` | VERIFIED | `yamaar-edit/src/manager.rs:343` variant of `ProjectCommand` |
| 18 | `SetClipOrder` | VERIFIED | `yamaar-edit/src/manager.rs:327` variant of `ProjectCommand` |
| 18 | `SetClipMidi` | VERIFIED | `yamaar-edit/src/manager.rs:287` variant of `ProjectCommand` |
| 18 | `SetClipLane` | VERIFIED | `yamaar-edit/src/manager.rs:211` variant of `ProjectCommand` |
| 18 | `LinkedCopy` | VERIFIED | `yamaar-edit/src/manager.rs:70` variant of `ProjectCommand` |
| 18 | `MakeUnique` | VERIFIED | `yamaar-edit/src/manager.rs:78` variant of `ProjectCommand` |
| 18 | `AddSend` | VERIFIED | `yamaar-edit/src/manager.rs:55` variant of `ProjectCommand` |
| 18 | `RemoveSend` | VERIFIED | `yamaar-edit/src/manager.rs:60` variant of `ProjectCommand` |
| 18 | `SetTrackOutput` | VERIFIED | `yamaar-edit/src/manager.rs:65` variant of `ProjectCommand` |
| 18 | `SetTrackParent` | VERIFIED | `yamaar-edit/src/manager.rs:135` variant of `ProjectCommand` |
| 18 | `SetTrackMidiRouting` | VERIFIED | `yamaar-edit/src/manager.rs:106` variant of `ProjectCommand` |
| 18 | `SetTrackAudioInput` | VERIFIED | `yamaar-edit/src/manager.rs:115` variant of `ProjectCommand` |
| 18 | `AddEffect` | VERIFIED | `yamaar-edit/src/manager.rs:143` variant of `ProjectCommand` |
| 18 | `RemoveEffect` | VERIFIED | `yamaar-edit/src/manager.rs:148` variant of `ProjectCommand` |
| 18 | `MoveEffect` | VERIFIED | `yamaar-edit/src/manager.rs:152` variant of `ProjectCommand` |
| 18 | `SetEffect` | VERIFIED | `yamaar-edit/src/manager.rs:157` variant of `ProjectCommand` |
| 18 | `AddHostedEffect` | VERIFIED | `yamaar-edit/src/manager.rs:84` variant of `ProjectCommand` |
| 18 | `SetSidechain` | VERIFIED | `yamaar-edit/src/manager.rs:164` variant of `ProjectCommand` |
| 18 | `AddAutomationPoint` | VERIFIED | `yamaar-edit/src/manager.rs:170` variant of `ProjectCommand` |
| 18 | `MoveAutomationPoint` | VERIFIED | `yamaar-edit/src/manager.rs:174` variant of `ProjectCommand` |
| 18 | `DeleteAutomationPoint` | VERIFIED | `yamaar-edit/src/manager.rs:180` variant of `ProjectCommand` |
| 18 | `SetAutomationPointCurve` | VERIFIED | `yamaar-edit/src/manager.rs:184` variant of `ProjectCommand` |
| 18 | `SetAutomation` | VERIFIED | `yamaar-edit/src/manager.rs:189` variant of `ProjectCommand` |
| 18 | `SetLaneHeader` | VERIFIED | `yamaar-edit/src/manager.rs:196` variant of `ProjectCommand` |
| 18 | `MoveLane` | VERIFIED | `yamaar-edit/src/manager.rs:204` variant of `ProjectCommand` |
| 18 | `DeleteLane` | VERIFIED | `yamaar-edit/src/manager.rs:208` variant of `ProjectCommand` |
| 18 | `AddPattern` | VERIFIED | `yamaar-edit/src/manager.rs:217` variant of `ProjectCommand` |
| 18 | `DeletePattern` | VERIFIED | `yamaar-edit/src/manager.rs:218` variant of `ProjectCommand` |
| 18 | `RenamePattern` | VERIFIED | `yamaar-edit/src/manager.rs:221` variant of `ProjectCommand` |
| 18 | `SetPatternSteps` | VERIFIED | `yamaar-edit/src/manager.rs:225` variant of `ProjectCommand` |
| 18 | `SetStep` | VERIFIED | `yamaar-edit/src/manager.rs:230` variant of `ProjectCommand` |
| 18 | `SetNotes` | VERIFIED | `yamaar-edit/src/manager.rs:236` variant of `ProjectCommand` |
| 18 | `AddChannel` | VERIFIED | `yamaar-edit/src/manager.rs:241` variant of `ProjectCommand` |
| 18 | `DeleteChannel` | VERIFIED | `yamaar-edit/src/manager.rs:246` variant of `ProjectCommand` |
| 18 | `SetChannel` | VERIFIED | `yamaar-edit/src/manager.rs:249` variant of `ProjectCommand` |
| 18 | `SetChannelOutput` | VERIFIED | `yamaar-edit/src/manager.rs:253` variant of `ProjectCommand` |
| 18 | `SetRack` | VERIFIED | `yamaar-edit/src/manager.rs:258` variant of `ProjectCommand` |
| 18 | `AddTrack` | VERIFIED | `yamaar-edit/src/manager.rs:263` variant of `ProjectCommand` |
| 18 | `DeleteTrack` | VERIFIED | `yamaar-edit/src/manager.rs:272` variant of `ProjectCommand` |
| 18 | `DeleteTrackAndClips` | VERIFIED | `yamaar-edit/src/manager.rs:268` variant of `ProjectCommand` |
| 18 | `SetTracks` | VERIFIED | `yamaar-edit/src/manager.rs:295` variant of `ProjectCommand` |
| 18 | `RemoveTracks` | VERIFIED | `yamaar-edit/src/manager.rs:299` variant of `ProjectCommand` |
| 18 | `SetTrackOrder` | VERIFIED | `yamaar-edit/src/manager.rs:303` variant of `ProjectCommand` |
| 18 | `RenameTrack` | VERIFIED | `yamaar-edit/src/manager.rs:122` variant of `ProjectCommand` |
| 18 | `SetTrackColour` | VERIFIED | `yamaar-edit/src/manager.rs:127` variant of `ProjectCommand` |
| 18 | `SetTempo` | VERIFIED | `yamaar-edit/src/manager.rs:90` variant of `ProjectCommand` |
| 18 | `SetMetronome` | VERIFIED | `yamaar-edit/src/manager.rs:94` variant of `ProjectCommand` |
| 18 | `SetCountIn` | VERIFIED | `yamaar-edit/src/manager.rs:98` variant of `ProjectCommand` |
| 18 | `SetMidiReplace` | VERIFIED | `yamaar-edit/src/manager.rs:102` variant of `ProjectCommand` |
| 18 | `SetCreationMode` | VERIFIED | `yamaar-edit/src/manager.rs:131` variant of `ProjectCommand` |
| 18 | `SetGraphLayout` | VERIFIED | `yamaar-edit/src/manager.rs:140` variant of `ProjectCommand` |
| 18 | `SetAssets` | VERIFIED | `yamaar-edit/src/manager.rs:308` variant of `ProjectCommand` |
| 18 | `SetSettings` | VERIFIED | `yamaar-edit/src/manager.rs:312` variant of `ProjectCommand` |
| 18 | `SetBeatLabData` | VERIFIED | `yamaar-edit/src/manager.rs:316` variant of `ProjectCommand` |
| 18 | `SetRawKeys` | VERIFIED | `yamaar-edit/src/manager.rs:322` variant of `ProjectCommand` |
| 18 | `SetProjectInfo` | VERIFIED | `yamaar-edit/src/manager.rs:331` variant of `ProjectCommand` |
| 18 | `Batch` | VERIFIED | `yamaar-edit/src/manager.rs:74` variant of `ProjectCommand` |
| 18 | `Edit` | VERIFIED | `yamaar-edit/src/manager.rs:76` variant of `ProjectCommand` |
| 19 (+1) | `CommandError` | VERIFIED | `yamaar-edit/src/manager.rs:350` enum |
| 19 | `Edit` | VERIFIED | `yamaar-edit/src/manager.rs:351` variant of `CommandError` |
| 19 | `NoSuchClip` | VERIFIED | `yamaar-edit/src/manager.rs:352` variant of `CommandError` |
| 19 | `NoSuchTrack` | VERIFIED | `yamaar-edit/src/manager.rs:353` variant of `CommandError` |
| 19 (+2) | `Refused` | VERIFIED | `yamaar-edit/src/manager.rs:355` variant of `CommandError` |
| 20 | `EngineSnapshot` | VERIFIED | `yamaar-edit/src/manager.rs:388` struct |
| 21 | `ProjectManager::apply` | VERIFIED | `yamaar-edit/src/manager.rs:818` fn of `ProjectManager` |
| 22 | `ProjectManager::apply_in_gesture` | VERIFIED | `yamaar-edit/src/manager.rs:791` fn of `ProjectManager` |
| 23 | `ProjectManager::undo` | VERIFIED | `yamaar-edit/src/manager.rs:834` fn of `ProjectManager` |
| 24 | `ProjectManager::propose` | VERIFIED | `yamaar-edit/src/manager/derive.rs:325` fn of `ProjectManager` |
| 24 | `apply_derived` | VERIFIED | `yamaar-edit/src/manager/derive.rs:342` fn of `ProjectManager` |
| 25 (+2) | `derive_checked` | VERIFIED | `yamaar-edit/src/manager/derive.rs:303` fn |
| 26 | `History` | VERIFIED | `yamaar-edit/src/lib.rs:104` struct |
| 26 | `ProjectCommand::Track` | VERIFIED | `yamaar-edit/src/manager.rs:31` variant of `ProjectCommand` |
| 34 | `yamaar_ui::app::StudioApp` | VERIFIED | `yamaar-ui/src/app.rs:127` struct |
| 34 | `shown` | VERIFIED | `yamaar-ui/src/app.rs` field of `StudioApp` (`history::Shown`) |
| 42 (+1) | `apply_in_gesture` | VERIFIED | `yamaar-edit/src/manager.rs:791` fn of `ProjectManager` |
| 42 | `record_step` | VERIFIED | `yamaar-edit/src/manager.rs:674` fn of `ProjectManager` |
| 42 | `edit_checked` | VERIFIED | `yamaar-edit/src/manager.rs:639` fn of `ProjectManager` |
| 43 | `ProjectManager::project_mut` | VERIFIED | `yamaar-edit/src/manager.rs:782` fn of `ProjectManager` |
| 54 | `Cycle` | VERIFIED | `yamaar-edit/src/manager.rs:357` variant of `CommandError` |
| 55 | `ProjectManager::depth` | VERIFIED | `yamaar-edit/src/manager.rs:602` fn of `ProjectManager` |
| 55 | `ProjectManager::can_undo` | VERIFIED | `yamaar-edit/src/manager.rs:596` fn of `ProjectManager` |
| 55 | `ProjectManager::typed_count` | VERIFIED | `yamaar-edit/src/manager.rs:573` fn of `ProjectManager` |
| 55 | `ProjectManager::derived_count` | VERIFIED | `yamaar-edit/src/manager.rs:577` fn of `ProjectManager` |
| 56 | `typed_count` | VERIFIED | `yamaar-edit/src/manager.rs:573` fn of `ProjectManager` |
| 56 | `derived_count` | VERIFIED | `yamaar-edit/src/manager.rs:577` fn of `ProjectManager` |
| 56 | `unnamed_steps` | VERIFIED | `yamaar-edit/src/manager.rs:586` fn of `ProjectManager` |

## docs/architecture/SERIALIZATION.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 7 | `yamaar_model::project::FORMAT_TAG` | VERIFIED | `yamaar-model/src/project.rs:6` const |
| 8 | `yamaar_core::Value` | VERIFIED | `yamaar-core/src/value.rs:5` enum |
| 9 | `yamaar_project::read_project_str` | VERIFIED | `yamaar-project/src/lib.rs:13` fn |
| 9 (+1) | `read_project_bytes` | VERIFIED | `yamaar-project/src/lib.rs:25` fn |
| 9 | `write_project_string` | VERIFIED | `yamaar-project/src/lib.rs:19` fn |
| 10 | `yamaar_project::migrate::TARGET_VERSION` | VERIFIED | `yamaar-project/src/migrate.rs:24` const |
| 10 | `yamaar_model::project::MAX_KNOWN_VERSION` | VERIFIED | `yamaar-model/src/project.rs:8` const |
| 10 | `Project::is_newer_than_known` | VERIFIED | `yamaar-model/src/project.rs:540` fn of `Project` |
| 14 | `Project` | VERIFIED | `yamaar-model/src/project.rs:259` struct |
| 14 | `Settings` | VERIFIED | `yamaar-model/src/project.rs:15` struct |
| 14 | `Track` | VERIFIED | `yamaar-model/src/track.rs:93` struct |
| 14 | `Clip` | VERIFIED | `yamaar-model/src/clip.rs:173` struct |
| 14 | `Effect` | VERIFIED | `yamaar-model/src/effect.rs:48` struct |
| 14 | `Asset` | VERIFIED | `yamaar-model/src/project.rs:150` struct |
| 24 | `LANE_FORMAT_VERSION` | VERIFIED | `yamaar-model/src/project.rs:192` const |
| 24 | `INSERT_FORMAT_VERSION` | VERIFIED | `yamaar-model/src/inserts.rs:129` const |
| 25 | `INSERT_CHANNEL_FORMAT_VERSION` | VERIFIED | `yamaar-model/src/inserts.rs:131` const |
| 26 | `INSERT_AUTOMATION_FORMAT_VERSION` | VERIFIED | `yamaar-model/src/inserts.rs:133` const |
| 27 | `Assignment` | VERIFIED | `yamaar-model/src/routing.rs:30` enum |
| 28 | `yamaar_model::rack` | VERIFIED | `yamaar-model/src/lib.rs:19` mod |
| 28 | `Channel` | VERIFIED | `yamaar-model/src/rack.rs:38` struct |
| 28 | `Pattern` | VERIFIED | `yamaar-model/src/rack.rs:80` struct |
| 28 | `Step` | VERIFIED | `yamaar-model/src/rack.rs:53` struct |
| 28 | `NoteSet` | VERIFIED | `yamaar-model/src/rack.rs:74` struct |
| 28 | `Output` | VERIFIED | `yamaar-model/src/rack.rs:28` enum |
| 36 | `needs_upgrade_confirmation` | VERIFIED | `yamaar-project/src/migrate.rs:146` fn |
| 37 (+1) | `lanes_now_always_applied` | VERIFIED | `yamaar-project/src/migrate.rs:130` field of `MigrationReport` |
| 37 (+1) | `rack_issues` | VERIFIED | `yamaar-project/src/migrate.rs:127` field of `MigrationReport` |
| 38 | `migrate` | VERIFIED | `yamaar-project/src/migrate.rs:170` fn |
| 39 | `save_upgraded` | VERIFIED | `yamaar-project/src/migrate.rs:242` fn |
| 39 | `Inventory` | VERIFIED | `yamaar-project/src/migrate.rs:28` struct |
| 41 | `StudioShell::save_if_requested` | VERIFIED | `yamaar-app/src/gui/studio_shell/project_io.rs:206` fn of `StudioShell` |
| 47 | `write_atomic` | VERIFIED | `yamaar-project/src/store.rs:20` fn |
| 48 | `save_project` | VERIFIED | `yamaar-project/src/store.rs:49` fn |
| 48 | `load_project` | EXISTS, location UNVERIFIED (several definitions) | `yamaar-project/src/store.rs:70` fn; `yamaar-app/src/main.rs:132` fn; `yamaar-app/src/gui/studio_shell/project_io.rs:12` fn of `StudioShell` |
| 48 | `LoadNote::RecoveredFromBackup` | VERIFIED | `yamaar-project/src/store.rs:61` variant of `LoadNote` |
| 49 | `newest_valid` | VERIFIED | `yamaar-project/src/recovery.rs:113` fn |
| 53 (+1) | `TARGET_VERSION` | VERIFIED | `yamaar-project/src/migrate.rs:24` const |
| 56 | `MAX_KNOWN_VERSION` | VERIFIED | `yamaar-model/src/project.rs:8` const |
| 65 | `YamAarError` | VERIFIED | `yamaar-core/src/error.rs:5` enum |
| 66 | `MigrationReport` | VERIFIED | `yamaar-project/src/migrate.rs:118` struct |

## docs/development/ADDING-FEATURES.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 8 | `ProjectCommand` | VERIFIED | `yamaar-edit/src/manager.rs:29` enum |
| 8 | `Inverse` | VERIFIED | `yamaar-edit/src/manager.rs:400` enum |
| 8 | `Delta` | VERIFIED | `yamaar-edit/src/manager.rs:405` variant of `Inverse` |
| 9 | `MixValues` | VERIFIED | `yamaar-engine/src/param_lane.rs:12` struct |
| 10 | `StudioApp` | VERIFIED | `yamaar-ui/src/app.rs:127` struct |
| 18 | `YPW1` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-plugin-sandbox/src/protocol.rs:3 |
| 18 | `YAS1` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-shm/src/link.rs:15 |
| 22 | `VERSION` | EXISTS, location UNVERIFIED (several definitions) | `yamaar-plugin-sandbox/src/protocol.rs:12` const; `yamaar-shm/src/link.rs:16` const |
| 22 | `yamaar_plugin_sandbox::protocol::VERSION` | VERIFIED | `yamaar-plugin-sandbox/src/protocol.rs:12` const |
| 22 | `yamaar_shm::link::VERSION` | VERIFIED | `yamaar-shm/src/link.rs:16` const |

## docs/development/CI.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 8 | `match_original` | NOT A SOURCE SYMBOL | test-name filter fragment (tests named `*matches_original*` / `*match_the_original*`) |
| 8 | `matches_original` | NOT A SOURCE SYMBOL | test-name filter fragment (tests named `*matches_original*`) |

## docs/development/CODE-STYLE.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 19 | `YamAarResult` | VERIFIED | `yamaar-core/src/error.rs:16` type |
| 19 | `YamAarError` | VERIFIED | `yamaar-core/src/error.rs:5` enum |
| 19 | `CommandError` | VERIFIED (defined in another crate than the line names) | `yamaar-edit/src/manager.rs:350` enum |
| 25 | `yamaar_core::diag` | VERIFIED | `yamaar-core/src/lib.rs:6` mod |
| 30 | `yamaar_core::YamAarError` | VERIFIED | `yamaar-core/src/error.rs:5` enum |
| 30 | `Parse` | VERIFIED | `yamaar-core/src/error.rs:7` variant of `YamAarError` |
| 30 | `Invalid` | VERIFIED | `yamaar-core/src/error.rs:9` variant of `YamAarError` |
| 30 (+1) | `Unsupported` | EXISTS, location UNVERIFIED (several definitions) | `yamaar-window/src/lib.rs:189` variant of `WindowError`; `yamaar-core/src/error.rs:13` variant of `YamAarError` |
| 30 | `yamaar_window::WindowError` | VERIFIED | `yamaar-window/src/lib.rs:185` enum |
| 30 | `Unavailable` | VERIFIED | `yamaar-window/src/lib.rs:187` variant of `WindowError` |
| 30 | `Failed` | VERIFIED | `yamaar-window/src/lib.rs:188` variant of `WindowError` |
| 30 | `Context` | VERIFIED | `yamaar-window/src/lib.rs:191` variant of `WindowError` |
| 30 | `in_op` | VERIFIED | `yamaar-window/src/lib.rs:215` fn of `WindowError` |
| 39 | `allow` | NOT A SOURCE SYMBOL | rustc lint level, not a project item |

## docs/development/DEBUGGING.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 5 (+3) | `YAMAAR_LOG` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-core/src/diag.rs:95 |
| 7 | `yamaar_core::diag` | VERIFIED | `yamaar-core/src/lib.rs:6` mod |
| 31 (+1) | `YAMAAR_ALLOW_NO_XVFB` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-plugin-host/tests/editor_x11.rs:155 |
| 49 | `RoutingReport` | VERIFIED (defined in another crate than the line names) | `yamaar-model/src/routing.rs:38` struct |
| 76 | `YAMAAR_SCALE` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-window/src/lib.rs:424 |
| 77 | `YAMAAR_AUDIO_DEVICE` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-app/src/gui/studio_shell.rs:377 |
| 80 | `YAMAAR_PLUGIN_WORKER` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-plugin-engine/tests/cli.rs:12 |
| 81 | `YAMAAR_CONFIG_DIR` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-plugin-engine/src/bin/yamaar-plugin-run.rs:39 |
| 82 | `YAMAAR_FFMPEG` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-engine/src/export/lossy.rs:55 |
| 83 | `YAMAAR_UPDATE_GOLDEN` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-gui-tests/tests/golden.rs:97 |
| 83 | `YAMAAR_SHOTS` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-gui-tests/tests/count_in_shell.rs:193 |
| 83 | `YAMAAR_EVIDENCE_DIR` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-plugin-engine/tests/rt_soak.rs:223 |
| 83 | `YAMAAR_BENCH_OUT` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-plugin-engine/tests/callback_bench.rs:451 |
| 83 | `YAMAAR_THIRD_PARTY_VST3` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-plugin-host/tests/third_party.rs:22 |

## docs/development/PERFORMANCE.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 20 | `futex_wake` | EXISTS, location UNVERIFIED (several definitions) | `yamaar-shm/src/map_other.rs:48` fn of `Mapping`; `yamaar-shm/src/map_unix.rs:403` fn of `Mapping` |
| 22 | `REALTIME_MEASUREMENTS` | NOT A SOURCE SYMBOL | name of a removed document; kept only in the documentation backup |

## docs/development/RELEASE-PROCESS.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 7 | `LICENSE` | NOT A SOURCE SYMBOL | file name; no such file exists by design (see docs/legal/LICENSE-DECISION.md) |

## docs/development/TROUBLESHOOTING.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 10 | `Xvfb` | VERIFIED | `yamaar-test-x11/src/lib.rs:12` struct |
| 11 | `editor_x11` | VERIFIED (test/example file) | test/example source file crates/yamaar-plugin-host/tests/editor_x11.rs |
| 13 | `YAMAAR_PLUGIN_WORKER` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-plugin-engine/tests/cli.rs:12 |
| 15 | `YAMAAR_FFMPEG` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-engine/src/export/lossy.rs:55 |

## docs/getting-started/INSTALLATION.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 17 | `YAMAAR_PLUGIN_WORKER` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-plugin-engine/tests/cli.rs:12 |

## docs/getting-started/REQUIREMENTS.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 21 | `Xvfb` | VERIFIED | `yamaar-test-x11/src/lib.rs:12` struct |
| 31 | `YAMAAR_THIRD_PARTY_VST3` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-plugin-host/tests/third_party.rs:22 |

## docs/legal/DEPENDENCIES.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 32 (+1) | `LICENSE` | NOT A SOURCE SYMBOL | file name; no such file exists by design (see docs/legal/LICENSE-DECISION.md) |

## docs/legal/LICENSE-DECISION.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 7 | `vst3_pluginterfaces` | NOT A SOURCE SYMBOL | upstream SDK component name, not a symbol of this repository |
| 25 | `LICENSE` | NOT A SOURCE SYMBOL | file name; no such file exists by design (see docs/legal/LICENSE-DECISION.md) |

## docs/platforms/LINUX.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 8 (+1) | `dlopen` | EXISTS, location UNVERIFIED (several definitions) | `yamaar-midi-io/src/alsa_rawmidi.rs:16` fn; `yamaar-window/src/x11.rs:18` fn; `yamaar-test-plugins/src/editor.rs:13` fn; `yamaar-audio-io/src/alsa.rs:18` fn; `yamaar-plugin-host/src/vst3/x11_host.rs:12` fn; `yamaar-plugin-host/src/vst3/module.rs:17` fn; +1 more |
| 18 | `Xvfb` | VERIFIED | `yamaar-test-x11/src/lib.rs:12` struct |

## docs/platforms/MACOS.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 8 | `Handoff` | VERIFIED | `yamaar-audio-io/src/handoff.rs:17` struct |
| 11 | `shm_open` | VERIFIED | `yamaar-shm/src/map_unix.rs:30` fn |
| 11 | `macos_block_is_fixed_size_and_a_worker_open_sees_the_same_length` | VERIFIED | `yamaar-shm/tests/protection.rs:41` fn |

## docs/platforms/WINDOWS.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 9 | `WM_DPICHANGED` | VERIFIED | `yamaar-window/src/win32.rs:241` const |
| 9 | `StretchDIBits` | VERIFIED | `yamaar-window/src/win32.rs:192` fn |
| 12 | `GlobalMemoryStatusEx` | VERIFIED | `yamaar-core/src/capacity_sys.rs:26` fn |

## docs/status/IMPLEMENTATION-STATUS.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 17 | `StudioState::set_view_mode` | VERIFIED (defined in another crate than the line names) | `yamaar-ui/src/studio/state.rs:441` fn of `StudioState` |

## docs/status/KNOWN-LIMITATIONS.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 21 | `YAMAAR_FFMPEG` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-engine/src/export/lossy.rs:55 |
| 21 | `PATH` | VERIFIED (string literal) | environment variable name; string literal at crates/yamaar-engine/src/export/lossy.rs:54 |
| 22 | `FileFormat::Flac` | VERIFIED | `yamaar-engine/src/export.rs:43` variant of `FileFormat` |
| 23 | `common_window` | NOT A SOURCE SYMBOL | AAC syntax-element name used in a source comment (yamaar-media/src/aac.rs); not a Rust item |
| 26 | `yamaar_model::rack::MAX_CHANNELS` | VERIFIED | `yamaar-model/src/rack.rs:21` const (64, creation only) |
| 26 | `yamaar_model::patterns::MAX_PATTERNS` | VERIFIED | `yamaar-model/src/patterns.rs:12` const |
| 27 | `MAX_INSERT` | VERIFIED | `yamaar-model/src/inserts.rs:15` const |
| 36 | `LICENSE` | NOT A SOURCE SYMBOL | file name; no such file exists by design (see docs/legal/LICENSE-DECISION.md) |
| 41 | `MAX_CAPTURE_CHANNELS` | VERIFIED | `yamaar-audio-io/src/device.rs:22` const |

## docs/status/ROADMAP.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 7 | `ProjectManager` | VERIFIED | `yamaar-edit/src/manager.rs:494` struct |

## docs/testing/EXTERNAL-VERIFICATION.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 18 | `SKIPPED` | NOT A SOURCE SYMBOL | status word printed by the platform report example |
| 18 | `PASS` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-app/src/gui/studio_shell.rs:695 |
| 27 (+2) | `platform_report` | VERIFIED (test/example file) | test/example source file crates/yamaar-tests/examples/platform_report.rs |
| 57 | `Protection::Unprotected` | VERIFIED | `yamaar-shm/src/map_unix.rs:51` variant of `Protection` |
| 61 | `win32_reentrancy_audit` | VERIFIED (test/example file) | test/example source file crates/yamaar-window/tests/win32_reentrancy_audit.rs |
| 66 | `YAMAAR_THIRD_PARTY_VST3` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-plugin-host/tests/third_party.rs:22 |

## docs/testing/TEST-MATRIX.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 12 | `ProjectManager` | VERIFIED | `yamaar-edit/src/manager.rs:494` struct |

## docs/testing/TESTING-GUIDE.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 14 | `editor_x11` | VERIFIED (test/example file) | test/example source file crates/yamaar-plugin-host/tests/editor_x11.rs |
| 15 | `match_original` | NOT A SOURCE SYMBOL | test-name filter fragment (tests named `*matches_original*` / `*match_the_original*`) |
| 15 | `matches_original` | NOT A SOURCE SYMBOL | test-name filter fragment (tests named `*matches_original*`) |
| 32 | `StudioApp` | VERIFIED (defined in another crate than the line names) | `yamaar-ui/src/app.rs:127` struct |
| 32 | `StudioShell` | VERIFIED (defined in another crate than the line names) | `yamaar-app/src/gui/studio_shell.rs:48` struct |

## docs/testing/VERIFICATION.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 21 | `Handoff` | VERIFIED | `yamaar-audio-io/src/handoff.rs:17` struct |

## docs/user-guide/AUDIO-RECORDING.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 7 | `MAX_CAPTURE_CHANNELS` | VERIFIED | `yamaar-audio-io/src/device.rs:22` const |

## docs/user-guide/EFFECTS.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 5 | `EffectKind` | VERIFIED | `yamaar-model/src/effect.rs:6` enum |
| 21 | `yamaar_dsp::params` | VERIFIED | `yamaar-dsp/src/lib.rs:14` mod |

## docs/user-guide/PROJECT-MANAGEMENT.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 7 | `YamAarStudioProject` | VERIFIED (string literal) | string literal at crates/yamaar-tests/tests/data_safety_c10.rs:42 (not a Rust item) |
| 21 | `YAMAAR_CONFIG_DIR` | VERIFIED (string literal) | string literal (env var / key) at crates/yamaar-plugin-engine/src/bin/yamaar-plugin-run.rs:39 |

## docs/user-guide/STUDIO-MODE.md

| Line | Reference | Status | Definition |
|---|---|---|---|
| 12 | `TrackKind` | VERIFIED | `yamaar-model/src/track.rs:6` enum |
