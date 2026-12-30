# Test matrix

Two different kinds of numbers appear here and must not be mixed up:

* **Source counts** — `#[test]` attributes found by `grep -E '^\s*#\[test\]'` in each crate on the day this page was written. They are an inventory, **not** results. (Total 3286; the complete Linux run of 2026-12-26 passed 3267, 0 failed, 4 ignored because they need third-party plug-ins. The rest build on Windows or macOS only.)
* **Recorded results** — only those in [VERIFICATION.md](VERIFICATION.md) and [evidence/campaign-11-1/PLATFORM_REPORT.md](evidence/campaign-11-1/PLATFORM_REPORT.md): Linux x86_64 only.

| Crate | `#[test]` count | Files with tests | What the tests cover |
|---|---:|---:|---|
| `yamaar-core` | 26 | 8 | values, ids, time, limits, capacity |
| `yamaar-model` | 129 | 26 | project model, routing, lanes, inserts, rack, validation; `tests/`: fixtures, routing and mixer characterization |
| `yamaar-edit` | 82 | 10 | `ProjectManager`, gestures, transport commands (`tests/manager.rs`, `tests/gesture.rs`) |
| `yamaar-project` | 39 | 7 | JSON, migration v1→v22 with fixtures, store, recovery (`tests/p2_migration.rs`, `p0_persistence_characterization.rs`) |
| `yamaar-fxparams` | 6 | 2 | parameter tables |
| `yamaar-dsp` | 72 | 14 | effect maths against reference data |
| `yamaar-media` | 59 | 18 | container and codec round-trips and decoder checks (11 files in `tests/`) |
| `yamaar-midi` | 11 | 3 | MIDI files |
| `yamaar-engine` | 150 | 24 | render, automation, PDC, rack, export, recorder |
| `yamaar-audio-io` | 114 | 24 | transport, live engine, handoff ring, device manager; back-ends against real servers with virtual devices (Linux), Wine (Windows), stand-ins (macOS). 11 of them build on Windows or macOS only |
| `yamaar-midi-io` | 28 | 3 | device logic with a scripted double |
| `yamaar-window` | 26 | 5 | event/sizing logic; X11 under Xvfb |
| `yamaar-gfx` | 3 | 1 | none inside the crate; exercised through `yamaar-gui-tests` (goldens, pixel tests) |
| `yamaar-ui` | 234 | 45 | widget and layout unit tests (headless screen tests are in `yamaar-gui-tests`) |
| `yamaar-app` | 227 | 50 | shell, project view, CLI, autosave, recording, plug-in glue (26 files in `tests/`) |
| `yamaar-plugin-host` | 155 | 30 | VST3 and LV2 instances, state, windows (X11), LV2 metadata, Audio Unit logic against a stand-in. 3 `#[ignore]` markers: opt-in third-party tests |
| `yamaar-plugin-sandbox` | 60 | 8 | protocol, hostile frames, store, dependency guard |
| `yamaar-plugin-worker` | 43 | 7 | scanning, crash isolation, audio mode on every system |
| `yamaar-shm` | 24 | 6 | links, futex, waking another process, hostile, truncation, protection |
| `yamaar-plugin-engine` | 140 | 24 | hosting, remote processing, lifecycle, real-time, hostile IPC, benchmark |
| `yamaar-test-x11` | 3 | 1 | the Xvfb harness (display selection, stale locks) |
| `yamaar-test-plugins` | 0 | 0 | fixture, not a test crate |
| `yamaar-tests` | 290 | 47 | integration: render, mixer, export, streaming, real-time safety, compatibility, fuzz/stress |
| `yamaar-gui-tests` | 1365 | 186 | headless GUI: all screens, architecture guard, goldens, shell flows |

## Test areas to feature mapping

| Product area | Primary tests |
|---|---|
| Project format and migration | `yamaar-project/tests/p2_migration.rs`, `yamaar-tests/tests/project_fixtures.rs`, `data_safety_c10.rs` |
| Undo/redo and typed commands | `yamaar-edit/tests/manager.rs`, `gesture.rs`, `yamaar-gui-tests/tests/undo_policy_shell.rs`, `gesture_commands_shell.rs` |
| Legacy lanes | `yamaar-app/tests/legacy_lane_compat.rs`, `legacy_lane_playback.rs`, `yamaar-gui-tests/tests/legacy_project_studio_shell.rs`, `yamaar-tests/tests/round2_unassigned_interaction.rs` |
| Mixer / inserts | `yamaar-tests/tests/mixer_render.rs`, `mixer_inserts_render.rs`, `no_fixed_limits.rs`, `yamaar-gui-tests/tests/all_inserts_mixer_look.rs` |
| One mixer in two modes, clips and markers | `yamaar-gui-tests/tests/one_mixer_views.rs`, `clips_and_markers.rs`, `yamaar-app/tests/insert_plugins.rs`, `rack_plugins.rs` |
| Automation clips, tempo changes, takes, MIDI learn, live Beat Station | `yamaar-tests/tests/automation_and_tempo.rs`, `live_beat_station.rs`, `yamaar-gui-tests/tests/song_tools.rs`, `recording_undo_shell.rs` |
| One project in memory, clips without a track | `yamaar-core/src/shared.rs`, `yamaar-edit/tests/typed_sparse.rs` (every command against plain copies), `follow.rs`, `yamaar-app/tests/idle_writer.rs`, `yamaar-tests/tests/legacy_mirror_elimination.rs`, `yamaar-gui-tests/tests/one_project_shell.rs`, `unassigned_strip_shell.rs` |
| Live MIDI per track, input monitoring | `yamaar-tests/tests/live_midi_tracks.rs`, `yamaar-gui-tests/tests/midi_multi_shell.rs`, `midi_recording_shell.rs`, `audio_device_transitions.rs`, `yamaar-audio-io/src/monitor_ring.rs` (clocks that differ, too small a cushion) |
| Windows window and dialogs | `yamaar-gui --selftest`, `yamaar-window/tests/windows_dialog.rs` (both under Wine: `scripts/windows_under_wine.sh`) |
| Real-time safety | `yamaar-tests/tests/realtime_safety.rs`, `rt_lock_audit.rs`, `yamaar-plugin-engine/tests/rt_safety.rs`, `rt_soak.rs`, `remote_rt.rs` |
| Plug-in hosting | `yamaar-plugin-host/tests/*`, `yamaar-plugin-engine/tests/*`, `yamaar-plugin-sandbox/tests/*`, `yamaar-shm/tests/*` |
| Export and codecs | `yamaar-tests/tests/export.rs`, `stem_export.rs`, `yamaar-media/tests/*` |
| Recording | `yamaar-tests/tests/recorder.rs`, `recording_session.rs`, `yamaar-gui-tests/tests/recording_device_loss_shell.rs`, `recording_real_server.rs` |
| Audio devices | `yamaar-audio-io/tests/linux_services.rs`, `windows_devices.rs`, `mac_devices_native.rs` (needs a Mac), `yamaar-gui-tests/tests/audio_device_management.rs`, `audio_device_transitions.rs`, `audio_midi_devices.rs` |
| Architecture rules | `yamaar-gui-tests/tests/architecture.rs` |

## Not covered by any automated test

Real audio devices, real MIDI hardware, execution on Windows (the whole workspace ran under Wine: [VERIFICATION.md](VERIFICATION.md)) or macOS (type-checked only), third-party plug-ins in a normal run (opt-in: [TESTING-GUIDE.md](TESTING-GUIDE.md)), pixel parity with a reference application. See [../status/KNOWN-LIMITATIONS.md](../status/KNOWN-LIMITATIONS.md).
