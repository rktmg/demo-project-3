# YamAarStudio

A digital audio workstation written in Rust. One Cargo workspace of 24 crates, **no third-party crates**: window layer, software renderer, UI toolkit, audio and MIDI engine, project format, edit/undo layer, audio decoders, and plug-in hosting (VST3 and LV2 on Linux; VST3 on Windows and VST3 and Audio Units on macOS are written but not verified on those systems).

**Status: development checkpoint, not production-ready.** Built, run and tested completely on **Linux x86_64 only** (headless, Xvfb). The Windows version was built on Linux and ran under Wine only; macOS code is type-checked only. No real audio hardware has been tested; third-party plug-ins only in limited Linux runs without a screen or sound card (see docs/architecture/PLUGIN-HOST.md). Details: [docs/testing/VERIFICATION.md](docs/testing/VERIFICATION.md).

## Two workflows

* **Studio Mode**: linear arrangement with a mixer strip per track.
* **Beat Station**: patterns and a Channel Rack inside Studio, routed to Mixer Inserts: [docs/user-guide/BEAT-STATION.md](docs/user-guide/BEAT-STATION.md).

Switching modes keeps all project data. Older project files (v1 to v22) open; they are upgraded only after you confirm a second Save, and the original is kept.

## Build and run (Linux, verified)

```sh
cargo build --release -p yamaar-app -p yamaar-plugin-worker   # yamaar, yamaar-gui and the plug-in worker
./target/release/yamaar-gui --write-sample-project sample.yamaarproject
./target/release/yamaar-gui sample.yamaarproject    # needs X11
./target/release/yamaar render sample.yamaarproject out.wav
./target/release/yamaar devices
```

The GUI binary is named `yamaar-gui` (hyphen). Requirements (Rust toolchain, X11, ALSA, a TrueType font, about 25 GB for a full build): [docs/getting-started/REQUIREMENTS.md](docs/getting-started/REQUIREMENTS.md), [BUILD.md](docs/getting-started/BUILD.md), [FIRST-RUN.md](docs/getting-started/FIRST-RUN.md).

## Test

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
xvfb-run -a cargo test --workspace
```
Recorded Linux result: 2182 passed, 0 failed, 1 ignored (Campaign 11.1). See [docs/testing/TESTING-GUIDE.md](docs/testing/TESTING-GUIDE.md).

## Documentation

Start at [docs/README.md](docs/README.md). Agents: [AGENTS.md](AGENTS.md). Product intent: [VISION.md](VISION.md). Contributing: [CONTRIBUTING.md](CONTRIBUTING.md). History: [CHANGELOG.md](CHANGELOG.md).

## Licence

The workspace metadata says `LicenseRef-Proprietary`, which is a **placeholder**; there is no `LICENSE` file and no licence has been chosen. Do not assume any rights. See [docs/legal/DEPENDENCIES.md](docs/legal/DEPENDENCIES.md) and [docs/legal/LICENSE-DECISION.md](docs/legal/LICENSE-DECISION.md).
