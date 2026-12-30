# Debugging guide

Symptom first. Commands in this file were run on Linux against this repository unless marked otherwise. Subsystem pages have deeper "Debugging" sections: [../architecture/](../architecture/OVERVIEW.md).

## Logging (`YAMAAR_LOG`)

`yamaar_core::diag` is the project's logger. It is **off by default**. Set `YAMAAR_LOG` to a level (`off`, `error`, `warn`, `info`, `debug`, `trace`) optionally followed by per-subsystem filters: `YAMAAR_LOG=info,window.cocoa=trace`. Lines look like `[yamaar] debug window.x11 resized w=1280 h=720 scale=1.25`. Subsystems in use include `window`, `window.x11`, `window.win32`, `window.cocoa`, `window.cocoa.live`, `app.layout`.

* Printed to stderr **even without** `YAMAAR_LOG` because they matter to the user: audio stream errors and plug-in messages (`crates/yamaar-app/src/project_view/engine.rs`), failed audio imports (`project_view/to_project.rs`), a refused real-time priority (`yamaar-audio-io/src/rt_priority.rs`).
* **Never log from the audio callback or any real-time path** (the header of `crates/yamaar-core/src/diag.rs` says why: it formats and locks stderr).

## Build failures

| Symptom | Cause / action |
|---|---|
| `cargo run --bin yamaar_gui` finds no such binary | the binary is `yamaar-gui` (hyphen): `cargo run --release -p yamaar-app --bin yamaar-gui` |
| linker "Bus error" / random crashes while building | **disk full**; a build needs about 25 GB. Free space, remove leaked `/tmp/yamaar-*` test directories |
| clippy fails with `-D warnings` after a toolchain update | a newer stable adds lints; fix the code, do not add `allow` without a reason (the workspace table in `Cargo.toml` lists the few deliberate allows) |
| unsafe code rejected | the workspace forbids it; only the platform modules of crates that set `unsafe_code = "deny"` may use it |
| a cross target fails | install it with `rustup target add`; see [../platforms/](../platforms/LINUX.md) |

## GUI failures

| Symptom | Steps |
|---|---|
| UI wrong size / blurry / cut off | `YAMAAR_LOG=debug yamaar-gui 2>&1 \| grep -E "window\|app.layout"`: each resize prints `physical`, `dpi`, `logical`, `scale`, `shrunk`. Physical wrong → window back-end; dpi wrong → pin with `YAMAAR_SCALE=1.0\|1.25\|1.5\|2.0`; logical wrong with correct physical and dpi → `crates/yamaar-ui/src/viewport.rs`; `shrunk=true` → window below 1280 x 720 logical (intended uniform fallback) |
| reproduce without a window | `yamaar-gui --studio-screenshot out.png [--page N]` or `cargo test -p yamaar-gui-tests --test window_resize --test page_matrix` |
| visual drift | `cargo test -p yamaar-gui-tests --test golden`: failure names the case and worst 8x8 block; approve an intended change with `YAMAAR_UPDATE_GOLDEN=1` and review |
| a control cannot be clicked | draw code and hit-test code must use the same layout function; search the control's rectangle in `crates/yamaar-ui/src/app/input.rs` and the per-area `app/*.rs`; add a scripted-input test in `yamaar-gui-tests` |
| "no system font found" | the embedded Inter could not be read (it cannot be missing: it is compiled in) and no system font was found; check `crates/yamaar-gfx/assets/fonts/` and `sysfont.rs` |
| X11 tests fail or hang | need `xvfb-run -a` (or `YAMAAR_ALLOW_NO_XVFB`); stale `/tmp/.X*-lock` files are handled by the `yamaar-test-x11` harness |
| macOS resize does not redraw | `YAMAAR_LOG=info,window.cocoa.live=trace`: while dragging you should see `windowDidResize` lines (**UNVERIFIED**: macOS never run) |

## Audio playback failures

