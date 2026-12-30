# Roadmap

Everything here is **PLANNED or open**: it is derived from limitations, ADRs and evidence reports in this repository. There are no dates and no commitments. Nothing is promised by being listed.

## Architecture

1. Optional clean-up: turn the view gestures that still go through `derive` into typed commands of their own (ADR-0012). There is one owner and one copy of the project already (ADR-0029).
2. Bring the stale crate-level source comments in line with the code (list in [DOCUMENTATION-AUDIT.md](DOCUMENTATION-AUDIT.md)); comments only, no behaviour change.

## Verification (needs people and machines this project did not have)

5. Native build, link, window launch and runtime tests on Windows 10/11 and macOS (Apple Silicon and Intel): [../testing/EXTERNAL-VERIFICATION.md](../testing/EXTERNAL-VERIFICATION.md).
6. Real audio hardware: playback, recording, device loss. Real MIDI hardware.
7. Plug-ins on the systems and with the people this project did not have: VST3 on Windows, VST3 and Audio Units on macOS, commercial plug-ins, windows used by a person. Real VST3 and LV2 plug-ins have run headless on Linux.
8. Re-run `cargo audit` and `cargo deny check`; bare-metal benchmark numbers.
9. Confirm or discard the older "CI runs succeeded" claim by running the three workflows and keeping logs.

## Platform ports

10. Plug-in hosting proven at run time on Windows and macOS (written; see [../architecture/PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md)), including the fixed-size check on macOS (ADR-0014, ADR-0015) and the wake-up between the processes there (`yamaar-shm/tests/wake.rs`).
11. Possible additional audio back-ends (WASAPI exclusive mode). ASIO is excluded unless a proprietary licence exists.

## Codec gaps (from the codec status record)

12. HE-AAC (SBR/PS) decoding; unverified AAC/MP3/ALAC variants.

## Release

13. Choose the project licence (owner decision) and add the licence text.
14. Legal review of VST3 interface provenance and trademark wording.
15. Installers, code signing, notarisation: [../development/RELEASE-PROCESS.md](../development/RELEASE-PROCESS.md).
16. Pin the toolchain with `rust-toolchain.toml`.
17. Clean up temp directories leaked by tests.

See [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md).
