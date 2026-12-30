# Adding a feature

Follow the layers; touch the smallest set of crates. Always read [../architecture/OVERVIEW.md](../architecture/OVERVIEW.md) and [../architecture/PROJECT-MANAGER.md](../architecture/PROJECT-MANAGER.md) first, and [../../AGENTS.md](../../AGENTS.md) if you are an automated agent.

## Checklist

1. **Decide the data.** Does the feature persist something? If yes: field on the model type in `yamaar-model` (with `raw` preservation), validation rule, and a decision on the format version. A change to what a version means needs an ADR in `docs/decisions/` and golden fixtures; adding an optional key that older files lack is the usual shape. Never silently rewrite legacy files.
2. **Add the command.** A `ProjectCommand` variant in `crates/yamaar-edit/src/manager.rs` with its inverse (an `Inverse` variant or a `Delta`, both private to `manager.rs`), its validation, and coverage in `manager/derive.rs` so the gesture boundary can derive it. Tests in `crates/yamaar-edit/tests/manager.rs`.
3. **Sound.** If it changes audio, extend `yamaar-engine` (`offline/build.rs` builds the renderer from the project). Keep the callback allocation-free; add a parity test between offline and live (`crates/yamaar-tests/tests/manager_snapshot_parity.rs` style). Parameter-only changes may use `MixValues`.
4. **UI.** A screen or handler in `yamaar-ui` (`app/*.rs`, drawing in the screen's file). The UI must not import engine crates; communicate through `StudioApp` request lists served by `yamaar-app`'s shell.
5. **Glue.** `yamaar-app/src/project_view/*` converts between the project and the UI model; `studio_shell/*` handles files, devices, engine.
6. **Tests.** Unit tests in the crate; headless GUI tests in `yamaar-gui-tests` (scripted input through the real shell); render tests in `yamaar-tests`; a fixture if the format changed.
7. **Docs.** Update the subsystem page under `docs/architecture/`, the user guide page, `docs/status/IMPLEMENTATION-STATUS.md`, and add a `CHANGELOG.md` entry. Record unverified parts as UNVERIFIED.
8. **Run:** the narrow tests, then `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, then the workspace tests as far as your machine allows; report exactly what was run.

## Things that need an ADR first

Changing routing semantics (`routing.rs`, lanes, deletion rules), the project format, the plug-in protocol (`YPW1`), the shared-memory layout (`YAS1`), or ownership of project state.

## Plug-in hosting changes

Protocol or layout changes bump the matching `VERSION` constant (`yamaar_plugin_sandbox::protocol::VERSION` for the plug-in protocol, `yamaar_shm::link::VERSION` for the shared-memory audio link) and need hostile-input tests (`yamaar-plugin-sandbox/tests`, `yamaar-shm/tests/hostile.rs`). The build identity needs no bump: it is computed from the worker's sources. If the worker gains a dependency, add the crate to `WORKER_CRATES` in `yamaar-plugin-sandbox/build.rs` (a test says so).

**A new format or system.** Everything above `yamaar-plugin-host` works with `HostedInstance`, `EditorSource` and the table in `yamaar_core::plugin_formats`; nothing else may ask which format a plug-in has.

1. Implement `HostedInstance` (`hosted.rs` lists the rules every format keeps: no allocation in `process`, silence instead of invalid audio, normalised values, ids that never change) and, for a window, `EditorSource` / `EditorView`. `io.rs` has the channel mapping, note tracking and message ring; What makes a plug-in unusable is said in the error text, before its code runs where that is possible.
2. Add the format to `Format`, to `Os::formats` and `Os::support`, with its folders. Set `Evidence` to what was really done; it changes what the user is told. Raising it needs a record in [../architecture/PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md).
3. Dispatch it in `hosted::open_class` and `scan::scan_bundle`. Teach `find_bundles` in `yamaar-plugin-sandbox` only if a bundle of that extension may hold no plug-in.
4. Code for one system lives in `dl.rs`, `window/`, `mac/`, `yamaar-shm/src/map_*.rs` and the worker's `sys*.rs`. These, and the format modules, are the only places with `unsafe`; `dependency_guard.rs` checks the worker, the sandbox, the engine and `yamaar-shm`.
5. Write a fixture in `yamaar-test-plugins` and run it through the worker, not only in-process. For an interface that does not exist on the test machine, test the host's logic against a stand-in (`au/fake.rs`) and say so.
