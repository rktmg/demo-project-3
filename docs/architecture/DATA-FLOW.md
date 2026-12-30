# Data flow

How a user action becomes a changed project and a changed sound, and how a project file becomes a running engine. Every symbol below exists in the source named next to it.

## Open a project

```
file bytes
  -> yamaar_project::store::load_project (path, stamp)         crates/yamaar-project/src/store.rs   (falls back to <name>.bak and quarantines a damaged file)
  -> yamaar_project::read_project_bytes -> json -> Project      crates/yamaar-project/src/lib.rs, json.rs, yamaar-model project.rs
  -> StudioShell::load_project                                  crates/yamaar-app/src/gui/studio_shell/project_io.rs
  -> StudioApp.manager = Some(ProjectManager::new(project))     crates/yamaar-ui/src/app.rs, yamaar-edit manager.rs
  -> ProjectBridge.from_project -> StudioState (what the UI shows)   crates/yamaar-app/src/project_view/to_ui.rs
  -> EngineBridge::open_with / request_update (renderer built on a builder thread)   crates/yamaar-app/src/project_view/engine.rs
```

A legacy file (version below 22) is **not** rewritten on open. `yamaar_project::migrate::needs_upgrade_confirmation` is true until the user confirms; the confirmed Save keeps a `.v<N>.bak` copy first (`migrate::save_upgraded`). See [SERIALIZATION.md](SERIALIZATION.md).

## Edit (mouse or keyboard)

```
window event (yamaar-window)  -> StudioShell input handlers (pointer.rs, keys.rs)       crates/yamaar-app/src/gui/studio_shell/
  -> StudioApp handlers (app/*.rs: tracks.rs, arr.rs, piano_edit.rs, rack_ui.rs ...)    crates/yamaar-ui/src/app/
       either a typed command:  ProjectManager::apply(ProjectCommand::...)             (e.g. app/rack_typed.rs, track_typed.rs, lane_typed.rs, fx_typed.rs)
       or a view-authored gesture: the view writes what it shows into a scratch of the project it last showed; derive makes typed commands of the difference (ADR-0012, ADR-0029)
  -> ProjectManager commits (revision +1, Change::Committed) and records the undo step
  -> StudioShell sees the new revision -> EngineBridge::request_update(&project)
```

`request_update` has two paths (`crates/yamaar-app/src/project_view/engine.rs`):

1. **Parameter lane.** If the edit changed only fader, pan, send level or built-in effect parameters of the running renderer's project, the new values go straight to the audio thread as `yamaar_engine::MixValues`; no renderer is built.
2. **Rebuild.** Otherwise a `BuildJob` goes to a builder thread which builds a `yamaar_engine::Renderer`; `EngineBridge::poll` / `pump_build` hands it to the audio thread through `session.control.swap.submit(renderer)` once its streams are buffered (or after 250 ms). A newer request replaces an older one still being built. A project with hosted plug-ins is built on the calling thread, because plug-in instances are created on the control thread.

## Sound

```
audio device callback (yamaar-audio-io backend)
  -> LiveEngine::process (live.rs)   reads transport state (atomics), takes the swapped-in renderer with try_lock only,
                                     renders 1024-frame chunks, clamps output to +-1 and makes it finite
  -> Renderer (yamaar-engine offline.rs): tracks -> insert chains -> folders/returns -> master chain
  <- state back to the UI through atomics: meters, track peaks, FX peaks, spectra (EngineBridge::take_peaks, take_track_peaks, ...)
```

## Save

```
Ctrl+S / Save -> StudioApp.save_requested = true -> StudioShell::save_if_requested     crates/yamaar-app/src/gui/studio_shell/project_io.rs
  1. hosted plug-in state is captured first: reg.capture_state(p) inside ProjectManager::maintain (no undo step)
  2. no file name yet -> the "Save as" request is raised and the save continues once a name is chosen
  3. a legacy project (version < 22): the FIRST Save only explains the upgrade ("Save again to confirm"); the SECOND calls
     yamaar_project::migrate::save_upgraded, which keeps <file>.v<N>.bak first, migrates, writes, reads back and compares an Inventory
  4. otherwise yamaar_project::write_project_string, then write_project_file (crates/yamaar-app/src/gui/studio_shell.rs):
     with "Keep a backup" (settings.keep_backups) the previous file becomes <name>.bak, but only while it still parses;
     the file itself is written by store::write_atomic (temp file, flush, rename: a crash leaves the old or the new file, never half)
```

Auto-save is a separate recovery copy (`crates/yamaar-app/src/autosave.rs`, codec in `crates/yamaar-project/src/recovery.rs`); it never touches the project file.

## Recording

`crates/yamaar-app/src/recording.rs` opens the input, feeds `yamaar_engine::recorder`, and on completion turns the passes into takes that are added to the project as one typed, undoable edit (`ProjectManager::edit_checked`). MIDI recording: `crates/yamaar-app/src/midi_recording.rs` with `yamaar_engine::midi_recorder`.

## Where this can break

| Symptom | Look at |
|---|---|
| edit seems ignored | the `CommandError` returned by `ProjectManager::apply`/`propose`; `Refused` text names the rule |
| UI shows old values after undo | `view_epoch` vs the manager's `epoch` in `StudioApp` (`crates/yamaar-ui/src/app.rs`) |
| sound does not follow an edit | `EngineBridge::build_pending`, `request_update`, `take_error` |
| engine not rebuilt after a plug-in latency change | `EngineBridge::take_plugin_rebuild` |

See also [PROJECT-MANAGER.md](PROJECT-MANAGER.md), [AUDIO-ENGINE.md](AUDIO-ENGINE.md), [GUI-ARCHITECTURE.md](GUI-ARCHITECTURE.md).
