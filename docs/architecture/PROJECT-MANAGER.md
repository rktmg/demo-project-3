# ProjectManager and typed commands

**Crate:** `yamaar-edit` · **Source:** `crates/yamaar-edit/src/manager.rs`, `crates/yamaar-edit/src/manager/derive.rs`, `crates/yamaar-edit/src/manager/log.rs`, `crates/yamaar-edit/src/lib.rs` · **Decisions:** ADR-0007, ADR-0010, ADR-0012, ADR-0013, ADR-0029.

## Responsibility

`ProjectManager` is the one owner of the authoritative `yamaar_model::Project`. The project is private to it and read through `&Project` (`ProjectManager::project`).

* **Transactional:** a command either commits whole or leaves the project exactly as it was; the model's validator runs on the result.
* **Copies share memory** (ADR-0029): the clip list, the notes of a clip and the open data are copy on write (`yamaar_core::shared`). A copy that is only read costs a few pointers.
* **Undo/redo:** every committed step stores its inverse (private enum `Inverse` in `manager.rs`): exact small inverses for track parameters (`Track`), `DeleteInsert` (`Insert`) and `DeleteClip` (`Clip`), and otherwise the project without its clips, whole, and of the clips only those the command changes or removes, before and after (`Parts`, in `manager/parts.rs`). The history is bounded by **memory**, not by a step count (`ProjectManager::new` uses `yamaar_core::capacity::history_budget_bytes()`; `with_budget` and `with_limit` exist for tests). ADR-0013.
* **Typed commands and gestures alike copy nothing else.** A caller records a gesture with `begin_step`, `apply_in_gesture` / `apply_derived`, then `end_step` (or `drop_step`). Debug builds also keep a whole copy of every step and assert that the parts give it back.
* **A typed command while a step is open** (`apply`) is a step of its own. What the open step changed before it stays, as `drop_step` leaves it, and the recording goes on after the command.
* **Fallback to a whole project** (a `Delta`, which keeps clips by position): a batch that renumbers lanes together with other commands, clips without distinct ids, and `edit_checked`, undo or redo while a step is open. A clip change that no step records (`maintain`, a dropped step, `replace`, `apply_derived` or `apply_in_gesture` with no step open) first turns every `Parts` step into the `Delta` that would have been recorded, because a delta keeps clips by position and parts by id; this costs time in proportion to the history length, on the calling thread. Later steps are then recorded as `Delta` until another project is loaded. Other unrecorded changes need nothing. `record_step(pre)` still records a `Delta` from a copy the caller holds.
* **Host edits are recorded, not foreign.** With no step open, `edit_checked` begins a step before it applies its change, so a finished recording, a freeze or a bounce leaves the earlier `Parts` steps as they are. A refused or empty edit leaves no step open.
* **Opening another project** (Open, Recovery, New from Template, the project reopened at startup) clears the history before `replace`, so history that is about to be discarded is not converted. The public `StudioShell::load_project` and `show_project` keep the history, as before.
* **Values dragged in place.** A `Track` (fader, pan, Mute, Solo, Arm), `SetInsertSettings`, `SetEffect`, `SetStep` or `SetChannel` command inside a gesture changes the project without copying anything for a rollback.
* **Drags that last several frames.** The view's write-back records the step on the first frame that changes something. While that drag is still held, and nothing else has moved the project's revision, later frames and the release go through `apply_continuation`: when the newest step is a `Parts` step that holds every clip they write (or added it), and they add, remove and reorder no clip, they belong to that step and the history is left as it is. `undo` then takes the whole drag back. A project saved during the drag counts as unsaved once it moves on. Anything else behaves as `apply_derived` with no step open, so the history is converted: a later frame that writes a clip the first changing frame did not, or adds, removes or reorders clips, or follows another command made during the drag.
* **Channel Rack drags** (step paint, velocity lane, volume / pan knob) send typed commands. The step is recorded at the first change; later frames open a step and drop it, which keeps the history sparse because `SetStep` and `SetChannel` write only the rack section. At release `absorb_continuation` hands what those frames changed to the recorded step.
* **Mixer and effect control drags** (fader, pan, send, Insert strip, effect knob, EQ node) record and finish the same way. The audio clip's Insert selector writes a clip, so its later movements go through `apply_continuation` (`typed_in_drag` in `yamaar-ui/src/app/history.rs`); `AssignClipInsert`, `ClearClipInsert` and `SetChannelOutput` are held by `Parts` steps. Plug-in parameter values are not in the history.
* **Editing under a held drag is refused** (`yamaar-ui/src/app/drag_guard.rs`): while a drag holds clips, notes, steps, points or a control, Undo, Redo and the editing shortcuts and menu items do nothing. A new kind of drag that holds content or turns a project value must be listed there. A press that arrives while such a drag, or a tempo / time-signature drag, is still held ends it first (its release was lost). A tempo / time-signature drag is not refused: one of those commands given while it is held closes its step, ends the drag and then acts, so later movements change nothing.
* **Adding a command:** `Touch::add` in `manager/parts.rs` must say which clips it writes; the match has no `_`, so a new command does not compile before that. Add it to `crates/yamaar-edit/tests/typed_sparse.rs`.
* **Snapshots:** `ProjectManager::snapshot()` returns an `Arc<EngineSnapshot>`; the same `Arc` is returned until the next commit, so the live engine and an offline render built from one snapshot see one consistent project.
* **Events:** `take_events()` returns `Change::{Committed, Undone, Redone}(revision)`.

