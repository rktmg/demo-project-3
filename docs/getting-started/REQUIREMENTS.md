# Requirements

What you need to build, run and test YamAarStudio. Every statement here was checked against the repository configuration or by running the command on the Linux development machine (see [testing/VERIFICATION.md](../testing/VERIFICATION.md) for what that covers).

## Toolchain

| Item | Requirement | Source of the statement |
|---|---|---|
| Rust | stable toolchain; **rustc 1.97.0** was used for every recorded result | `rustc -V` in the platform evidence; there is **no** `rust-toolchain.toml`, so any newer stable may behave differently |
| Edition | 2021 | `[workspace.package]` in `Cargo.toml` |
| Third-party crates | **none**: `Cargo.lock` lists only the 24 `yamaar-*` workspace crates, so no network is needed to build | `Cargo.lock`, `deny.toml` |
| Unsafe code | forbidden by default by the workspace lint `unsafe_code = "forbid"`; crates that call operating-system APIs opt in explicitly (see [architecture/CRATE-REFERENCE.md](../architecture/CRATE-REFERENCE.md)) | `Cargo.toml`, each crate's `[lints]` |

## Linux (the only platform with native evidence)

| Item | Needed for | Notes |
|---|---|---|
| `libX11.so.6` | opening the GUI window | loaded at run time with `dlopen` (`yamaar-window/src/x11.rs`); not needed to *build* |
| `libpulse.so.0`, `libjack.so.0` | the sound server (PulseAudio, PipeWire) or JACK, when one runs | optional, loaded at run time |
| `libasound.so.2` | real sound output/input and MIDI | loaded at run time with `dlopen` (`yamaar-audio-io/src/alsa.rs`); not needed to build. Without it a sound server or JACK is still used; with none of the three, `yamaar devices` ends with an error and the application runs without sound |
| `Xvfb` | the X11 window and editor tests | `xvfb-run -a cargo test ...`; the test harness is `crates/yamaar-test-x11`. Without Xvfb those tests **fail** unless `YAMAAR_ALLOW_NO_XVFB=1` is set |
| Disk | debug build plus test run | the debug `target/` directory reached about 18 to 21 GB on the development machine; keep **at least 25 GB** free. A full disk makes the linker crash with a bus error. The test suite also leaves temporary directories in `/tmp` (see [status/KNOWN-LIMITATIONS.md](../status/KNOWN-LIMITATIONS.md)) |
| CPU/time | full test run | 413 s for the whole workspace on a 2-vCPU virtual machine (`platform-evidence-linux-x86_64.md`) |

## Windows and macOS

The source for the Win32, Cocoa, WinMM, CoreAudio and CoreMIDI back-ends exists and **type-checks** (Windows MSVC, macOS aarch64, macOS x86_64). Nothing was built, linked or run natively. See [platforms/WINDOWS.md](../platforms/WINDOWS.md) and [platforms/MACOS.md](../platforms/MACOS.md).

## Optional

* Third-party plug-ins, only to run the opt-in compatibility tests ([../testing/TESTING-GUIDE.md](../testing/TESTING-GUIDE.md)). Results so far: [../architecture/PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md), *Recorded third-party runs*.
* A real sound card, only for the manual hardware check in [testing/EXTERNAL-VERIFICATION.md](../testing/EXTERNAL-VERIFICATION.md).
