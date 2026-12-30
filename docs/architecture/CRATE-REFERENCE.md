# Crate reference

All 24 workspace members under `crates/`. Line counts are non-test `src/` lines at the time of writing (measured with `wc -l`); the "Depends on" column lists **workspace** dependencies from each `Cargo.toml` `[dependencies]` section. There are no third-party dependencies anywhere.

| Crate | Lines | Responsibility | Depends on | Unsafe policy | Own tests (`.rs` files under `tests/`, recursive) |
|---|---:|---|---|---|---|
| `yamaar-core` | 949 | ordered value tree (`Value`, `Obj`), ids, time/beat types, units, errors (`YamAarError`), limits, `capacity` (memory size query, `capacity_sys.rs`), `diag` (the `YAMAAR_LOG` logger) | none | `deny` (one platform module) | in `src` |
| `yamaar-model` | 7684 | the in-memory `Project`, tracks, clips, effects, sends, inserts, lanes, routing, rack, patterns, validation, undo | core | forbid (workspace) | 2 files |
| `yamaar-edit` | 2538 | `ProjectManager`, `ProjectCommand`, `History`, gesture derivation | core, model | forbid | 2 files |
| `yamaar-project` | 1208 | JSON, read/write, migration v1→v22, atomic save, backup, quarantine, recovery codec | core, model | forbid | 2 files |
| `yamaar-fxparams` | 439 | parameter tables of effects, shared by DSP and editors | none | forbid | in `src` |
| `yamaar-dsp` | 3910 | EQ, compressor, reverb, delay, drums, tune, loudness, resampler, spectrum | core, fxparams | forbid | 3 files |
| `yamaar-media` | 10761 | audio containers and **decoders** written from public specifications (WAV, AIFF, FLAC, MP3, AAC-LC, Ogg Vorbis, ALAC, CAF, AU); writers for WAV, AIFF, FLAC, CAF and AU. No MP3/Ogg encoder exists in the crate (see [AUDIO-ENGINE.md](AUDIO-ENGINE.md)) | core | forbid | 10 files |
| `yamaar-midi` | 1940 | Standard MIDI File reader/writer, note maths | core | forbid | 2 files |
| `yamaar-engine` | 12059 | offline/live renderer, mix graph, automation, PDC, rack playback, export, recording, freeze | core, model, dsp, media | forbid | 6 files |
| `yamaar-audio-io` | 11952 | devices and streams (Linux: PulseAudio/PipeWire, JACK, ALSA; Windows: WASAPI, WinMM; macOS: AudioQueue), `LiveEngine` callback, transport, capture | core, model, engine, media | deny (platform modules) | 4 files |
| `yamaar-midi-io` | 1991 | live MIDI devices (ALSA raw MIDI, WinMM, CoreMIDI), note bookkeeping | none | deny (platform modules) | in `src` |
| `yamaar-window` | 4071 | native windows: X11, Win32, Cocoa | core | deny (platform modules) | 1 file |
| `yamaar-gfx` | 3438 | software renderer, fonts, PNG | core | **forbid** (crate attribute) | in `src` |
| `yamaar-ui` | 59236 | toolkit and all screens | core, gfx, fxparams, model, edit, midi | **forbid** (crate attribute) | in `src` (headless tests live in `yamaar-gui-tests`) |
| `yamaar-app` | 16421 | binaries `yamaar` and `yamaar-gui`; the shell connecting UI, project and engine | core, model, edit, midi, dsp, project, engine, ui, gfx, window, audio-io, midi-io, media, fxparams, plugin-engine | forbid | 26 files |
| `yamaar-plugin-host` | 14924 | VST3, LV2 and Audio Unit hosting from scratch | core, midi | deny (ABI) | 13 files |
| `yamaar-plugin-sandbox` | 3180 | isolation protocol, scan, store; binary `yamaar-plugin-scan` | core, project | forbid | 3 files |
| `yamaar-plugin-worker` | 1410 | child process hosting plug-ins | plugin-host, plugin-sandbox, shm | deny | 6 files |
| `yamaar-shm` | 1481 | shared memory and the audio link | none | deny | 5 files |
| `yamaar-plugin-engine` | 5448 | plug-ins in the mixer; binary `yamaar-plugin-run` | core, model, project, engine, media, plugin-host, plugin-sandbox, shm | deny | 22 files |
| `yamaar-test-plugins` | 3370 | **test fixtures**: a VST3 module and an LV2 bundle written without an SDK | none | allow (test only) | none |
| `yamaar-test-x11` | 301 | **test support**: private Xvfb harness and pixel probe | none | allow (test only) | 1 file |
| `yamaar-tests` | 1 | **tests only**: integration, compatibility, DSP, mixer, render and real-time tests | core, model, project, dsp, engine, media, audio-io, edit | allow (test only) | 44 files |
| `yamaar-gui-tests` | 52 | **tests only**: headless GUI, architecture and golden-image tests | many | allow (test only) | 180 files |

Workspace lints (`Cargo.toml`): `unsafe_code = "forbid"`; crates that need operating-system calls opt in with `unsafe_code = "deny"` in their own `[lints]` table and allow it only in named platform modules. `crates/yamaar-gui-tests/tests/architecture.rs` checks the dependency edges and where `unsafe` may appear.

## Dependency picture

```
core <- model <- edit <- ui <- app
core <- model <- project <- plugin-sandbox
core <- gfx <- ui          window <- app
core, fxparams <- dsp ; dsp, media, model <- engine <- audio-io <- app
engine, plugin-host, plugin-sandbox, shm <- plugin-engine <- app
```
(`<-` reads "is used by". `yamaar-ui` has no edge to `engine`, `audio-io`, `dsp` or `media`.)

## Where to put new code

| New thing | Crate |
|---|---|
| a new persisted field or rule | `yamaar-model` (+ `yamaar-project` migration/inventory if the format changes) |
| a new user edit | `yamaar-edit` (`ProjectCommand`), then UI in `yamaar-ui` |
| a new effect | `yamaar-dsp` + `yamaar-fxparams` + engine hook + UI editor |
| a new screen or widget | `yamaar-ui` |
| a new device back-end | `yamaar-audio-io` / `yamaar-midi-io` platform module |
| anything that talks to both UI and engine | `yamaar-app` |

See [OVERVIEW.md](OVERVIEW.md) and [../development/ADDING-FEATURES.md](../development/ADDING-FEATURES.md).
