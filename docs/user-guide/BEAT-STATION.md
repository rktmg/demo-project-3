# Beat Station, patterns and Mixer Inserts

The Beat Station (Channel Rack) builds **patterns** inside Studio Mode. It is not a separate workspace and there is no Clip Launcher. Status: **IMPLEMENTED** (headless-tested on Linux).

## Channel Rack and patterns

The rack (`View > Beat Station`, a lower-zone tab) holds channels (up to 64 can be created; a project saved with more keeps all of them) and patterns (up to 64 can be created). Each channel has volume, pan, mute, solo and an **Output** (Master, a Track, or an Insert).

**What a channel can play** ("+ Add channel"): one of the built-in drums; **Synth** (Nebula Synth); an **instrument plug-in** (*Instrument plug-ins*, when the Plugin Manager has found one; right-click the channel for *Open plug-in editor*); or a sample. Steps play a channel at its root note, notes from the Piano Roll at their own pitch. A sample channel made now has a root of C5, so notes play the sample higher or lower; one from an older project stays at its recorded pitch. **Swing** is in the pattern chip's right-click menu: every second step comes later, up to half a step.

 Patterns hold step rows and note sets; pattern clips can be linked copies or made unique. Pattern chips have a menu (the last pattern cannot be deleted; deleting has no confirmation dialog, Undo restores).

**Playing a channel live.** Select a channel and play: the computer keyboard and every MIDI input play it, whatever it is (a drum, a sample, the synth, a plug-in), through its volume, pan and Output, also while the song is stopped. While the Beat Station is open and no MIDI track listens, the selected channel is the one played. A muted channel takes no notes.

**Working with a pattern.**

* **Place** puts the pattern on a pattern track of the timeline; a pattern chip can also be dragged there.
* **PAT** loops the selected pattern alone; press it again to play the song. Recording needs PAT off. The footer shows that PAT is on whichever editor is open.
* The **Insert** selector at the left of a channel row routes that channel to a Mixer Insert.
* Select a pattern clip, or open a channel's notes from the rack, to edit the pattern in the **MIDI Editor** ([PIANO-ROLL.md](PIANO-ROLL.md)).

## Mixer Inserts

**View > All Mixer Inserts** shows every Insert, empty ones too, in the Mixer; the same entry goes back to the tracks. Strips are sparse and scroll without a visible end; the highest Insert number is 1,000,000,000 (a limit, not infinity). Route a clip with the number box of the clip bar, the clip's right-click menu (*Mixer Insert*) or the Audio Editor's Insert selector (hidden when the window is too narrow). Any number of clips can share an Insert, and routing a clip never changes a track (ADR-0020).

Select an Insert and open the **Plugins** tab for its effects. A selected track header comes first: deselect it (click another Insert strip) to edit the Insert's chain. Sends to Return tracks are on the strip.

## Automation clips

Right-click any knob or fader and choose *New automation clip*. See [PLAYLIST.md](PLAYLIST.md), with tempo changes and takes.

## Projects made with the removed Beat Lab view

Beat Lab Mode was removed ([ADR-0032](../decisions/ADR-0032-studio-only-workflow.md)). Such projects open and sound as before:

* Their clips are on Studio tracks; clips without a track are listed under the tracks.
* Lane data (`beatLabLanes`, `lane`) is kept in the file and written back. Lane names, colours and icons have no screen.
* A lane's stored **Mute / Solo still applies**. The footer then says *Lane Mute/Solo ON*; **Edit > Clear Legacy Lane Mute / Solo** switches it off in one undoable step.

Tests: `crates/yamaar-app/tests/legacy_lane_compat.rs`, `legacy_lane_playback.rs`, `crates/yamaar-gui-tests/tests/studio_pattern_features.rs`, `studio_inserts_shell.rs`, `studio_pattern_loop_shell.rs`, `studio_lane_notice_shell.rs`, `legacy_project_studio_shell.rs`.