## Important symbols

| Symbol | File | Meaning |
|---|---|---|
| `ProjectCommand` | `manager.rs` | the typed edit enum. Families: track parameters (`Track(Command)`), inserts (`SetInsertSettings`, `AssignClipInsert`, `ClearClipInsert`, `DeleteInsert`), clips (`AssignClips`, `AssignClipsToNewTrack`, `DeleteClip`, `AddClips`, `RemoveClips`, `SetClips`, `SetClipOrder`, `SetClipMidi`, `LinkedCopy`, `MakeUnique`), sends and routing (`AddSend`, `RemoveSend`, `SetTrackOutput`, `SetTrackParent`, `SetTrackMidiRouting`, `SetTrackAudioInput`), effects and automation (`AddEffect`, `RemoveEffect`, `MoveEffect`, `SetEffect`, `AddHostedEffect`, `SetSidechain`, `AddAutomationPoint`, `MoveAutomationPoint`, `DeleteAutomationPoint`, `SetAutomationPointCurve`, `SetAutomation`, `AddAutomationClip`, `SetAutomationClip`, `RetargetAutomationClip`, `SetControl`, `SetMidiKnob`), the tempo track (`SetTempoChange`, `MoveTempoChange`, `DeleteTempoChange`), takes (`ChooseTake`, `RenameTake`, `DeleteTake`, `FlattenTakes`), legacy lane Mute / Solo (`ClearLaneMuteSolo`), the Channel Rack (`AddPattern`, `DeletePattern`, `RenamePattern`, `SetPatternSteps`, `SetStep`, `SetNotes`, `AddChannel`, `DeleteChannel`, `SetChannel`, `SetChannelOutput`, `SetRack`), tracks (`AddTrack`, `DeleteTrack`, `DeleteTrackAndClips`, `SetTracks`, `RemoveTracks`, `SetTrackOrder`, `RenameTrack`, `SetTrackColour`), project settings (`SetTempo`, `SetMetronome`, `SetCountIn`, `SetMidiReplace`, `SetCreationMode`, `SetGraphLayout`, `SetAssets`, `SetSettings`, `SetBeatLabData`, `SetRawKeys`, `SetProjectInfo`) and `Batch`/`Edit` |
| `CommandError` | `manager.rs` | `Edit`, `NoSuchClip`, `NoSuchTrack`, `Refused(String)`, `Cycle { from, to }` |
| `EngineSnapshot` | `manager.rs` | immutable project at one `revision` |
| `ProjectManager::apply` | `manager.rs` | apply one typed command and record an undo step |
| `ProjectManager::apply_in_gesture` | `manager.rs` | apply during a mouse gesture (steps are grouped, one undo step per gesture) |
| `ProjectManager::undo` / `redo` | `manager.rs` | |
| `ProjectManager::propose` / `apply_derived` | `manager/derive.rs` | the gesture boundary below |
| `derive`, `derive_checked`, `replay` | `manager/derive.rs` | derive typed commands from `base` → `proposal`; `derive_checked` verifies that replaying the commands reproduces the proposal |
| `Command`, `History` | `lib.rs` | the older P1 layer for track parameters (fader, pan, mute, solo) with coalescing; `ProjectCommand::Track(Command)` wraps it |

