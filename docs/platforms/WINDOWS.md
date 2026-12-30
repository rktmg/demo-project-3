# Windows

**Status: IMPLEMENTED, run under Wine only; UNVERIFIED on Windows.** On 2026-12-26 the whole workspace was compiled and linked for `x86_64-pc-windows-gnu` on Linux (rustc 1.91.1, MinGW, the standard library from its source) and run under Wine 9:

* the window self-test (`yamaar-gui --selftest`) passes all 21 checks: window, drawing, mouse, typing, a menu with the keyboard, resizing, partial redraw;
* `yamaar render` writes the same audio as on Linux: one demo song byte for byte, the other with 40 of 1.7 million samples different in the last bit (-144 dB), because Windows' maths library rounds differently;
* the tests of every crate were run as Windows programs; the results are in [../testing/VERIFICATION.md](../testing/VERIFICATION.md).

`scripts/windows_under_wine.sh` repeats this. Wine is not Windows: no person has started the program on Windows, no sound card, MIDI device or display was used, and the MSVC build is type-checked only. Earlier documents claim that GitHub Actions runs and an owner build on Windows succeeded; there are **no logs of them in the source tree**, so they stay unverified.

| Area | Source | State |
|---|---|---|
| Window and events | `crates/yamaar-window/src/win32.rs` (user32/gdi32/kernel32, per-monitor DPI v2, `WM_DPICHANGED`, `StretchDIBits` present) | IMPLEMENTED; run **under Wine only** |
| File and folder dialogs | `crates/yamaar-window/src/win32_dialog.rs` (`IFileOpenDialog`, `IFileSaveDialog`), PowerShell where they fail | IMPLEMENTED; opened, answered and cancelled **under Wine only** |
| No console window | `yamaar_gui.rs` (`windows_subsystem`), `yamaar_core::process::quiet` for helper programs | IMPLEMENTED; not seen on Windows |
| Audio output/input | `crates/yamaar-audio-io/src/wasapi.rs` (shared mode), `winmm.rs` (fallback), joined by `windows.rs`; `relay.rs` keeps an output going over a reset, sleep or a format change | WRITTEN; played and recorded **under Wine only**, resets injected; no ASIO, no exclusive mode |
| Audio devices | `mmdevice.rs`, `win_devices.rs`: discovery and identity through the MMDevice API ([AUDIO-DEVICES.md](../architecture/AUDIO-DEVICES.md)) | WRITTEN; run **under Wine only** |
| MIDI | `crates/yamaar-midi-io/src/winmm_midi.rs` | WRITTEN, linked; no MIDI device was ever there |
| Memory-size query | `crates/yamaar-core/src/capacity_sys.rs` (`GlobalMemoryStatusEx`) | run **under Wine only** |
| Plug-in hosting (VST3 in worker processes, `HWND` windows) | `yamaar-plugin-host/src/{dl,window/win32,vst3/native}.rs`, `yamaar-plugin-worker/src/sys_windows.rs`, `yamaar-shm/src/map_windows.rs` | IMPLEMENTED; its tests and 14 third-party plug-ins ran **under Wine only**, never on Windows. The program says it is experimental. [PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md), *Windows* |
| Win32 message-pump re-entrancy | `crates/yamaar-window/tests/win32_reentrancy_audit.rs` reads the **source text** of `win32.rs`; it is not a runtime test | audit only |

## What a person on Windows should do first

Prerequisites: rustup with the MSVC host, Visual Studio Build Tools (Desktop development with C++), about 12 GB free disk. Then follow [../testing/EXTERNAL-VERIFICATION.md](../testing/EXTERNAL-VERIFICATION.md): `powershell -ExecutionPolicy Bypass -File scripts\verify_external.ps1` (never executed; written without a PowerShell to test it, so it may need adjustment). Manual checks (window launch, resize, DPI change between monitors, audio hardware, device loss) are listed there. Send the whole `evidence-*` folder back unedited.

## Plug-ins

* 64-bit VST3 plug-ins from `%CommonProgramFiles%\VST3` and `%LOCALAPPDATA%\Programs\Common\VST3`, or folders added in the Plug-in Manager. `YAMAAR_VST3_FOLDERS` replaces the first two.
* `yamaar-plugin-worker.exe` has to lie beside `yamaar-gui.exe`, from the same build: `cargo build --release -p yamaar-app -p yamaar-plugin-worker`.
* A crash is reported as `exception 0x...`; `0xC0000005` is an access violation.
* A plug-in that is loaded cannot be overwritten; installers move the old file away first, and **Rescan All** then takes the new one.

## Packaging

No installer, signing or notarisation exists; [../development/RELEASE-PROCESS.md](../development/RELEASE-PROCESS.md) is guidance only.
