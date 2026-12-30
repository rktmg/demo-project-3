# Studio Mode

Studio Mode is the **linear arrangement workflow**: tracks run left to right on a timeline, clips sit on tracks, each track has its own mixer strip. Status: **IMPLEMENTED** (headless-tested on Linux; no real window manager, audio hardware, Windows or macOS has been tried: [../status/KNOWN-LIMITATIONS.md](../status/KNOWN-LIMITATIONS.md)).

## Starting

Run `yamaar-gui` (see [../getting-started/FIRST-RUN.md](../getting-started/FIRST-RUN.md)); open a project with `yamaar-gui project.yamaarproject` or **File > Open Project...**. `yamaar-gui --write-sample-project f.yamaarproject` writes a small sample (current format, version 22).

## The window

* **Menu bar** (names from `crates/yamaar-ui/src/appmenu/mod.rs`): *File* (New Project, Open Project..., Save Project, Import Audio File..., Export / Render..., Export MIDI File..., Exit); *Edit* (Undo, Redo, Delete, Duplicate, Split at Playhead, Select All, Clear Legacy Lane Mute / Solo, Tool: Pointer, Lasso, Range, Time Stretch, Knife); *View* (Browser Panel, Notes Panel, Mixer, All Mixer Inserts, MIDI Editor, Plugins, Beat Station, Mixer Graph, zoom, Theme presets); *Options* (Preferences..., Audio Settings..., MIDI Settings..., Plugin Manager..., Follow Playhead, Punch In / Out, Pre-roll); *Window* (Minimize, Maximize, Close, Reset Layout); *Help* (Keyboard Shortcuts, About YamAarStudio). A disabled item means that action is unavailable at that moment (for example Import Audio needs an audio track, Export MIDI needs a MIDI track).
* **Arrangement**: track list on the left, timeline ruler, clips. Tracks can be Audio, MIDI, Folder, Return, Master, or Pattern tracks (`TrackKind`).
* **Editor Bar (lower zone)**: six editor tabs, *Mixer*, *Device*, *MIDI Editor*, *Plugins*, *Audio Editor* and *Beat Station* (`editorbar.rs`). Pressing the tab of the open editor closes it; pressing another tab shows that editor. The controls at the right of the bar:
  * **Full**: the editor takes the whole arrangement area. Press it again (*Back to the normal editor size*) to return. The arrangement does not receive wheel or right-click input while Full is on, in the part the editor covers.
  * **Hide / Show**: the editor panel slides out of the window and back in (180 ms). Hide while it is already sliding is handled: the panel turns around from where it is.
  * **Detach**: the same editor moves into its own window, titled after it (*Mixer*, *Plugins*, *Audio Editor* and so on). Nothing is copied: the content, its selection and its editing state move with it. Closing that window, or pressing its **Dock** control, returns the editor to the main window. Switching editors from the Editor Bar or a tab in the floating window changes the window's title and content.
  * **Open the editor panel at start**: Dashboard, *Interface* page, a switch (on by default). When it is off, the editor panel starts hidden and *Show* brings it back. The switch takes effect at the next start.
