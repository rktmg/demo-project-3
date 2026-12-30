# Build

All commands run from the repository root (the directory with the workspace `Cargo.toml`). Commands marked **checked** were run on Linux x86_64 with rustc 1.97.0 while writing this document.

## Build everything (checked)

```
cargo build --release --workspace
```

Release builds use `[profile.release] debug = false`. For development use the default debug profile (`cargo build --workspace`).

## Build one thing

```
cargo build --release -p yamaar-app                 # yamaar-gui and yamaar
cargo build --release -p yamaar-plugin-worker       # the worker (needed next to yamaar-gui for any plug-in; build it again whenever you build the application)
```

Binary names come from `[[bin]]` in the manifests: the GUI is **`yamaar-gui`** (source file `crates/yamaar-app/src/bin/yamaar_gui.rs`), so `cargo run --bin yamaar_gui` does **not** work:

```
cargo run --release -p yamaar-app --bin yamaar-gui -- --help        # checked
cargo run --release -p yamaar-app --bin yamaar -- devices           # checked
```

The two programs must come from the same source; see [../architecture/PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md), *Is the worker the right one?* Building needs nothing for plug-ins beyond Rust: no VST3 SDK, no LV2 headers, no Xcode project. On Linux LV2 and VST3 plug-ins are loaded with the system's own loader; their windows need `libX11.so.6` at run time.

## Format, lint, test

```
cargo fmt --all -- --check                                           # checked
cargo clippy --workspace --all-targets -- -D warnings                # the CI gate (.github/workflows/ci.yml)
xvfb-run -a cargo test --workspace --no-fail-fast                    # checked 2026-12-26: 3267 passed, 0 failed, 4 ignored
```

See [../testing/TESTING-GUIDE.md](../testing/TESTING-GUIDE.md) for focused test runs.

## Cross-target type-check

Without installing anything, the Windows and macOS back-ends can be type-checked on Linux through a Cargo feature that exists in `yamaar-window`, `yamaar-audio-io` and `yamaar-midi-io` (checked):

```
cargo check -p yamaar-window -p yamaar-audio-io -p yamaar-midi-io --features check-foreign-backends
```

A whole-workspace check for another target needs that target's standard library. With `rustup`:

```
rustup target add x86_64-pc-windows-msvc aarch64-apple-darwin x86_64-apple-darwin
cargo check --workspace --all-targets --target x86_64-pc-windows-msvc
```

(Campaign 11.1 had no `rustup`; it used `RUSTC_BOOTSTRAP=1 cargo check -Zbuild-std=std,panic_abort --target <triple> --workspace --all-targets --keep-going` with a reconstructed standard-library source and recorded 0 errors and 0 warnings for the three targets. The evidence is in [../testing/evidence/campaign-11-1/PLATFORM_REPORT.md](../testing/evidence/campaign-11-1/PLATFORM_REPORT.md).) A cross-check **does not link or run anything**.

## The Windows version, built on Linux

`scripts/windows_under_wine.sh build` compiles and links `yamaar-gui.exe`, `yamaar.exe` and `yamaar-plugin-worker.exe` with MinGW; `selftest` and `test` run them under Wine ([../testing/TESTING-GUIDE.md](../testing/TESTING-GUIDE.md)). For a release, build on Windows itself with the MSVC toolchain.

## Cargo features

| Feature | Crates | Default | Meaning |
|---|---|---|---|
| `native` | `yamaar-audio-io`, `yamaar-midi-io`, `yamaar-window` | yes | the operating-system back-ends; `--no-default-features` builds only the portable core |
| `check-foreign-backends` | the same three | no | compiles the other operating systems' back-ends for type-checking only (CI use); they cannot link or run elsewhere |

## Build problems

See [../development/TROUBLESHOOTING.md](../development/TROUBLESHOOTING.md) (linker bus error on a full disk, missing font, missing Xvfb, wrong binary name).
