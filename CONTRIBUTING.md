# Contributing

No licence has been chosen for this repository yet ([docs/legal/LICENSE-DECISION.md](docs/legal/LICENSE-DECISION.md)); contributions need the owner's agreement on terms first.

## Before you start

Read [AGENTS.md](AGENTS.md) (rules apply to humans too), [docs/architecture/OVERVIEW.md](docs/architecture/OVERVIEW.md), [docs/development/CODE-STYLE.md](docs/development/CODE-STYLE.md) and [docs/development/ADDING-FEATURES.md](docs/development/ADDING-FEATURES.md).

## Change workflow

1. Reproduce the problem or write the failing test first.
2. Make the smallest coherent change in the right crate. No unrelated clean-up, no formatting churn.
3. No new dependencies; Rust only; no `unsafe` outside the platform modules.
4. Tests at the right layer; never weaken or delete an assertion.
5. `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` clean; run the relevant tests (`xvfb-run -a` for X11 ones) and the workspace tests if you can; say exactly what you ran.
6. Update the affected documentation and add a `CHANGELOG.md` line. Mark anything you could not run on its platform as UNVERIFIED.
7. Format changes, routing semantics, ownership of project state, plug-in protocol or shared-memory layout need an ADR in [docs/decisions/](docs/decisions/README.md) first.

## Reporting problems

Include OS, `rustc --version`, the command, the full output and, if relevant, a minimal project file. For GUI problems add `YAMAAR_LOG=debug` output and a `--studio-screenshot`. See [docs/development/TROUBLESHOOTING.md](docs/development/TROUBLESHOOTING.md).
