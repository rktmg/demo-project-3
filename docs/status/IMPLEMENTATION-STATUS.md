# Implementation status

Basis: the source tree and tests as inspected for the documentation rebuild; test results come from the recorded Linux runs in [../testing/VERIFICATION.md](../testing/VERIFICATION.md). **No new compile or test run was made for this page.**

Status words: **IMPLEMENTED** (source present, covered by automated tests that ran headless on Linux) · **PARTIALLY IMPLEMENTED** (works but a documented part is missing or the architecture migration is incomplete) · **PLANNED** (not in the source) · **UNVERIFIED** (source exists, the stated platform/hardware/plug-in was never run). This is not a claim of feature parity with any other product and not a production-readiness claim.

## Product requirements

| Requirement | Status | Where it is enforced / what is missing |
|---|---|---|
| Rust only | IMPLEMENTED | 24 workspace crates; `Cargo.lock` has no third-party crate; `architecture.rs` checks only workspace dependencies and no JUCE reference in the GUI crates |
| Studio Mode is a linear arrangement workflow | IMPLEMENTED | [../user-guide/STUDIO-MODE.md](../user-guide/STUDIO-MODE.md) |
| Studio is the only workflow; patterns and the Channel Rack are Studio features (ADR-0032) | IMPLEMENTED (Linux headless) | [../user-guide/BEAT-STATION.md](../user-guide/BEAT-STATION.md); `crates/yamaar-gui-tests/tests/studio_pattern_features.rs`, `studio_pattern_loop_shell.rs`, `studio_inserts_shell.rs` |
| Studio track creation keeps its automatic Mixer behaviour | IMPLEMENTED | the Track record carries the strip (volume, pan, sends, effects) |
| One mixer: a track brings its channel, a Mixer Insert is fixed and clips are routed to it by hand (effects, plug-ins, sends, automation) | IMPLEMENTED | ADR-0020, ADR-0025; `crates/yamaar-gui-tests/tests/studio_inserts_shell.rs`, `crates/yamaar-app/tests/insert_plugins.rs` |
| Legacy lane data is kept; lane Mute / Solo stay audible until cleared | IMPLEMENTED | ADR-0032; `crates/yamaar-app/tests/legacy_lane_compat.rs` |
| No arbitrary 128-insert cap | IMPLEMENTED (bounded) | `MAX_INSERT = 1_000_000_000`; a numeric bound, not "unlimited" |
| Init Mode isolation | IMPLEMENTED | `crates/yamaar-tests/tests/init_mode_isolation.rs` |
| Existing formats and user data stay compatible | IMPLEMENTED | v1–v22 readable; legacy files upgraded only after a second, confirming Save; `.v<N>.bak` kept; unknown keys preserved |
| One owner of project state (ProjectManager), one copy of its data | IMPLEMENTED | ADR-0007, ADR-0012, ADR-0029; `crates/yamaar-gui-tests/tests/one_project_shell.rs`, `crates/yamaar-tests/tests/legacy_mirror_elimination.rs` |
| Deleting a track loses no clip; its clips can be found and given a track | IMPLEMENTED | ADR-0004, ADR-0030; `crates/yamaar-gui-tests/tests/unassigned_strip_shell.rs` |

## Subsystems

