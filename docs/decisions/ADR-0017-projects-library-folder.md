# ADR-0017: Projects library folder (C-b)

Status: Accepted (Dashboard remediation, Phase C-b)

## Context
The Dashboard remediation report's items A-K never defined a scope for "C-b"; it originated as an unapproved option
proposed during the earlier remediation pass (a persisted, user-chosen folder that the Dashboard scans for projects,
alongside the existing Phase E split between Browser Recent — history only — and Dashboard "discovered" projects,
which today come only from the immediate parent folders of recently opened projects, one level deep,
non-recursive (`unlisted_projects` in `crates/yamaar-app/src/browser_source.rs`)).

The JUCE reference was checked for a parity obligation before building anything: `ProjectStore::getProjectsDirectory()`
(`juce-yamaarstudio`) returns a single fixed `userApplicationDataDirectory/YamAarStudio/Projects` folder with only a
test override — there is no user-configurable library in the original. Implementing C-b is therefore a **Rust-only
enhancement**, not a parity gap, and does not change any JUCE-matching behaviour.

## Decision
1. A user may choose one folder — the "Projects library" — in Dashboard Settings. It is persisted (tag `L` in the
   Browser's settings file, `crates/yamaar-app/src/browser_source.rs`) and read back across restarts.
2. `yamaar_ui::browser::BrowserSource` gained `library_root() -> Option<String>` and `set_library_root(Option<&str>)`,
   both default-no-op so existing hosts/builds without a library compile and behave unchanged. `FsSource` is the only
   implementation that stores a value; `Composite` forwards to its host or returns `None`/no-op without one.
3. Discovery (`discovered_projects`) now returns the existing sibling-folder scan **plus** a non-recursive,
   `.yamaarproject`-only scan of the library folder (`library_projects`), deduplicated against both the recent list
   and the sibling results. A missing or unreadable library folder yields an empty scan, never an error or a panic.
4. Browser Recent (`recent_projects`) is **not** changed by this feature in any way: it stays history-only, exactly
   the Phase E invariant. The library folder only ever feeds the Dashboard's "discovered" side (`dashboard.recent`,
   which despite its name is the deduplicated recent+discovered list the Home page shows, and `dashboard.all_projects`,
   the Open Project list) — both already use `dashboard_projects()`, which chains the two sources.
5. Dashboard Settings shows the chosen path (or a "Not set" explanation) and two buttons: "Choose..." (a folder
   dialog, following the existing `AddSampleFolder` dialog pattern: `DashDialog::ChooseLibraryFolder` →
   `DialogFor::ChooseLibraryFolder` → `set_library_root_for_dashboard`) and "Clear" (always enabled, a no-op when
   already unset, following the existing "Remove last folder" pattern of reporting nothing to do rather than
   disabling the button).
6. No project-format change: this is Browser/Dashboard presentation state, not project data. Format stays v22,
   unaffected.

## Consequences / genuine constraints
- The library scan reads only file names and modification times of `.yamaarproject` files directly inside the
  chosen folder (never a subfolder, never file contents), so choosing a folder with unrelated or private files in it
  exposes nothing beyond which of them are `.yamaarproject` files and when they were last modified.
- The scan is capped at `MAX_RECENT` (30) items, same as the existing sibling discovery and the recent list, so a
  very large library folder cannot unbound the Dashboard's project lists.
- This does not implement a full user-configurable "default project folder" for Save/New Project — only a
  discovery source for the Dashboard's project lists, which is the only scope C-b ever had.

## Current verified behaviour
`crates/yamaar-app/src/browser_source.rs` unit tests (new):
`a_library_folder_persists_and_is_discovered_without_touching_browser_recent`,
`a_missing_library_folder_gives_an_empty_list_not_an_error`. GUI regression:
`crates/yamaar-gui-tests/tests/dashboard_features.rs`
`the_projects_library_folder_is_chosen_discovered_and_cleared_without_touching_recent` (Choose, discovery on Home,
pinned unaffected, Clear). `crates/yamaar-gui-tests/tests/control_audit.rs`'s full-button audit updated so
`ChooseLibraryFolder`/`ClearLibraryFolder` are asserted to stay on the Dashboard. Windows/macOS: **UNVERIFIED**
(folder-dialog command paths for those platforms are exercised only by `file_dialog.rs`'s existing per-platform unit
tests, not by a live dialog on those operating systems).