* **Floating editor window, platform support**: on Linux (X11) the window is opened, moved, resized and closed by the window system, and its controls work there. On Windows the window opens and can be moved, but Full does not resize it. On macOS the window opens where the system places it, and the program cannot move or resize it. Hover tips appear on Full and Detach in the main window only.
* **Dashboard and startup**: the Home button (the rail button below Settings) shows the Dashboard without changing the project. *Show Dashboard on Startup* (Dashboard Settings) decides what opens at start: on, the Dashboard over an empty project; off, the most recent project that still opens. Opening a recent project or a template asks first when there are unsaved changes. The Interface page chooses one of the five colour themes; the choice is remembered.
* **Dashboard Quick Access and Start**: seven configurable actions (Create Beat, Create MIDI, Record Audio, Import Audio, Import MIDI, Start Mixing, Start Mastering). Import MIDI asks for a file and adds its tracks. Start Mastering opens the Studio with the Master track selected.
* **Dashboard templates**: the Templates page sets a name, tempo (20 to 300 BPM), time signature, and metronome before a project is created. *Save as template* keeps the current project as a custom template; a custom template can be deleted after a confirmation. A key and a scale can be chosen too: the piano roll then moves drawn notes into it. Choosing a template takes its own tempo, metronome and key.
* **Dashboard samples**: search, category and view filters, favourites, and recent samples. *Show file* asks the system to reveal the chosen sample in its folder (UNVERIFIED on Windows and macOS). *Add to Beat Station* makes the chosen sample a Sample channel of the open project (it needs an open project and a readable file; the sample plays at its own pitch, there is no root-note pitching and no sample-channel editor yet; UNVERIFIED on Windows and macOS).
* **Tooltips**: rest the pointer on a control for 0.6 s to see what it does; moving to the next control shows its tip at once. A press, the wheel or leaving the window hides the tip. Switch tips off under Dashboard > Interface or Settings > General ("Show tooltips"). Clips, lanes and the editors' grids have no tips. Not yet built or tested after the rework (UNVERIFIED); details in [../architecture/TOOLTIPS.md](../architecture/TOOLTIPS.md).
* **Dashboard lists**: each recent project shows its own tracks and clips; the star on it pins it to the Pinned Projects card. Recent Activity lists opened, saved and exported projects. Last Export shows the last finished mix export, and *Show in folder* opens the folder that holds it. *Continue Last Project* keeps the project in use; otherwise it opens the newest recent project.
* **Header**: transport (play/pause, return to start), tempo (of the place where the playhead is), metronome, record.

## Keyboard shortcuts

Only eight commands are configurable (Settings): play/pause, return to start, undo, redo, save, interface scale larger/smaller/automatic. Fixed keys visible in the Edit menu: Delete = Del, Duplicate = Ctrl+D, Split at Playhead = S, Select All = Ctrl+A. Use **Help > Keyboard Shortcuts** for the current list; defaults are in `crates/yamaar-ui/src/settings/shortcuts.rs`.

## Working with tracks and clips

* Add tracks from the track-list menu: *Add audio track*, *Add MIDI track*, *Add folder track*, plus Return and Pattern tracks (`app/add_track.rs`).
* **Creating a Studio track automatically gives it its mixer strip**: the strip is the track's own volume, pan, sends and effects.
* Drag, resize, split (Knife or **Split at Playhead**), duplicate and delete clips; editing tools are the five in **Edit > Tool**.
* **Delete track keeps its clips.** They are listed under the tracks, each at its place in the song, with the name of the track they came from. Drag them to a track, or right-click: *Assign to track*, *New track from these clips*, *Mixer Insert*, *Delete*. A click on the name selects all of that track's clips; *Give every clip a new track* brings the old tracks back by name. Audio and pattern clips go on playing to the Master meanwhile; MIDI clips are silent until they have a track. Close the list with *x*; right-click an empty place, *Show unassigned clips*, opens it again, and the Browser lists them under *Home*. *Delete track and its clips* deletes both.
* Every user edit is undoable (**Edit > Undo / Redo**); a gesture such as a fader drag is one undo step.
* **Mute, Solo, Record arm** per track; track colours, rename, folder parents.

## One workflow

Studio Mode is the only workflow. Patterns and the Channel Rack are part of it ([BEAT-STATION.md](BEAT-STATION.md)).

## Related

[MIXER.md](MIXER.md), [PIANO-ROLL.md](PIANO-ROLL.md), [AUDIO-RECORDING.md](AUDIO-RECORDING.md), [EFFECTS.md](EFFECTS.md), [PROJECT-MANAGEMENT.md](PROJECT-MANAGEMENT.md), [BEAT-STATION.md](BEAT-STATION.md).