| Area | Status | Notes / source |
|---|---|---|
| Project model, validation, undo support | IMPLEMENTED | `yamaar-model`, `yamaar-edit` |
| Project files: JSON, migration v1→v22, atomic save, backup, quarantine, auto-save recovery | IMPLEMENTED | `yamaar-project`; Windows/macOS file-system behaviour (directory fsync is Unix-only) UNVERIFIED |
| Typed commands and undo/redo | IMPLEMENTED | [../architecture/PROJECT-MANAGER.md](../architecture/PROJECT-MANAGER.md) |
| Arrangement, track list, clips, timeline | IMPLEMENTED | `yamaar-ui` studio/arrangement/timeline |
| Tooltips (DAW-wide: header, rail, tool bar, editor panel, arrangement, track headers, Studio Mixer, Mixer Inserts, Beat Station, Device, MIDI Editor, Audio Editor, Browser, Render, Settings, Dashboard, Plugins tab and its effect editors, Tune editor, Notes panel, Browser Settings page, Audio Editor pop-overs/inspector, Dashboard Plugin Manager page, mixer routing graph, floating editor window) | IMPLEMENTED in source; **not built or tested since the rework** (UNVERIFIED) | [../architecture/TOOLTIPS.md](../architecture/TOOLTIPS.md); no keyboard focus traversal (covered by `describe_at` instead) |
| Piano roll, MIDI editing | IMPLEMENTED | `pianoroll.rs`, `app/piano_*.rs` |
| Channel Rack, patterns (64 channels / 64 patterns creation caps) | IMPLEMENTED | `yamaar-model/src/rack.rs`, `patterns.rs`, `yamaar-engine/src/rack.rs` |
| Mixer, sends, returns, side-chain, folders, Insert mixer | IMPLEMENTED | [../architecture/MIXER-ROUTING.md](../architecture/MIXER-ROUTING.md) |
| Automation: a lane for every control of every channel, automation clips, writing by moving a control | IMPLEMENTED | ADR-0025; `yamaar-engine/src/automation.rs`, `yamaar-model/src/autoclip.rs`, `yamaar-ui/src/strip.rs`, `app/strip.rs`, `app/controls.rs`, `app/automation_write.rs`; tests `yamaar-tests/tests/automation_and_tempo.rs`, `yamaar-gui-tests/tests/song_tools.rs` |
| Tempo changes inside a song | IMPLEMENTED (jumps, no ramps) | ADR-0026; `yamaar-model/src/tempo.rs`; tests `yamaar-tests/tests/automation_and_tempo.rs`, `yamaar-gui-tests/tests/song_tools.rs` |
| Takes: recording over audio, loop recording, choosing parts | IMPLEMENTED with test doubles; **UNVERIFIED** on hardware | ADR-0027; `yamaar-model/src/takes.rs`; tests `yamaar-gui-tests/tests/song_tools.rs`, `recording_undo_shell.rs` |
| MIDI learn | IMPLEMENTED with scripted devices; **UNVERIFIED** on hardware | ADR-0028; `yamaar-model/src/midimap.rs`, `yamaar-app/src/device_host.rs`; test `yamaar-gui-tests/tests/song_tools.rs` |
| Playing several MIDI tracks live, each with its own instrument and input, through its own strip | IMPLEMENTED with scripted devices; **UNVERIFIED** on hardware | ADR-0031; `yamaar-engine/src/offline/live_voice.rs`, `live_keys.rs`; tests `yamaar-tests/tests/live_midi_tracks.rs`, `yamaar-gui-tests/tests/midi_multi_shell.rs` |
| Playing a Beat Station channel live from a keyboard | IMPLEMENTED with scripted devices; **UNVERIFIED** on hardware | ADR-0024; `yamaar-engine/src/offline/live_voice.rs`; test `yamaar-tests/tests/live_beat_station.rs` |
| Beat Station instruments: synth and hosted plug-in channels, samples at a pitch, swing | IMPLEMENTED | ADR-0021; `yamaar-model/src/rack_instruments.rs`; tests `yamaar-tests/tests/beat_station_instruments.rs`, `yamaar-app/tests/rack_plugins.rs` |
| Arrangement: real waveforms, crossfade command, markers | IMPLEMENTED | ADR-0023; test `yamaar-gui-tests/tests/clips_and_markers.rs` |
| Built-in effects (EQ, compressor, reverb, delay, tune, and the ten of ADR-0022), built-in drum/synth voices | IMPLEMENTED | `yamaar-dsp`, `yamaar-engine/src/legacy_synth.rs`, `nebula.rs` |
| Audio import: WAV, AIFF, FLAC, MP3, AAC-LC, Ogg Vorbis, ALAC, CAF, AU (own decoders) | IMPLEMENTED | `yamaar-media`; known gaps: HE-AAC SBR/PS not implemented, some AAC/MP3/ALAC variants unverified (see [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md)) |
| Audio file metadata is cached per file (path + length + mtime), so a compressed file is decoded for duration/channels once, not on every lookup | IMPLEMENTED | `yamaar-app/src/assets.rs` (`InfoCache`, `prewarm_audio_info`); `yamaar-app/tests/audio_info_cache.rs` |
| Audio Editor waveform decode: background thread, one job at a time, cached per asset | IMPLEMENTED | `yamaar-app/src/gui/studio_shell/audio_ed.rs::start_wave_decode`; `yamaar-gui-tests/tests/waveform_cache_shell.rs` |
| Browser drag & drop: audio/MIDI files onto the timeline (shared Clip ID, legacy lane clips bound to the matching category track), built-in effects and hosted plug-ins onto a Studio Mixer slot or a Mixer Insert strip, with a live placement indicator | IMPLEMENTED | `yamaar-ui/src/app/drop_target.rs`; `yamaar-gui-tests/tests/drag_drop_fx_shell.rs` |
| Export: WAV, AIFF, FLAC, CAF, AU; stems | IMPLEMENTED | `yamaar-engine/src/export.rs` |
| Export: MP3, Ogg Vorbis | PARTIALLY IMPLEMENTED | requires the user's own `ffmpeg` |
| Live engine, transport, renderer swap, parameter fast path | IMPLEMENTED | Linux, software/ALSA `null` back-ends |
| Audio recording, input monitoring, punch/count-in/metronome | IMPLEMENTED with test doubles; **UNVERIFIED** on hardware | `yamaar-engine/src/recorder/`, `yamaar-app/src/recording.rs` |
| MIDI recording and live MIDI devices | IMPLEMENTED with scripted devices; **UNVERIFIED** on hardware | `yamaar-midi-io` |
| Freeze / bounce | IMPLEMENTED (fixtures only) | `track_render.rs` |
| VST3 hosting in worker processes, live and in renders (scan, state, editor on X11), Linux | IMPLEMENTED with fixture plug-ins; third-party: 36 DPF-based plug-ins on one headless machine (35 pass load, audio, parameter, save, render and crash recovery; 1 refused), otherwise **UNVERIFIED** | [../architecture/PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md) |
| LV2 hosting in worker processes, live and in renders (scan, state, X11 windows), Linux | IMPLEMENTED with a fixture bundle; third-party: 719 plug-ins on one headless machine (587 pass, 123 refused with a reason, 7 broken as packaged, 2 crash by themselves and are refused); about 250 of them through the whole engine path, where none that passed the check failed | [../architecture/PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md) |
| VST3 hosting on Windows | IMPLEMENTED; the plug-in crates' tests and 14 third-party plug-ins ran under **Wine**; **UNVERIFIED** on Windows | `yamaar-shm/src/map_windows.rs`, `yamaar-plugin-worker/src/sys_windows.rs`, `yamaar-plugin-host/src/window/win32.rs` |
| VST3 and Audio Unit (version 2) hosting on macOS | IMPLEMENTED, type-checked for both processors, **never linked or run**; Audio Unit logic unit-tested against a stand-in | `yamaar-plugin-host/src/{au,mac}` |
| Worker safety: no in-process fallback, source-derived build identity, crashes recorded as suspects | IMPLEMENTED on Linux (automated tests with fixtures) | `yamaar-plugin-sandbox/build.rs`, `yamaar-plugin-worker/tests/{audio_mode,audio_everywhere}.rs` |
| Export, stems, freeze and bounce survive a plug-in that crashes, hangs or gives invalid audio | IMPLEMENTED on Linux (automated tests with fixtures) | `yamaar-plugin-engine/tests/offline_isolation.rs`, `yamaar-app/tests/plugin_session.rs` |
| Rescan with plug-ins loaded, Reactivate, plug-in settings in auto-save and across projects | IMPLEMENTED on Linux (automated tests with fixtures) | `yamaar-plugin-engine/tests/live_lifecycle.rs`; Save As, bounce, export with an LV2 and a VST3 plug-in: `yamaar-app/tests/lv2_session.rs` |
| Native windows: X11 | IMPLEMENTED (Xvfb) | |
| Native windows: Win32 | IMPLEMENTED; **UNVERIFIED** on Windows | the window self-test (mouse, keyboard, resize, partial redraw) and the file dialogs ran under Wine |
| Native windows: Cocoa | UNVERIFIED | type-checked only |
| Audio back-ends: ALSA | IMPLEMENTED (null device) | |
| Audio back-ends: PulseAudio / PipeWire, JACK | IMPLEMENTED (virtual devices) | real servers on Linux, no hardware |
| Audio back-ends: WASAPI (shared mode), WinMM | UNVERIFIED | run under Wine only |
| Audio back-ends: AudioQueue | UNVERIFIED | type-checked only |
| Audio device management (names, identity, choice, saving, hot-plug, recovery) | IMPLEMENTED on Linux; UNVERIFIED on Windows and macOS | [AUDIO-DEVICES.md](../architecture/AUDIO-DEVICES.md) |
| ASIO, WASAPI exclusive mode, CLAP, VST2, Audio Units version 3 | PLANNED / not targets | ASIO/CLAP/VST2 are listed as excluded in [../legal/DEPENDENCIES.md](../legal/DEPENDENCIES.md) |
| Languages | PARTIALLY IMPLEMENTED | the pack loader works; English only is built in ([../LANGUAGES.md](../LANGUAGES.md)) |
| Installers, signing, notarisation | PLANNED | guidance only ([../development/RELEASE-PROCESS.md](../development/RELEASE-PROCESS.md)) |
| Project licence | NOT DECIDED | [../legal/LICENSE-DECISION.md](../legal/LICENSE-DECISION.md) |

- **Dashboard** (`crates/yamaar-ui/src/dashboard.rs`, `dashboard/`, `dashboard_pages.rs`, `app/dashboard_ui.rs`; project files and startup in `yamaar-app`): **IMPLEMENTED** on Linux, in the look of the workspace. All eleven pages work with the real project, files and settings, in every window size. What is open, and the comparison with the original row by row: [DASHBOARD-PARITY.md](DASHBOARD-PARITY.md). Windows and macOS: **UNVERIFIED**.
- **The YamAar Signature look** ([ADR-0019](../decisions/ADR-0019-yamaar-signature-look.md); `crates/yamaar-ui/src/palette.rs`, `material.rs`, `controls.rs`): **IMPLEMENTED** on Linux for the workspace, all editors, the Dashboard, menus and dialogs, in the five themes, in high contrast and with imported theme files (`themes/Graphite Pro.yamtheme`). The layout is unchanged and locked by `layout_lock.rs` and `layout_lock_text.rs`. The typeface Inter is embedded. Windows and macOS: **UNVERIFIED**.

## What this document does not claim

Full feature parity with any reference application, a ProjectManager-only edit architecture, verified Windows/macOS builds, real-hardware compatibility, third-party plug-in compatibility, or production readiness.
