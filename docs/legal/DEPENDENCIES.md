# Dependencies, licences and notices

This page records facts. It makes **no legal conclusion** and does not choose a project licence.

## Third-party code

* `Cargo.lock` lists exactly the 24 `yamaar-*` workspace crates (`publish = false`). There is **no registry or git dependency** and no vendored third-party source. Check: `grep -c '^name = ' Cargo.lock` prints 24, and `grep -A1 '^name = ' Cargo.lock` shows only `yamaar-*` names. `crates/yamaar-plugin-sandbox/tests/dependency_guard.rs` and `crates/yamaar-gui-tests/tests/architecture.rs` assert that only workspace crates are dependencies.
* Operating-system libraries are loaded or linked at run time and are **not shipped**: ALSA (`libasound.so.2`, `dlopen`), PulseAudio (`libpulse.so.0`) and JACK (`libjack.so.0`), both optional, and X11 (`libX11.so.6`, `dlopen`) on Linux; WASAPI, WinMM and Win32 on Windows; AudioToolbox, CoreAudio, CoreMIDI, Cocoa and related frameworks on macOS. Each crate that does this declares the functions it needs through its own `extern "C"` blocks.
* The Rust toolchain and standard library are used to build; the Rust Project states dual licensing under Apache-2.0 or MIT. The standard library's own third-party notices were not read here (**UNVERIFIED**).
* Fonts: **Inter 4.0** Regular and Bold are bundled, unmodified, in `crates/yamaar-gfx/assets/fonts/` and embedded in the programs that draw the interface. Copyright (c) 2016 The Inter Project Authors, SIL Open Font License 1.1 (`Inter-OFL-1.1.txt` beside the fonts). The owner approved this on 2026-12-24. What was checked and what a release must include: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). This is not a crate: `Cargo.lock` is unchanged.
* MP3 and Ogg Vorbis export use the user's own `ffmpeg`; nothing is linked or shipped.

## Rejected or not pursued (policy decisions recorded in earlier campaigns)

| Item | Reason recorded |
|---|---|
| `symphonia` | MPL-2.0, not approved by the owner |
| `shine-rs`, LAME | LGPL, not approved by the owner |
| ASIO SDK | excluded unless a signed proprietary licence exists |
| CLAP, VST2 | not targets |
| egui, Iced, JUCE | not allowed as the main GUI |
| any crate with an unknown licence | rejected by default |

The original "APPROVED/REJECTED dependency" documents grew to hundreds of repeated "still no third-party crate" lines, one per checkpoint; they are preserved in the documentation backup and are replaced by the statements above, which are checkable against `Cargo.lock`.

## Tooling record

`deny.toml` exists (accepts exactly `LicenseRef-Proprietary`; unknown registries and git sources denied). Campaign 11 recorded `cargo audit` (0 vulnerabilities) and `cargo deny check` (all four checks ok) with network access. **Those logs are not in this source tree and neither tool was run in the documentation rebuild: treat the result as a historical claim (UNVERIFIED now).** Re-run both before any release; advisory data changes daily.

## Project licence

Every crate declares `LicenseRef-Proprietary` (workspace `Cargo.toml`). **The repository contains no `LICENSE` file; the identifier is a placeholder, not a licence.** The owner has not chosen one, and no `LICENSE` file was created. See [LICENSE-DECISION.md](LICENSE-DECISION.md).

## VST3 interface provenance

The VST3 binary interface is re-declared in Rust. The facts, open questions and the similarity check script are in [VST3-PROVENANCE.md](VST3-PROVENANCE.md) and `vst3_similarity_check.py`. Legal review is recommended by earlier reports and has not happened; no conclusion is drawn here.

## Notices

[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) is the required-notice file. Its older entries are kept **unchanged** (it is long because it accumulated per-checkpoint entries); the notice for Inter stands first. [LICENSE_AUDIT_REPORT.md](LICENSE_AUDIT_REPORT.md) is the earlier licence audit.
