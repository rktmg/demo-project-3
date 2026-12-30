# ADR-0008 — Format v22: typed Channel Rack, effect chains, automation and side-chains

Status: accepted (implemented; Windows/macOS builds not verified here).

## Format v22
- `rack` is typed by `yamaar_model::rack`: `Channel`, `Pattern`, `Row`, `Step`, `NoteSet`, `Output{Master|Track|Insert}`, typed `ChannelId` / `PatternId`.
- Unknown keys of a channel, pattern or rack are preserved on read/write.
- Version constants: `TARGET_VERSION = 22`, `MAX_KNOWN_VERSION = 22`.

## Migration and backup
- A v21 (or older) file is upgraded in memory on open and only written on an explicit save, after the existing `.v<N>.bak` backup rule (the backup of the file as found is made before the first overwrite and is never replaced).
- Duplicate or invalid channel/pattern ids refuse the migration. Dangling references (a channel routed to a missing track, a clip playing a missing pattern) are reported in `MigrationReport.rack_issues` and kept, never deleted.
- A newer file than v22 is never written by this build (see SERIALIZATION.md; enforced by `project_guard::check_write`).

## Commands (ProjectManager, atomic, undoable)
- Rack: AddPattern, DeletePattern, RenamePattern, SetPatternSteps, SetStep, SetNotes, AddChannel, DeleteChannel, SetChannel, SetChannelOutput, SetRack.
  They refuse to add a problem and never delete content (a pattern played by a clip, a channel with steps/notes).
- Effects: AddEffect, RemoveEffect, MoveEffect, SetEffect (parameters 0..1, same count, <= 32 per track).
- SetSidechain: source must exist, not the Master, not the track itself; a source that already depends on the track
  (sends, outputs, folders, other side-chains) is refused as `Cycle` before anything changes. `routing::would_cycle` now follows side-chain keys.
- SetAutomation: volume, pan, send and effect lanes; beat >= 0 and strictly increasing, value 0..1, curve linear|smooth|hold.

## UI wiring
Wired: all rack controls; sidechain source menu; effect add (built-in), remove, move, bypass, power and every parameter change; every automation lane edit (`reconcile_automation`, see ADR-0007 update); menu entry "Delete track and its clips".
View-authored still: hosted plug-in insert creation, Beat Lab lane rows.
