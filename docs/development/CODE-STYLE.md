# Code style and rules

These are the conventions the repository's configuration and tests actually enforce, plus the habits of the existing code. Nothing here is aspirational.

## Enforced by tools

| Rule | Where |
|---|---|
| `cargo fmt --all -- --check` clean | CI job `lint` (`.github/workflows/ci.yml`) |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` clean | CI job `lint`; clippy thresholds in `clippy.toml` (`too-many-arguments-threshold = 12`, `type-complexity-threshold = 400`); a few deliberate allows in the workspace `[workspace.lints.clippy]` table of `Cargo.toml` |
| No `unsafe` unless the crate opts in | workspace `unsafe_code = "forbid"`; platform crates set `deny` and `allow` only in named modules; `yamaar-gfx` and `yamaar-ui` forbid it in the crate |
| Only workspace crates as dependencies; GUI crates must not depend on engine/device crates; protected audio crates must not depend on the GUI | `crates/yamaar-gui-tests/tests/architecture.rs`, `crates/yamaar-plugin-sandbox/tests/dependency_guard.rs` |
| No third-party crate | `Cargo.lock`, `deny.toml` |
| No allocation or blocking lock on the audio thread | [../architecture/AUDIO-ENGINE.md](../architecture/AUDIO-ENGINE.md) |

## Habits of the code base

* **Standard library only.** New functionality is written in-house or not at all. System libraries are loaded with `dlopen` or declared in the crate's own `extern "C"` blocks, inside a platform module.
* **Errors:** `YamAarResult<T>` / `YamAarError` from `yamaar-core`; the edit layer uses `CommandError`. Library code does not panic on file contents (hostile-input tests exist for the project, plug-in protocol and shared memory).
* **Doc comments say what is verified.** Files carry `STATUS:` headers saying IMPLEMENTED, WRITTEN (type-checked only) or NOT TESTED. Keep that honesty; update the header when behaviour changes.
* **Round-trip fidelity:** model types keep `raw`; write only changed keys.
* **Typed commands** for user edits; never a `&mut Project` in production code.
* **Large files are split by area** (the last clean-up commit split oversized files); UI code is organised under `app/*.rs`.
* **Tests live with their level:** unit tests in the crate, integration tests in `tests/`.
* **No logging in real-time paths;** use `yamaar_core::diag` elsewhere.
* **Naming:** crates `yamaar-*`; binaries `yamaar`, `yamaar-gui`, `yamaar-plugin-*`; project extension `.yamaarproject`.

## Error handling

* `yamaar_core::YamAarError` has four variants: `Parse`, `Invalid`, `Io`, `Unsupported` (project, media and model code). `yamaar_window::WindowError` has `Unavailable`, `Failed`, `Unsupported` and `Context(Box<ErrorContext>)`; the context adds subsystem, platform back-end and operation (`err.in_op("...")`).
* Problems that must not stop the application (no audio device, project load failure, fullscreen refused) become a one-line status notice and a log line; they never panic.
* Library code returns `Result`; `unwrap`/`expect` only on invariants documented next to the call.
* FFI callbacks never unwind into the operating system: the Cocoa callback uses `catch_unwind`; Rust `extern "C"` functions abort on panic.
* Real-time audio code reports nothing: it counts (xruns, dropped commands) in atomics that non-real-time code reads and logs.

## Do not

* Add a dependency, change project format version meaning, weaken an assertion, or delete a test to make something pass.
* Add `allow(...)` to silence a lint without a reason comment.
* Write to files in the repository from tests (use temp directories and remove them).
* Make unverified claims in comments or docs (platform, hardware, plug-in compatibility).
