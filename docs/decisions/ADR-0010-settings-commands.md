# ADR-0010: Transport and track settings are typed ProjectManager commands

Status: Accepted (Campaign 7). Extends ADR-0007; does not replace it.

## Decision
These user actions are validated, one-undo-step `ProjectCommand`s and no longer reach the project through the view mirror:

| Action | Command | Validation |
|---|---|---|
| Tempo typed in the header | `SetTempo { bpm }` | finite, 20..=300, kept to two decimals |
| Metronome button | `SetMetronome { on }` | - |
| Record menu count-in | `SetCountIn { bars }` | 0, 1 or 2 |
| Record menu MIDI overdub / replace | `SetMidiReplace { on }` | - |
| MIDI track channel / input / input channel / output / monitor | `SetTrackMidiRouting { .. }` | the track exists and is a MIDI track |
| Audio track input channel / stereo / monitor | `SetTrackAudioInput { .. }` | the track exists and is an audio track |
| Rename a track (menu, prompt, Reset Name) | `RenameTrack { track, name }` | not the Master, not empty after trim |
| Track colour (menu) | `SetTrackColour { track, colour }` | not the Master |
| Track menu Mute / Solo | the existing `Track(SetMute / SetSolo)` | as before |

With no project open (the demo state) the view is edited as before.

## The header rule
`show_model` (what the Studio does after a typed command, an undo or a redo) now also copies the transport settings the project
owns (tempo text, Metronome, count-in, MIDI replace) from the project into the view's header. Before this ADR it did not, so after
undoing a tempo or Metronome change the view kept the NEW value and the next mirror wrote it back into the project, silently
re-doing the change. While the BPM box is being edited its text is left alone. The tempo box ends its edit BEFORE the command runs.

## Consequences
- One user action is one undo step and one `typed_count()` increment; tests: `yamaar-edit/tests/manager.rs`
  (`transport_and_track_setting_commands_validate_and_undo_exactly`) and `yamaar-gui-tests/tests/mirror_migration_shell.rs`.
- The file format is unchanged (the same keys, v22); `Settings.raw` is not rewritten by these commands, exactly as the mirror did not.
- Still view-authored: see `MASTER_ARCHITECTURE/CAMPAIGN_7_AUDIT.md`.

## Current verified behaviour
Implemented in `yamaar-edit/src/manager.rs` and wired in `yamaar-ui/src/app/{input,zone_clicks,record_menu,midi_routing,track_input,tracks,arr,track_typed,history}.rs`; verified on Linux by the two test files above.
The audio-input routing menu is covered by the manager test only (the GUI path is the same helper); Windows / macOS were not run.