## The gesture boundary (ADR-0012)

The **view proposes, the manager decides.** For gestures still authored by the view, the view writes its state into a scratch that begins as the project it last showed (sharing its memory, ADR-0029); only the difference between `base` and `proposal` is turned into typed commands, validated, and applied to the manager's **current** project all-or-nothing. A view that is a step behind therefore cannot write old values back, and a derivation that cannot account for every field of `Project` is refused (`Refused("internal: ...")`), never partly applied.

## Ownership in the application

`yamaar_ui::app::StudioApp` stores `manager: Option<ProjectManager>`, a `ProjectBridge { from_project, sync }` (installed by `yamaar-app`), and `shown`: the project the view last showed, a handle on the manager's own memory. It keeps no copy (`crates/yamaar-gui-tests/tests/one_project_shell.rs`). With no project open the Studio shows a demo project and keeps its own `Mix` snapshot history (60 steps). `crates/yamaar-ui/src/app/history.rs` holds the glue.

## Status

**IMPLEMENTED.** The manager owns the only project and the only history of an open project; no other part holds a copy of its data. Two ways lead into it: typed commands for the families listed above, and for the rest of the view's gestures the commands `derive` makes from what the view proposes. The interface's `StudioState` is a projection for drawing and dragging, not a second project. Turning every remaining view gesture into a typed command is optional clean-up, not a second owner.

## Rules for changing it

* Never mutate a `Project` that the manager owns except through `apply`, `apply_in_gesture` (+ `record_step`, or between `begin_step` and `end_step`), `propose`, `edit_checked` (host changes such as a finished recording, a freeze or a bounce: derived, validated, one undo step), `maintain` (changes that are not user edits, such as captured plug-in state or the version stamp of a confirmed upgrade: same derivation and validation, **no** undo step) or `load` (opens a file, clears history) / `replace` (re-reads or rebuilds, keeps history).
* `ProjectManager::project_mut` is `#[doc(hidden)]` **test support only**; production code must not call it.
* A new edit is a new `ProjectCommand` variant **plus** its inverse (an `Inverse` variant or a `Delta`), validation, `derive` coverage, and a test. Do not add a back door.
* Do not weaken `derive_checked`.

## Tests

`crates/yamaar-edit/tests/manager.rs`, `typed_sparse.rs` (every command against a plain list of projects), `crates/yamaar-edit/tests/gesture.rs`, `steps.rs` (sparse steps against whole deltas, randomized), `host_edit.rs`, `continuation.rs`, `rack_continuation.rs`, `follow.rs`, `crates/yamaar-app/tests/idle_writer.rs`, `crates/yamaar-gui-tests/tests/one_project_shell.rs`, `crates/yamaar-gui-tests/tests/history_after_host_edits_shell.rs`, `drag_history_shell.rs`, `drag_safety_shell.rs`, `mixer_drag_safety_shell.rs`, `crates/yamaar-tests/tests/manager_snapshot_parity.rs`, `crates/yamaar-tests/tests/legacy_mirror_elimination.rs`, `crates/yamaar-gui-tests/tests/ownership_shell.rs`, `gesture_commands_shell.rs`, `undo_policy_shell.rs`, `mirror_migration_shell.rs`, `crates/yamaar-app/tests/gesture_undo.rs`, `edit_sequence_undo.rs`.
Run: `cargo test -p yamaar-edit` and `cargo test -p yamaar-gui-tests --test ownership_shell --test gesture_commands_shell --test undo_policy_shell`.

## Debugging

* A refused edit: the message is the `CommandError` (`Refused(..)` carries the model's reason; `Cycle` names the two track ids). Reproduce with a `ProjectManager::new(project)` unit test and `apply`.
* "Undo does nothing / undoes too much": check whether the gesture used `apply_in_gesture` (one step per gesture) and read `ProjectManager::depth`, `ProjectManager::can_undo`, `ProjectManager::typed_count` and `ProjectManager::derived_count`.
* Counters for diagnosing which path an edit took: `typed_count`, `derived_count`, `unnamed_steps`, `epoch`, `revision`.

See also: [DATA-FLOW.md](DATA-FLOW.md), [SERIALIZATION.md](SERIALIZATION.md), [../decisions/README.md](../decisions/README.md).