1. `yamaar devices` lists the back-end and the devices of the Audio page, then what is not a device but can be opened by id (Linux: ALSA's `null`).
2. `yamaar tone --seconds 3 [--device ID]` prints `xruns`.
3. Compare offline: `yamaar render project.yamaarproject out.wav`. If the WAV is right, the problem is device/stream, not the mix.
4. Live differs from offline: `crates/yamaar-tests/tests/manager_snapshot_parity.rs`, `live_swap_state.rs`.
5. Stream lost: ADR-0011; the shell retries every 2 s and reports in the status line.
6. No real sound hardware has ever been tested by this project.

## Recording failures

Check input device list (`yamaar-app/src/recording_input.rs`), disk space (`yamaar-audio-io/src/disk_space.rs`), and the recorder path (`yamaar-engine/src/recorder/`). Device loss during recording: `crates/yamaar-gui-tests/tests/recording_device_loss_shell.rs`. Recording from real hardware is **UNVERIFIED**.

## Mixer routing

See [../architecture/MIXER-ROUTING.md](../architecture/MIXER-ROUTING.md): resolve assignments in a unit test, print the `RoutingReport`, render offline. Legacy lane problems: `crates/yamaar-app/tests/legacy_lane_compat.rs`, `legacy_lane_playback.rs`.

## Project loading and migration

See [../architecture/SERIALIZATION.md](../architecture/SERIALIZATION.md). A legacy file keeps its version until the second Save; a damaged file is moved to `<file>.damaged-<stamp>` and `<file>.bak` is tried; a newer-than-known file is read-only.

## Plug-in loading

See [../architecture/PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md): `yamaar-plugin-scan --list`, `--validate --force`, the missing-worker warning, `YAMAAR_PLUGIN_BACKEND=inprocess` to compare.

## Device disconnection

Audio: ADR-0011 behaviour (project and undo history untouched; stream reopened with the project's engine). MIDI: `yamaar-midi-io/src/devices.rs` hot-plug handling; held notes are released. Test doubles exist (`yamaar-midi-io/src/scripted.rs`, software audio back-end `yamaar-audio-io/src/pump.rs`).

## Performance

See [PERFORMANCE.md](PERFORMANCE.md).

## Cross-platform build

`cargo check -p yamaar-window -p yamaar-audio-io -p yamaar-midi-io --features check-foreign-backends` type-checks the Windows and macOS back-ends on Linux (no linking, nothing runs). The `--target x86_64-pc-windows-msvc`, `aarch64-apple-darwin` and `x86_64-apple-darwin` cross-checks and their recorded result are in [../testing/evidence/campaign-11-1/PLATFORM_REPORT.md](../testing/evidence/campaign-11-1/PLATFORM_REPORT.md). `x86_64-pc-windows-gnu` could not be checked.

## Environment variables

| Variable | Used by | Meaning |
|---|---|---|
| `YAMAAR_LOG` | all non-real-time code | log level/filters |
| `YAMAAR_SCALE` | GUI | pin the UI scale factor |
| `YAMAAR_AUDIO_DEVICE` | application | select an output device |
| `YAMAAR_RT_PRIORITY=0` | audio-io | do not request real-time priority |
| `YAMAAR_PLUGIN_BACKEND=inprocess` | plugin-engine | run plug-ins inside the application |
| `YAMAAR_PLUGIN_WORKER` | plugin-sandbox/engine | path of `yamaar-plugin-worker` |
| `YAMAAR_CONFIG_DIR` | settings, scan store | configuration directory |
| `YAMAAR_VST3_FOLDERS`, `YAMAAR_LV2_FOLDERS`, `YAMAAR_AU_FOLDERS` | plug-in scanning | replace the standard plug-in folders with these path lists: if one is set, only the folders in the set ones are searched; set but empty means none (tests use this). Folders added in the Plug-in Manager still count |
| `LV2_PATH` | plug-in scanning (Linux) | replaces the standard LV2 folders, as in every LV2 host |
| `YAMAAR_TEST_FIXTURE` | plug-in tests | a fixture module compiled beforehand, for running the tests' Windows build where no compiler runs |
| `YAMAAR_FFMPEG` | export | path to the user's `ffmpeg` (MP3/Ogg export) |
| tests only | | `YAMAAR_UPDATE_GOLDEN`, `YAMAAR_UPDATE_LAYOUT`, `YAMAAR_LAYOUT_THEME`, `YAMAAR_ALLOW_NO_XVFB`, `YAMAAR_SHOTS`, `YAMAAR_EVIDENCE_DIR`, `YAMAAR_BENCH_OUT`, `YAMAAR_THIRD_PARTY_VST3` |

Where the code lives: Studio model and drawing `crates/yamaar-ui/src/studio.rs` + `studio/`; input and editing `crates/yamaar-ui/src/app.rs` + `app/`; window shell `crates/yamaar-app/src/gui/studio_shell.rs` + `studio_shell/`; project/UI/engine glue `crates/yamaar-app/src/project_view.rs` + `project_view/`; renderer `crates/yamaar-engine/src/offline.rs` + `offline/`.
