# ADR-0029: One project in memory: copies share it until they are written

Status: Accepted (owner's order of 2026-12-26). Changes point 2 and the cost paragraph of [ADR-0012](ADR-0012-gesture-boundary.md): the view no longer keeps copies B and W.

## Context
The ProjectManager owns the project (ADR-0007, ADR-0012), but the interface kept two more full copies of it (`view_base`, `view_work`), and
every typed command, undo step, engine snapshot and host edit copied it once more. For 5000 clips and 100,000 notes one copy was
101 MB and 90 ms; renaming a track took 186 ms. The copies had a purpose: a view that is a step behind must not write its old
values back, and a refused command must leave nothing behind.

## Decision
1. **Copy on write in the model.** The clip list, the notes, controllers and program changes of a clip (`yamaar_core::List`) and every open-data
   object (`yamaar_core::Obj`) share their memory between copies until one of the copies is written. A write copies one level. A copy
   of a project that is only read therefore costs a few pointers, wherever it is made: undo steps, the engine's snapshot, a
   render, a save, what a view shows.
2. **The view keeps one handle**, `StudioApp::shown` (`app/history.rs`): the project it last showed. It is the manager's own memory. Once a
   frame the view writes what it shows into a scratch that begins as that handle; the difference becomes typed commands
   (ADR-0012, unchanged). After they are applied the handle is taken from the manager again. `derive::follow`, which patched the two old
   copies, is gone.
3. **The view's writer compares before it writes.** On a frame that changed nothing it writes nothing, not even an equal value: the
   first write would copy the clip list.
4. **A typed command holds only what it writes** (`manager/parts.rs`), as a gesture already did: the project without its clips, and
   the clips the command changes. Every command is on one of two lists there; a new one does not compile until it is. Two
   cases still copy the project whole: a batch that renumbers lanes together with other commands, and clips that share an id.
5. **A typed command inside an open gesture is a step of its own**, and the recording goes on after it. Before, the open step held
   the command's change as well.

## Consequences
- Measured on the same machine (Linux, release, two cores), 5000 clips / 100,000 notes: see [PERFORMANCE](../development/PERFORMANCE.md).
- The file format, the commands and what one undo step takes back are unchanged.
- `Project::clips` and `Clip::notes` read and write like a `Vec`; made from one with `.into()`. `iter_mut`, `push` and assigning a field are
  writes: do not call them on a shared project unless something changes.
- Memory estimates of the history count shared memory once for each step, as before; the history is trimmed a little early, never late.
- Dropping the last holder of a project frees it. The audio thread never holds one.

## Guards
`crates/yamaar-edit/tests/typed_sparse.rs` (58 kinds of commands, random order, against a plain list of whole projects),
`crates/yamaar-edit/tests/follow.rs`, `crates/yamaar-app/tests/idle_writer.rs`, `crates/yamaar-gui-tests/tests/one_project_shell.rs` (the interface's handle is the
manager's memory after every kind of edit; a stale view does not write back), `crates/yamaar-tests/tests/legacy_mirror_elimination.rs` (no other
field of the interface holds a `Project`).
