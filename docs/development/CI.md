# Continuous integration (GitHub Actions)

Workflow files: `.github/workflows/ci.yml`, `tests.yml`, `gui-runtime.yml`. **Whether these workflows have ever passed is UNVERIFIED here:** earlier documents cite run IDs as successes, but no logs exist in the source tree. Treat the files below as the definition of what CI is meant to do.

| Workflow | Trigger | Jobs (from the files) |
|---|---|---|
| `ci.yml` | push, manual | `lint`: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, clippy of `yamaar-window`/`yamaar-audio-io`/`yamaar-midi-io` with `--features check-foreign-backends`. `foreign-typecheck`: `cargo check -p yamaar-window -p yamaar-audio-io -p yamaar-midi-io --features check-foreign-backends --locked`. `compile`: release build and `cargo test --workspace --no-run` on a target matrix (Linux, Windows, macOS) |
| `tests.yml` | push, manual | `test` on a matrix of operating systems; Linux runs `xvfb-run -a -s "-screen 0 1600x1000x24" cargo test --workspace --locked --no-fail-fast`; other systems run the workspace tests skipping the `match_original`/`matches_original` pixel-oracle tests and run those separately (informational) |
| `gui-runtime.yml` | nightly 03:17 UTC, manual | builds `yamaar-gui` in release, headless renders on each OS, and on Linux the X11 self-tests under Xvfb. Installs `xvfb libasound2t64 fonts-dejavu-core fonts-inter` |

## Known risks

1. **Fonts:** Inter is embedded, so the pictures no longer depend on the runner. Of the tests that the separate informational step names, one is left (`bpm_lcd_matches_original_layout`); the others compare with approved drawings and run in the main step. That they pass on Windows and macOS is UNVERIFIED.
2. **No sound hardware** on hosted runners: only software and ALSA `null` back-ends are exercised.
3. **Runner labels and package names move** (`ubuntu-latest`, `libasound2t64` is the Ubuntu 24.04 name).
4. **Actions are pinned to major tags, not commit SHAs;** pin them before relying on CI for releases.
5. **No `rust-toolchain.toml`:** jobs use the latest stable; a toolchain bump can add clippy lints and break `-D warnings`.
6. **Not testable on hosted runners:** real audio output and latency, device hot-plug, mixed-DPI monitors, IME, trackpad gestures, Wayland, third-party plug-in hosting, installers and signing.

## Run the Linux jobs locally

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --workspace --locked && cargo test --workspace --no-run --locked
xvfb-run -a -s "-screen 0 1600x1000x24" cargo test --workspace --locked --no-fail-fast
xvfb-run -a ./target/release/yamaar-gui --selftest out.png
```
(`--selftest` and `--studio-selftest` exist in `yamaar-gui`; see [../getting-started/FIRST-RUN.md](../getting-started/FIRST-RUN.md).)
