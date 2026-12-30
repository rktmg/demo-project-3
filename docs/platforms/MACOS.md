# macOS

**Status: PARTIALLY IMPLEMENTED; UNVERIFIED at runtime.** Type-checked for `aarch64-apple-darwin` and `x86_64-apple-darwin` (0 errors, 0 warnings in the recorded Campaign 11.1 cross-check). Never built natively, linked or run per any log in this repository. Earlier claims of GitHub-runner results and an owner run on an Intel Mac have no logs here and are recorded as **UNVERIFIED historical claims**.

| Area | Source | State |
|---|---|---|
| Window | `crates/yamaar-window/src/cocoa.rs` (AppKit via `libobjc`; `backingScaleFactor`; `windowDidResize:` redraw while dragging; `toggleFullScreen:`) | WRITTEN, type-checked |
| Audio | `crates/yamaar-audio-io/src/coreaudio.rs` (AudioQueue) with the lock-free `Handoff` ring in `handoff.rs` (ring logic unit-tested on Linux) and `watchdog.rs` for a queue that stalls | WRITTEN, type-checked |
| Audio devices | `coreaudio.rs`, `mac_devices.rs`: discovery through CoreAudio, choice by device UID ([AUDIO-DEVICES.md](../architecture/AUDIO-DEVICES.md)) | WRITTEN, type-checked; the reading of the answers is unit-tested on Linux against a stand-in; `tests/mac_devices_native.rs` waits for a Mac |
| MIDI | `crates/yamaar-midi-io/src/coremidi.rs` | WRITTEN, type-checked |
| Memory-size query | `crates/yamaar-core/src/capacity_sys.rs` (`sysctlbyname`) | WRITTEN, never compiled natively |
| Shared memory (S-5, ADR-0015) | `crates/yamaar-shm`: `shm_open` with a fixed-size verification; the macOS-only runtime test `macos_block_is_fixed_size_and_a_worker_open_sees_the_same_length` has **never run** | WRITTEN |
| Plug-in hosting (VST3 and Audio Units version 2 in worker processes, `NSView` windows) | `yamaar-plugin-host/src/{mac,au,window/cocoa.rs,vst3/native.rs}`, `yamaar-plugin-worker` | WRITTEN, type-checked for both processors, **never linked or run**; the Audio Unit host's logic, with the notes a unit plays itself, is unit-tested on Linux against a stand-in. The program says it is experimental. [PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md), *macOS* |
| Recording permission | an `.app` bundle would need `NSMicrophoneUsageDescription` | no bundle exists |

## What a person on a Mac should do first

`xcode-select --install`, install rustup (stable), then `scripts/verify_external.sh` (about 10 minutes with `--quick`), and the manual window/hardware/plug-in steps in [../testing/EXTERNAL-VERIFICATION.md](../testing/EXTERNAL-VERIFICATION.md). The Intel build was only ever cross-compiled. For the macOS-specific resize and cursor differences, the old notes said AppKit resizes from the window edge so the application shows no edge cursor there (**UNVERIFIED**).

## Plug-ins

* VST3 from `/Library/Audio/Plug-Ins/VST3` and `~/Library/Audio/Plug-Ins/VST3`, Audio Units (version 2, `.component`) from the `Components` folders beside them. `YAMAAR_VST3_FOLDERS` / `YAMAAR_AU_FOLDERS` replace them.
* An Apple Silicon build loads plug-ins that hold Apple Silicon code (universal ones do), an Intel build those with Intel code. An Intel-only plug-in on Apple Silicon is refused with that reason; an Intel build of both programs under Rosetta would load it.
* `yamaar-plugin-worker` has to lie beside `yamaar-gui`, from the same build. What a signed release needs (entitlements, layout, order of signing) is in [../development/RELEASE-PROCESS.md](../development/RELEASE-PROCESS.md); a local build needs none of it.
* From macOS 14.4 on the two programs wake each other through the system's shared futex; on older versions they poll (see [../architecture/PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md), *macOS*).

## Packaging

No `.app`, signing or notarisation exists; see [../development/RELEASE-PROCESS.md](../development/RELEASE-PROCESS.md) (guidance only).
