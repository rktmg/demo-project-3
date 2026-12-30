# ADR-0009: Init Mode (`creationMode`)

Status: Accepted (specification written in Campaign 6; the earlier documents fixed only "stored in the project, defaults only,
never read by switching / playback / routing" and left every default undefined, which is why it was not built before).

## Specification

1. **Storage.** The project root key `creationMode`, value `"studio"` or `"beatLab"`. **Absent = Studio.** Studio is stored as no key
   at all, so every file written before this ADR reads as Studio and is byte-for-byte unchanged by load / save, and choosing
   Studio again gives the exact earlier file. A value this build does not know reads as Studio and is left exactly as it is.
   The format version stays 22 (an additive optional root key, kept by every older reader in `raw`).
2. **Change.** Only by the typed command `SetCreationMode { mode }` (one exact undo step).
3. **Consumers.** Only creation commands. Today that is one rule: "New Project" (the File menu and the Dashboard button) starts from
   `default_template(mode)` of the open project's mode: Studio -> "Empty Project", Beat Lab -> "Beat Making". With no project open
   the mode is Studio. An explicitly chosen template always wins.
4. **Never consumers.** Workspace switching, playback, rendering, routing, export, the engine, the mixer. This is enforced by
   `yamaar-tests/tests/init_mode_isolation.rs`, which scans every crate's source and fails if any file outside the allowed list
   mentions the key, and which also checks that changing the mode changes no track, clip, setting or routing report.
5. **Out of scope (not specified, so not built):** a user-facing control that sets the mode. The command exists and is tested; the
   product owner has not said where the control lives (Project settings, the New Project dialog, ...). Until that is decided the mode
   can be set by the command or by a project file.

## Current verified behaviour
`yamaar-model/src/creation.rs`, `SetCreationMode` in `yamaar-edit`, `default_new_template` in `yamaar-ui/src/app/dashboard_ui.rs`;
tests: model `creation::tests`, `init_mode_isolation.rs`, `init_mode_shell.rs`, `p2_migration.rs` (key survives migration).
