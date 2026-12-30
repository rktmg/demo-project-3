//! The tooltip and accessibility descriptions of the whole DAW, in one place, grouped by area.
//!
//! Each text says what the control actually does in this build. Where the original application (the JUCE reference) had
//! a `setTooltip` string for the same control and the Rust control behaves the same way, its words are kept; where the
//! Rust control differs, the text follows the Rust behaviour. Texts that depend on state (a name, a count, an on / off
//! state, the user's shortcut keys) are built by the small functions next to them.
//!
//! Adding a tip for a new control: put its text here (in its area's module), then return a `crate::tooltip::TipTarget`
//! with that text and the control's click rectangle from the area's resolver in `crate::app::tooltips` (Studio, Dashboard
//! and the shared settings panel are resolved there). Describe only behaviour the control has.

/// The header bar: file, history and transport buttons, the displays and the right-hand group.
pub mod header {
    pub const OPEN: &str = "Open a project: choose a project file in the system's file dialog";
    pub const PAUSE: &str = "Pause: playback and recording stop and the playhead stays where it is";
    pub const STOP: &str = "Stop: playback and recording stop and the playhead goes back to the start of the song (in PAT mode the song position stays)";
    pub const RECORD: &str = "Record the armed audio and MIDI tracks (right-click: punch in / out, pre-roll, count-in, MIDI overdub / replace, recordings folder, takes from a loop)";
    pub const RECORD_PAT: &str =
        "Record (turn PAT off first: PAT mode plays a pattern and does not record)";
    pub const BPM: &str = "Tempo (BPM) at the playhead: drag up or down to change it (the whole number in 1 BPM steps, the decimals in 0.10), right-click for presets, or click, type a value from 20 to 300 and press Enter (Escape keeps the old tempo). One undo step.";
    pub const SIGNATURE: &str = "Time signature: drag up or down to change the numerator, right-click for presets, or click, type a value such as 7/8 (1 to 16 beats over 2, 4, 8 or 16) and press Enter (Escape keeps the old signature). One undo step.";
    pub const POSITION: &str = "Playhead position: bar . beat . tick.";
    pub const TIME: &str = "Playhead time: minutes : seconds . milliseconds.";
    pub const LOOP: &str = "Loop: play the loop range again and again (drag the loop's edges on the ruler to change it)";
    pub const METRONOME: &str =
        "Metronome: a click on every beat while playing and recording (right-click: count-in bars)";
    pub const FOLLOW: &str =
        "Follow playhead (on / off). The setting is kept with the View menu's Follow option.";
    pub const AUTO_READ: &str = "Automation read (on / off). While it is on and Automation write is off, moving a control that has an automation lane reports that the lane controls it while playing.";
    pub const AUTO_WRITE: &str = "Automation write: record fader, pan, send and effect-knob moves while playing (right-click: Write / Touch / Latch mode)";
    pub const PREROLL: &str =
        "Pre-roll: when recording starts, the transport starts one bar before the playhead";
    pub const METER: &str = "Master output meter (stereo, L above R). Numbers: held peak in dBFS. The tick holds the loudest peak; the lamp lights above 0 dBFS. Click to reset the peak hold and the clip lamp.";
    pub const RENDER: &str =
        "Export / render: open the Render page to write the song or its stems to audio files";
    pub const NOTES: &str =
        "Project notes - lyrics, chords, structure, recording instructions (click to show or hide)";

    /// "(Ctrl+Z)" style suffix from the user's current shortcut keys, empty when the command has no key.
    fn keys(k: Option<String>) -> String {
        k.map_or(String::new(), |k| format!(" ({k})"))
    }

    pub fn save(key: Option<String>) -> String {
        format!(
            "Save project{}: tracks, clips, MIDI, mixer, tempo, loop, automation and notes",
            keys(key)
        )
    }

    pub fn undo(key: Option<String>, can: bool) -> String {
        if can {
            format!("Undo the last edit{}", keys(key))
        } else {
            format!("Undo{}: there is nothing to undo yet", keys(key))
        }
    }

    pub fn redo(key: Option<String>, can: bool) -> String {
        if can {
            format!("Redo the edit you undid{}", keys(key))
        } else {
            format!("Redo{}: there is nothing to redo", keys(key))
        }
    }

    pub fn to_start(key: Option<String>, pattern_mode: bool) -> String {
        if pattern_mode {
            format!(
                "Return to start{}: not in PAT mode (the song position is kept)",
                keys(key)
            )
        } else {
            format!(
                "Return to start{}: the playhead goes to the beginning of the song",
                keys(key)
            )
        }
    }

    pub fn play(key: Option<String>, playing: bool, pattern_mode: bool) -> String {
        let k = keys(key);
        match (playing, pattern_mode) {
            (true, _) => format!("Pause{k}: playback stops and the playhead stays where it is"),
            (false, true) => format!("Play{k}: loop the selected Beat Station pattern (PAT mode)"),
            (false, false) => format!("Play{k}: start playback from the playhead position"),
        }
    }
}

/// The icon rail at the left edge.
pub mod rail {
    use crate::sidebar::Page;

    /// The rail button's own tooltip: its name alone, nothing else (JUCE `SidebarIconButton`'s `setTooltip`, built from
    /// `sidebar::order`'s `title` - "the rail button's tooltip and the page's heading"). No description, no hint text.
    pub fn page(p: Page) -> &'static str {
        match p {
            Page::Browser => "Browser",
            Page::Projects => "Projects",
            Page::Instrument => "Instrument",
            Page::Effect => "Effect",
            Page::Sample => "Sample",
            Page::Render => "Render",
            Page::Setting => "Setting",
            Page::Dashboard => "Dashboard",
        }
    }
}

/// The tool bar under the header: add-track buttons, tools, actions, PAT / SONG and the editor tabs.
pub mod toolbar {
    pub const ADD_AUDIO: &str = "Add an audio track";
    pub const ADD_MIDI: &str = "Add a MIDI track";
    pub const ADD_FOLDER: &str = "Add a folder track (drag tracks into it to group them)";
    pub const MINIMIZE: &str = "Minimize every track to a slim row (the Master stays)";
    pub const EXPAND: &str = "Expand every track to its normal height and open the folders";
    pub const POINTER: &str = "Pointer tool: select, move and resize clips";
    pub const LASSO: &str = "Lasso tool: draw around clips to select them";
    pub const RANGE: &str = "Range tool: select a time range on a track";
    pub const STRETCH: &str = "Time stretch tool";
    pub const KNIFE: &str = "Knife tool: click a clip to split it";
    pub const DELETE: &str = "Delete selected clips";
    pub const REVERSE: &str = "Reverse the selected clips (audio and MIDI)";
    pub const AUTOMATION: &str = "Show / hide automation lane for the selected track";
    pub const PAT: &str =
        "PAT: Play plays the selected pattern in a loop; click again to play the song";

    /// The Editor Bar button for `EDITOR_TABS[i]` (JUCE `SongEditor.h` tooltips).
    /// The tab index is the Rust numbering: Mixer, Device, MIDI Editor, Plugins, Audio Editor, Beat Station.
    pub fn editor_tab(i: usize) -> &'static str {
        match i {
            0 => "Show / hide the Mixer (click again to close the editor panel)",
            1 => "Show / hide the Device workspace: the selected channel's instrument, effects and output (click again to close the editor panel)",
            2 => "Show / hide the MIDI Editor (click again to close the editor panel)",
            3 => "Show / hide the Plugins (click again to close the editor panel)",
            4 => "Show / hide the Audio Editor (click again to close the editor panel)",
            _ => "Show / hide the Beat Station: patterns and step sequencer (click again to close the editor panel)",
        }
    }

    /// What the editor of page `i` shows (the tool bar's editor buttons and the panel's own tab strip).
    pub fn editor_desc(i: usize) -> &'static str {
        match i {
            0 => "Mixer: the track strips with faders, pan, sends, routing and meters",
            1 => {
                "Device: the selected channel's instrument, effects in processing order, and output"
            }
            2 => "MIDI Editor: the piano roll of the selected MIDI clip",
            3 => "Plugins: the full effect editors of the selected track",
            4 => "Audio Editor: the waveform editor of the selected audio clip",
            _ => "Beat Station (Channel Rack): patterns, channels and their steps",
        }
    }
}

/// The editor panel's Full / Detach / Hide controls.
pub mod editor_zone {
    pub const FULL_ON: &str = "Back to the normal editor size";
    pub const FULL_OFF: &str = "Full: show the editor in the whole arrangement area";
    pub const DETACH: &str = "Open the editor panel in its own window";
    /// The Detach button while the panel is in its own window (JUCE `LowerZone::resized`).
    pub const DOCK: &str = "Dock the editor panel back into the main window";
    pub const HIDE: &str = "Hide the editor panel (the Editor Bar stays; click Show to bring the panel back as it was)";
    pub const SHOW: &str = "Show the editor panel again, with the same editor, size and state";
}

/// The clip bar, the ruler and the navigation bars around the arrangement.
pub mod arrangement {
    pub const SNAP: &str = "Arrangement Snap: clip move, resize, split, ranges and loop (the MIDI Editor has its own Note Snap)";
    pub const INSERT_LENGTH: &str = "Insert length: the length of an empty audio or MIDI clip added from the arrangement's right-click menu";
    pub const FIELD_START: &str =
        "Start of the selected clips: click to type a new position (bar.beat.tick)";
    pub const FIELD_END: &str =
        "End of the selected clip: click to type a new position (one clip selected)";
    pub const FIELD_LENGTH: &str =
        "Length of the selected clip: click to type a new length (one clip selected)";
    /// JUCE `SongEditor.h` EDITOR button: Hide / Show of the Editor Bar panel.
    pub const EDITOR: &str = "EDITOR: show or hide the Editor Bar panel (Mixer, MIDI Editor, Plugins, Audio Editor, Beat Station)";
    pub const RULER: &str =
        "Ruler: click or drag to move the playhead (snapped to the Arrangement Snap); right-click for markers and tempo changes";
    pub const MARKER: &str =
        "Marker: click to go there, drag to move it, double-click to rename, right-click for more";
    pub const LOOP_START: &str = "Loop start: drag to move the start of the loop range";
    pub const LOOP_END: &str = "Loop end: drag to move the end of the loop range";
    pub const HBAR: &str = "Drag to move along the song. Drag either end to zoom.";
    pub const VBAR: &str =
        "Drag to scroll through the tracks. Drag either end to change the track height.";
    pub const ZOOM_IN: &str = "Zoom in (also Ctrl/Cmd + wheel)";
    pub const ZOOM_OUT: &str = "Zoom out (also Ctrl/Cmd + wheel)";
    pub const TRACK_ZOOM_IN: &str = "Taller tracks (track height zoom)";
    pub const TRACK_ZOOM_OUT: &str = "Smaller tracks (track height zoom)";
}

/// Track headers in the track list.
pub mod track {
    use crate::arrangement::RowKind;

    pub const RENAME: &str = "Double-click to rename";
    pub const FROZEN: &str = "Frozen: plays its rendered audio (track menu > Unfreeze to edit)";
    pub const MUTE: &str = "Mute";
    pub const MUTE_PATTERN: &str = "Mute: the pattern clips on this track stop playing";
    pub const SOLO: &str = "Solo: hear this track (and any other soloed track) while the tracks that are not soloed are silent";
    pub const MENU: &str = "Track menu: rename, colour, icon, duplicate, move, freeze, bounce, automation, record input and delete";
    pub const RESIZE: &str = "Drag to change this track's height";

    /// The record-arm tip of the track header and the mixer strip.
    pub fn arm(kind: RowKind) -> &'static str {
        if kind == RowKind::Midi {
            "Record arm: play this track from the MIDI input and record it (track menu: MIDI input, input channel, MIDI channel, output)"
        } else {
            "Record arm (track menu: record input, input monitoring)"
        }
    }
}

/// Studio Mixer strips, the Mixer Inserts and the sends panel.
pub mod mixer {
    pub const INPUT: &str = "Input of this channel (click to change)";
    pub const OUTPUT: &str = "Output of this channel (click to see or change)";
    pub const METER: &str = "Level (post-fader, from the audio engine). The white bar is the peak hold; the red lamp lights at 0 dBFS (click it to reset)";
    pub const FADER: &str = "Volume: click or drag to set this channel's level";
    pub const PAN: &str = "Pan: drag to move this channel's sound to the left or right";
    pub const MUTE: &str = "Mute this channel";
    pub const SOLO: &str =
        "Solo: hear this channel (and any other soloed one) while the others are silent";
    pub const SENDS: &str = "Sends: click to open this track's sends (level, on / off, pre-fader)";
    pub const SEND_LEVEL: &str = "Send level (double-click for 0 dB, right-click for automation)";
    pub const SEND_ON: &str = "Send on / off (off = bypassed)";
    pub const SEND_PRE: &str =
        "Pre-fader: the send ignores the track's fader and pan (on) / post-fader (off)";
    pub const SEND_MUTE: &str = "Mute this send";
    pub const SEND_REMOVE: &str = "Remove this send";
    pub const INSERT_BYPASS: &str = "Chain bypass: switch this Insert's whole effect chain off or on (the dry signal passes; the plugins are not changed)";
    pub const INSERT_BYPASS_OFF: &str = "Chain bypass is not available: this Insert is a Studio track strip - bypass its effects on the track";
    pub const INSERT_FX: &str =
        "Effect slot: click to add an effect, or to bypass or remove this one";
    pub const INSERT_FX_MAPPED: &str = "This Insert is the strip of a Studio track: edit its effects and sends on that track in Studio Mode";
    pub const INSERT_SENDS: &str = "Sends of this Insert: click to add or change a send";
    pub const INSERT_ARM_NONE: &str =
        "Record arm: nothing plays into this Insert yet (route a track or clip here first)";
    pub const INSERT_SCROLL: &str =
        "Scroll through the Mixer Inserts (drag the thumb, or click beside it for a page)";
    pub const MIXER_SCROLL: &str =
        "Scroll through the Mixer strips (drag the thumb, or click beside it for a page)";

    pub fn insert_arm(feeders: usize) -> String {
        format!(
            "Record arm the {feeders} {} playing into this Insert",
            if feeders == 1 { "track" } else { "tracks" }
        )
    }
}

/// The Beat Station (Channel Rack) and its Sample channels.
pub mod rack {
    pub const PREV_PATTERN: &str = "Select the previous pattern";
    pub const NEXT_PATTERN: &str = "Select the next pattern";
    pub const ADD_PATTERN: &str = "Add a new, empty pattern";
    pub const DUP_PATTERN: &str = "Duplicate the selected pattern";
    pub const DELETE_PATTERN: &str =
        "Delete the selected pattern (the last pattern cannot be deleted)";
    pub const RENAME_PATTERN: &str = "Rename the selected pattern";
    pub const PLAY: &str = "Play / pause: the same as the transport's Play button (in PAT mode it loops the selected pattern, in SONG mode it plays the Playlist)";
    pub const PLACE: &str = "Place the selected pattern on the arrangement at the playhead";
    pub const VOLUME: &str = "Channel volume (double-click to reset)";
    pub const PAN: &str = "Channel pan (double-click to centre)";
    pub const MUTE: &str = "Mute this channel";
    pub const SOLO: &str =
        "Solo: hear this channel (and any other soloed one) while the others are silent";
    pub const NAME: &str = "Click to select, double-click to rename, right-click for sound, routing, duplicate, move and delete";
    pub const INSERT: &str = "Mixer Insert: click to choose, double-click to type a number, drag up / down to change it (dash = no insert)";
    pub const ADD_CHANNEL: &str = "Add a channel: a drum voice or the synth";
    pub const LANE: &str = "Velocity of the selected channel's steps: click or drag to set it";

    pub fn steps(n: usize) -> String {
        format!("Pattern length: {n} steps")
    }

    pub fn chip(name: &str) -> String {
        format!("Pattern \"{name}\": click to edit, drag onto the arrangement to place it, double-click to rename, right-click for more")
    }

    pub fn route(dest: &str) -> String {
        format!("Mixer destination: {dest}. The channel's sound goes through that strip's inserts, fader and sends. Click to change.")
    }

    /// A Sample channel's name area (ADR-0016: it plays its sample at the sample's own pitch).
    pub const SAMPLE_NAME: &str = "Sample channel: plays its sample at the sample's own pitch. Click to select, double-click to rename, right-click for sound, routing, duplicate, move and delete";

    pub fn notes(n: usize) -> String {
        format!("{n} note(s) in this pattern. Edit them in the MIDI Editor.")
    }

    pub fn step(k: usize, on: bool, velocity: i32) -> String {
        let state = if on {
            format!(" (on, velocity {velocity})")
        } else {
            " (off)".into()
        };
        format!(
            "Step {}{state}. Click to switch, drag to paint, right-click to clear.",
            k + 1
        )
    }
}

/// The Device tab (the selected track's chain).
pub mod device {
    pub const ADD: &str =
        "Add an effect at the end of this track's chain: a built-in effect or an installed plug-in";
    pub const QUICK: [&str; 4] = [
        "Open the MIDI Editor",
        "Open the Plugins tab: the full effect editors of this channel",
        "Open the Audio Editor",
        "Open the Beat Station (Channel Rack)",
    ];
    pub const POWER: &str = "Power: switch this effect off or on (off: it does not process)";
    pub const BYPASS: &str = "Bypass: the signal passes through this effect unchanged (on / off)";
    pub const UP: &str = "Move this effect earlier in the processing order";
    pub const DOWN: &str = "Move this effect later in the processing order";
    pub const REMOVE: &str = "Remove this effect from the chain";
    pub const EXPAND: &str = "Show or hide this effect's controls";
    pub const EDIT: &str =
        "Edit this effect in the Plugins tab (a hosted plug-in also opens its own editor window)";
}

/// The MIDI Editor (piano roll).
pub mod piano {
    pub const TOOLS: [&str; 5] = [
        "Draw (1): click to add a note, drag to set its length",
        "Select (2): click, drag to move, drag an edge to resize, drag empty space to select",
        "Erase (3): click a note to delete it (right-click also deletes)",
        "Slice (4): click a note to split it at the grid line",
        "Chord (5): click to add a chord (choose it in the Chords menu)",
    ];
    pub const GRID: &str = "Grid: where notes snap (Alt while dragging: free). T = triplet.";
    pub const KEY: &str = "Key: the root and scale Scale snap uses (existing notes never change)";
    pub const SCALE_SNAP: &str =
        "Scale snap: new and moved notes stay on the notes of the chosen key";
    pub const GHOST: &str =
        "Ghost notes: show the notes of other MIDI clips behind this one (choose the tracks)";
    pub const QUANTIZE: &str =
        "Quantize the selected notes (all notes when none is selected) to the grid";
    pub const VELOCITY: &str =
        "Velocity tools: louder, softer, scale, ramps, compress, random and humanize";
    pub const CHORDS: &str = "Chords: choose the chord the Chord tool adds";
    pub const TOOLS_MENU: &str = "Note tools: transpose, scale degrees, legato, fix overlaps, length, humanize timing, duplicate and selection";
    pub const AUDITION: &str =
        "Audition: clicking keys and notes plays them on the track's instrument";
    pub const FOLLOW: &str = "Follow: keep the playhead in view while playing";
    pub const VIEW: &str = "View: zoom in / out, reset the zoom, fit the clip, scroll to the start";
    pub const INSERT: &str =
        "Insert length: the length of a note or chord added with the Draw or Chord tool";
    pub const FIELDS: [&str; 5] = [
        "Start of the selected notes: click to type a new position",
        "End of the selected notes: click to type a new position",
        "Length of the selected notes: click to type a new length",
        "Pitch of the selected notes: click to type a new pitch",
        "Velocity of the selected notes: click to type a value",
    ];
}

/// The Audio Editor's tool bar.
pub mod audio {
    use crate::audioeditor::{Tool, ViewCmd};

    pub fn tool(t: Tool) -> &'static str {
        match t {
            Tool::Undo => "Undo (Ctrl/Cmd+Z)",
            Tool::Redo => "Redo",
            Tool::Cut => "Cut the selection (Ctrl/Cmd+X)",
            Tool::Copy => "Copy the selection (Ctrl/Cmd+C)",
            Tool::Paste => "Paste at the cursor (Ctrl/Cmd+V)",
            Tool::Delete => "Delete the selection (Delete)",
            Tool::Knife => "Split the clip at the cursor",
            Tool::Trim => "Trim Start, Trim End, Trim to Selection, New Clip",
            Tool::Fades => "Fades: lengths and curves (or drag the square handles on the waveform)",
            Tool::Process => "Processing: Gain, Pitch, Normalize, Reverse",
            Tool::Tempo => "Tempo: detection, Tempo Sync, Downbeat, alignment and warp markers",
            Tool::Edit => "The inspector: Selection, Processing, Fades, Tempo, Markers, Info",
            Tool::Play => "Preview the selection (or the clip from the cursor)",
            Tool::Loop => "Loop the preview",
        }
    }

    pub fn view(c: ViewCmd, spectral: bool) -> &'static str {
        match c {
            ViewCmd::ZoomOut => "Zoom out (Ctrl/Cmd + wheel)",
            ViewCmd::ZoomIn => "Zoom in (Ctrl/Cmd + wheel)",
            ViewCmd::Fit => "Show the whole clip",
            ViewCmd::Spectral if spectral => "Waveform view: show the clip as a waveform again",
            ViewCmd::Spectral => {
                "Spectral view: show the clip as a spectrogram (click again for the waveform)"
            }
            ViewCmd::Menu => "Zoom in / out (also Ctrl/Cmd + wheel), Waveform or Spectral view",
            ViewCmd::Inspector => "Show / hide the inspector column",
        }
    }

    pub const INSERT: &str = "Mixer Insert: click to choose, double-click to type a number, drag up / down to change it (dash = no insert)";

    pub const TRIM_START: &str =
        "Trim Start: shortens the clip so it begins at the cursor (needs a decoded clip)";
    pub const TRIM_END: &str =
        "Trim End: shortens the clip so it ends at the cursor (needs a decoded clip)";
    pub const TRIM_TO_SELECTION: &str =
        "Trim to Selection: keeps only the selected range (needs a time range selected)";
    pub const TRIM_NEW_CLIP: &str =
        "New Clip: makes a separate clip from the selected range (needs a time range selected)";
    pub const VIEW_WAVEFORM: &str = "Waveform view: show the clip as a waveform again";
    pub const VIEW_SPECTRAL: &str =
        "Spectral view: show the clip as a spectrogram (click again for the waveform)";
}

/// The Audio Editor's inspector (Selection / Processing / Fades / Tempo / Markers / Info), docked as a column or shown
/// as a pop-over from the toolbar's Edit button.
pub mod audio_inspector {
    use crate::audiopages::Ctl;

    pub const TABS: [&str; 6] = [
        "Selection: the clip's time range in the project",
        "Processing: gain, pitch and normalize, and Reverse",
        "Fades: length and curve of the clip's fade in and fade out",
        "Tempo: the clip's source tempo, sync and downbeat alignment",
        "Markers: the clip's warp markers",
        "Info: the decoded file's format",
    ];

    pub fn ctl(c: Ctl) -> &'static str {
        match c {
            Ctl::GainSlider => "Gain applied to the clip (does not change the file)",
            Ctl::PitchSlider => "Pitch shift in semitones (does not change the file)",
            Ctl::Normalize => "Normalize: scales the gain so the clip's loudest sample reaches -0.3 dBFS",
            Ctl::Reverse => "Reverse the clip's audio (the file on disk is not changed)",
            Ctl::HqPitch => "Higher-quality, anti-aliased pitch shifting for this clip (costs more to render)",
            Ctl::FadeInLen => "Length of the fade in, from the start of the clip",
            Ctl::FadeOutLen => "Length of the fade out, into the end of the clip",
            Ctl::FadeInCurve => "Shape of the fade-in curve (or drag the square handle on the waveform)",
            Ctl::FadeOutCurve => "Shape of the fade-out curve (or drag the square handle on the waveform)",
            Ctl::BpmMinus => "Halve the detected / typed source tempo",
            Ctl::BpmPlus => "Double the detected / typed source tempo",
            Ctl::Detect => "Detect the clip's tempo from its audio",
            Ctl::Sync => "Tempo Sync: the clip stretches to follow the project tempo (off: it plays at its own speed)",
            Ctl::Downbeat => "Downbeat position used for tempo alignment (drag the marker on the waveform)",
            Ctl::AlignBar => "Move the clip so its downbeat lands on the nearest bar line",
            Ctl::AlignGrid => "Move the clip so its downbeat lands on the nearest Arrangement Snap line",
            Ctl::BpmField => "Source tempo: click to type a value",
            Ctl::MarkerPrev => "Select the previous warp marker",
            Ctl::MarkerNext => "Select the next warp marker",
            Ctl::MarkerAdd => "Add a warp marker at the cursor",
            Ctl::MarkerRemove => "Remove the selected warp marker",
            Ctl::MarkerSnap => "Snap warp markers to the grid while dragging",
        }
    }

    pub fn value_box(c: Ctl) -> String {
        format!("{} - click to type a value", ctl(c))
    }
}

/// The Browser panel and its preview player.
pub mod browser {
    pub const SEARCH: &str = "Search: type to filter the open Browser section";
    pub const CLEAR: &str = "Clear the search";
    pub const SORT: &str = "Sort the list";
    pub const CATEGORY: &str = "Show one category of the list";
    pub const PLAY: &str = "Play the selected sample";
    pub const PAUSE: &str = "Pause the preview";
    pub const RESUME: &str = "Continue the paused preview";
    pub const STOP: &str = "Stop the preview";
    pub const LOOP: &str = "Loop the preview: the sample plays again and again (on / off)";
    pub const VOLUME: &str = "Preview volume";
    pub const FAVORITE: &str = "Add to Favorites / remove from Favorites";
    pub const SAMPLE: &str =
        "Click to select and preview this sample; drag it into the project to use it";
    pub const FOLDER: &str = "Click to open or close this folder";

    pub fn section(name: &str, open: bool) -> String {
        if open {
            format!("{name}: click to close this Browser section")
        } else {
            format!("{name}: click to show this Browser section")
        }
    }

    pub fn crumb(name: &str) -> String {
        format!("Go to {name}")
    }
}

/// The Browser's Settings page (sample folders).
pub mod browser_settings {
    pub const FIELD: &str =
        "Path of a folder to add (type it, or use a folder dialog if the system offers one)";
    pub const ADD_SAMPLES: &str =
        "Add the typed folder as a sample folder: its audio files appear under Samples";
    pub const ADD_FILES: &str =
        "Add the typed folder as a files folder: every file appears under Samples, not only audio";
    pub const REMOVE: &str =
        "Remove the selected folder from the list (the files on disk are not touched)";
    pub const REMOVE_NONE: &str = "Remove a folder: select one in the list first";

    pub fn row(path: &str, files: bool) -> String {
        let kind = if files { "files" } else { "samples" };
        format!("{path} ({kind} folder). Click to select, then Remove to take it off the list.")
    }
}

/// The Render page (side panel).
pub mod render {
    use crate::render_page::RCtl;

    pub fn ctl(c: RCtl) -> &'static str {
        match c {
            RCtl::Filename => "Name of the exported file (and the prefix of stem files)",
            RCtl::Destination => "Folder the file is written to: type a path or use Browse...",
            RCtl::Browse => "Choose the destination folder in the system's folder dialog",
            RCtl::Close => "Closes the Render window. An export that is running keeps going.",
            RCtl::Format => "File format of the export",
            RCtl::Rate => "Sample rate of the exported file",
            RCtl::Depth => "Bit depth of the exported file",
            RCtl::Channels => "Stereo or mono. Mono is the average of the left and right channels.",
            RCtl::Range => "What to export: the entire project, the loop range, the selected clips or a custom range",
            RCtl::Start => "Start of the custom range: bar.beat.tick, for example 5.1.000",
            RCtl::End => "End of the custom range: bar.beat.tick, for example 9.1.000",
            RCtl::Normalise => "Measures the whole render first, then scales it so the loudest sample is at -0.1 dBFS (no clipping).",
            RCtl::Dither => "TPDF dither when reducing to 16-bit. Not used for 24-bit and 32-bit files, which need none.",
            RCtl::Tail => "Keeps rendering after the end of the range until reverb and delay have died away (below -90 dBFS), at most for the Max tail time. Nothing is added when the project has no effect that rings on.",
            RCtl::MaxTail => "Longest effect tail added after the range",
            RCtl::Stems => "Writes one file per audio or MIDI track (its fader, pan, inserts, sends and automation included) so that all stems added together are the full mix. The file name is used as a prefix; normalising is not applied to stems.",
            RCtl::Render => "Start the export with these settings",
            RCtl::Cancel => "Stop the running export",
            RCtl::Replace => "Replace the existing file",
            RCtl::Keep => "Keep the existing file (nothing is written)",
        }
    }
}

/// The settings panel (Studio side panel and Dashboard Settings page).
pub mod settings {
    use crate::settings::layout::Ctl;

    pub fn ctl(c: Ctl) -> &'static str {
        match c {
            Ctl::SectionMenu => "Choose the settings page",
            Ctl::ScaleSlider => "Size of the whole interface. Also: Ctrl/Cmd and + / - / 0.",
            Ctl::AutoScale => "Automatic: the interface size follows the screen (off: set it with the slider)",
            Ctl::ThemeMenu => "Colour theme of the whole application",
            Ctl::ShortcutKey(_) => "Click, then press the new key",
            Ctl::ShortcutReset(_) => "Back to the default key",
            Ctl::ResetAll => "Put every shortcut back to its default key",
            Ctl::KbEnable => "Play notes with the letter and number keys of the computer keyboard. While it is on, those keys play notes instead of their shortcuts.",
            Ctl::KbLayoutMenu => "Keyboard layout: how the letter keys are mapped to notes",
            Ctl::KbOctave => "Octave of the lowest key of the computer keyboard",
            Ctl::KbVelocity => "Velocity of the notes (a computer key has no touch).",
            Ctl::AudioDriver => "The audio driver in use",
            Ctl::AudioOutput => "Output device for playback",
            Ctl::AudioInput => "Input device for recording (No Input: playback only)",
            Ctl::AudioRate => "Sample rate of the audio device",
            Ctl::AudioBuffer => "Buffer size: smaller means less delay, larger is safer from dropouts",
            Ctl::AudioOffset => "Moves recorded takes earlier (positive) or later (negative) by this many samples, on top of the latency the audio device reports. Use it if takes are not exactly in time.",
            Ctl::TestTone => "Play a short test tone on the output device",
            Ctl::Tooltips => "Show these tips when the pointer rests on a control",
            Ctl::Backups => "When saving, keep the previous project file as a .bak copy",
            Ctl::AutoSave => "Save the project automatically at the chosen interval",
            Ctl::AutoSaveInterval => "How often auto-save saves the project",
            Ctl::Language => "Language of the interface",
            Ctl::MidiInput(_) => "Use this MIDI input device (click to switch it on or off)",
            Ctl::AudioRefresh => "Look for audio devices again",
            Ctl::MidiRefresh => "Look for MIDI devices again",
            Ctl::MidiChannel => "Only this MIDI channel reaches the instrument and the recording (All: every channel)",
            Ctl::MidiClock => "Send MIDI clock and start / stop to the MIDI outputs while the transport plays",
            Ctl::MidiThru => "MIDI thru: messages that pass the channel test are also sent to the MIDI outputs",
            Ctl::PluginTab => "Switch between the instrument and the effect plug-in lists",
            Ctl::PluginFilter => "Change which plug-ins the list shows",
            Ctl::PluginSearch => "Search the plug-in list by name",
            Ctl::PluginRow(_) => "Select this plug-in (the star at the left marks it as a favourite)",
            Ctl::PluginFav => "Mark or unmark the selected plug-in as a favourite",
            Ctl::PluginEnable => "Enable or disable the selected plug-in",
            Ctl::PluginScan => "Scan the plug-in folders",
            Ctl::PluginRescan => "Full rescan: check every plug-in again",
            Ctl::PluginCancel => "Stop the running scan",
            Ctl::PluginFolder(_) => "Select this plug-in folder",
            Ctl::PluginFolderField => "Type the path of a plug-in folder to add",
            Ctl::PluginAddFolder => "Add the folder typed in the field to the scanned folders",
            Ctl::PluginBrowse => "Choose a plug-in folder in the system's folder dialog",
            Ctl::PluginRemoveFolder => "Remove the selected folder from the scanned folders (the files stay)",
        }
    }
}

/// The Dashboard.
pub mod dashboard {
    use crate::dashboard::DashAction;

    pub const BACK_TO_STUDIO: &str = "Back to the Studio (the open project stays as it is)";
    pub const SEARCH: &str = "Search the recent projects by name";
    pub const STARTUP: &str = "ON: YamAarStudio starts on the Dashboard. OFF: it opens your last project directly (the Dashboard when there is none).";
    pub const TOOLTIPS: &str =
        "Show tips when the pointer rests on a control (the same setting as Settings > General)";
    pub const EDITOR_START: &str =
        "Open the editor panel when the Studio starts (takes effect at the next start)";
    pub const CONTRAST: &str = "High contrast: stronger borders and text for readability";
    pub const PICKER_SV: &str = "Choose the saturation and brightness of the colour";
    pub const PICKER_HUE: &str = "Choose the hue of the colour";
    pub const PICKER_HEX: &str = "Type the colour as AARRGGBB";

    pub fn section(name: &str) -> String {
        format!("Show the {name} page")
    }

    pub fn theme(name: &str) -> String {
        format!("Colour theme: {name}")
    }

    pub fn recent(name: &str) -> String {
        format!("Open \"{name}\"")
    }

    /// The description of a Dashboard button, by what it does.
    pub fn action(a: &DashAction) -> Option<&'static str> {
        use DashAction::*;
        Some(match a {
            NewProject => "Create a new project from the default template",
            OpenProject => "Open Project: list every remembered project, with search",
            Continue => "Continue: back to the open project, or open the newest recent project",
            Recent(_) | OpenPinned(_) => return None,
            Template(_) | SelectTemplate(_) | SetTheme(_) | GoToPage(_) => return None,
            BackToWorkspace => BACK_TO_STUDIO,
            FocusSearch => SEARCH,
            Unpin(_) => "Unpin this project (the project itself stays)",
            TemplateKey(_) => "Key of the new project: the piano roll lights it up",
            TemplateScale(_) => "Scale of the new project's key",
            ToggleTooltips => TOOLTIPS,
            ToggleEditorOnStart => EDITOR_START,
            ToggleContrast => CONTRAST,
            NextLanguage => "Use the next installed language (it applies at once)",
            CreateBeat => "Opens the Beat Station to program drums (a pattern is made when there is none).",
            RecordAudio => "Arms the selected or the first audio track (a new one when there is none) - press Record to start.",
            CreateMidi => "Adds a MIDI track with an empty clip and opens it in the MIDI Editor.",
            ImportAudio => "Go to the Studio and import an audio file (a file dialog asks for it)",
            StartMixing => "Go to the Studio with the Mixer open",
            ToggleStartup => STARTUP,
            OpenSamples => "Go to the Studio with the Samples page of the side panel open",
            SelectSample(_) => "Select and play this sample",
            PlaySample => "Play the selected sample again",
            StopSample => "Stop the sample preview",
            TogglePin(_) => "Pin or unpin this project (pinned projects stay at hand on the Home page)",
            ShowExport => "Show the last exported file in its folder",
            ToggleCard(_) => "Show or hide this card on the Home page",
            ToggleQuick(_) => "List or unlist this action in Quick Access",
            RecentCount(_) => "How many recent projects the Home page lists (3 to 30)",
            ToggleLayout => "Switch between the comfortable and the compact layout",
            ToggleFavorite(_) => "List this section first in the navigation (or not)",
            UnpinAll => "Remove every pinned project (the projects stay)",
            FocusPickerHex => PICKER_HEX,
            ImportMidi => "Import a Standard MIDI file as MIDI tracks (a file dialog asks for it)",
            StartMastering => "Select the Master track and open its insert chain",
            ToggleAllProjects => "List every remembered project with search (again: back to the recent list)",
            BrowseProject => "Open a project file that is not in the list (a file dialog asks for it)",
            ScrollProjects(_) => "Scroll the project list",
            CreateFromTemplate => "Create a project from the selected template with these settings",
            TemplateBpm(_) => "Tempo of the new project (20 to 300 BPM)",
            TemplateSignature(_) => "Time signature of the new project",
            TemplateMetronome => "Metronome of the new project on or off",
            FocusTemplateName => "Name of the new project or custom template (click to type)",
            SaveCustomTemplate => "Save the open project as a custom template (named from the name field)",
            DeleteCustomTemplate(_) => "Delete this custom template (you are asked first)",
            ConfirmDeleteTemplate => "Yes: delete the template file",
            CancelDeleteTemplate => "No: keep the template",
            FocusSampleSearch => "Search the samples by name",
            SampleCategory(_) => "Change the sample category",
            SampleView(_) => "Change which samples the list shows",
            ScrollSamples(_) => "Scroll the sample list",
            ToggleFavoriteSample(_) => "Mark or unmark this sample as a favourite",
            AddSampleToBeat => "Add the chosen sample to the open project's Beat Station as a Sample channel (it plays at the sample's own pitch)",
            ShowSampleFile => "Show the chosen sample's file in its folder",
            AddSampleFolder => "Add a folder of samples to the Browser's sample folders (a folder dialog asks for it)",
            RemoveSampleFolder => "Remove the last sample folder added (the files stay)",
            RescanSamples => "Read the sample folders again",
            ChooseLibraryFolder => "Choose the Projects library folder (a folder dialog asks for it)",
            ClearLibraryFolder => "Stop using the Projects library folder (the files stay)",
            ZoomStep(_) => "Interface size, in 5 % steps (75 to 150 %)",
            ZoomAutomatic(_) => "Automatic: the interface size follows the screen",
            ToggleBrowserOnStart => "Open the Browser panel when the Studio starts",
            PickThemeColour(true) => "Choose the background colour (click again to close the picker)",
            PickThemeColour(false) => "Choose the accent colour (click again to close the picker)",
            ResetThemeColours => "Drop the custom colours and use the theme's own",
            FocusThemeName => "Name for saving the current theme (click to type)",
            SaveTheme => "Save the current colours as a theme under the typed name",
            SelectTheme(_) => "Select this saved theme",
            ApplyTheme => "Use the selected saved theme",
            DeleteTheme => "Delete the selected saved theme",
            ImportTheme => "Import a theme file (a file dialog asks for it)",
            ExportTheme => "Export the current theme to a file (a file dialog asks for the place)",
        })
    }
}

/// The Plugins tab: the chain list, the "+ Add Plugin" button and the selected effect's editor (built-in effects and the
/// generic parameter panel of a hosted plug-in; YamAar Tune has its own module, `tune`, below).
pub mod plugins {
    pub const ADD: &str =
        "Add Plugin: add a built-in effect or an installed plug-in to this track's chain";
    pub const CARD: &str =
        "Select this effect (double-click a hosted plug-in to open its own editor window)";
    pub const POWER: &str = "Power: switch this effect off or on (off: it does not process)";
    pub const BYPASS: &str = "Bypass: the signal passes through this effect unchanged (on / off)";
    pub const UP: &str = "Move this effect earlier in the processing order";
    pub const DOWN: &str = "Move this effect later in the processing order";
    pub const REMOVE: &str = "Remove this effect from the chain";
    pub const EQ_BAND: &str = "Choose which EQ band the display and knobs show";
    pub const EQ_GRAPH: &str =
        "EQ response: drag a band's node to set its frequency and gain, wheel to change its Q";
    pub const SYNC: &str = "Sidechain: choose which track's signal keys this effect";
    pub const DELAY_SYNC: &str =
        "Tempo sync: Time follows the project tempo and Note (off: Time is in milliseconds)";
    pub const METERS: &str = "Level meters of this effect (post-processing)";

    /// One of the generic knobs of a built-in effect (EQ / Compressor / Reverb / Delay); `tag` and `param` select its
    /// name and current value text (`crate::fxeditor::param_name` / `format_param`).
    pub fn knob(tag: &str, param: usize) -> String {
        let name = crate::fxeditor::param_name(tag, param);
        format!("{name}: click or drag to change it (double-click resets it)")
    }

    pub const HOSTED_KEY: &str = "Side-chain: choose which track's signal keys this plug-in";
    pub const HOSTED_LABEL: &str =
        "Click the name to show or hide this parameter's automation lane";
    pub const HOSTED_SLIDER: &str =
        "Drag to change this plug-in parameter (the plug-in's own normalised range)";
    pub const HOSTED_SELECTOR_PREV: &str = "Previous program";
    pub const HOSTED_SELECTOR_NEXT: &str = "Next program";
    pub const HOSTED_SELECTOR_LABEL: &str = "The plug-in's current program";
}

/// YamAar Tune, the built-in automatic pitch correction effect's own editor (header, gains, key / scale, retune speed
/// dial, the seven correction knobs, Formant Preserve and the note keyboard).
pub mod tune {
    pub const PRESET: &str = "Load one of YamAar Tune's built-in presets (the song's key, scale and the two gains are kept)";
    pub const RESET: &str =
        "Back to default correction settings (the key, scale and the two gains are kept)";
    pub const LOW_LATENCY_ON: &str =
        "Low Latency: on. Lower delay for live monitoring, at a small cost in correction quality.";
    pub const LOW_LATENCY_OFF: &str =
        "Low Latency: off (click to turn it on for lower delay while monitoring live)";
    pub const IN_GAIN: &str = "Input Gain: level before correction";
    pub const OUT_GAIN: &str = "Output Gain: level after correction";
    pub const KEY: &str = "Key: the root note that Retune Speed and the keyboard correct toward";
    pub const SCALE: &str = "Scale: which notes of the key are in tune";
    pub const MODES: [&str; 3] = [
        "Major: use the major scale of the chosen key",
        "Minor: use the minor scale of the chosen key",
        "Chromatic: every note is in tune (no scale correction)",
    ];
    pub const KEYBOARD: &str =
        "Click a key to switch pitch correction off / on for that note of the scale (every note corrects by default)";
    pub const DIAL: &str = "Retune Speed: how fast the pitch snaps to the nearest in-tune note (Hard = instant, Slow = gentle)";
    pub const CHIPS: [&str; 4] = [
        "Retune Speed preset: Hard (instant correction, the classic \"tuned\" sound)",
        "Retune Speed preset: Fast",
        "Retune Speed preset: Medium",
        "Retune Speed preset: Slow (gentle, natural correction)",
    ];
    pub const KNOBS: [&str; 7] = [
        "Humanize: lets slow, intentional pitch moves (like slides) through uncorrected",
        "Flex: how closely the pitch follows the natural vibrato of the voice",
        "Formant: shifts the voice's formants, independent of the corrected pitch",
        "Tracking: how fast the pitch detector follows the input (lower is steadier on sustained notes)",
        "Mix: blends the corrected and the original (dry) signal",
        "Naturalize: smooths the transition into a corrected note",
        "Amount: how far a note is pulled toward being perfectly in tune",
    ];
    pub const PRESERVE_ON: &str =
        "Formant Preserve: on. Correcting the pitch does not change the voice's timbre.";
    pub const PRESERVE_OFF: &str =
        "Formant Preserve: off (click to keep the voice's natural timbre while correcting)";

    pub fn key_name(name: &str) -> String {
        format!("Key: {name} (click to choose a different root note)")
    }
    pub fn scale_name(name: &str) -> String {
        format!("Scale: {name} (click to choose a different scale)")
    }
}

/// The Project Notes panel.
pub mod notes {
    pub const CLOSE: &str = "Close the panel (the notes are saved first)";
    pub const UNDO: &str = "Undo the last change to the notes";
    pub const REDO: &str = "Redo the change you undid";
    pub const RETRY: &str = "Retry saving the notes";
    pub const EDITOR: &str = "Project notes: lyrics, chords, structure, recording instructions - typed and saved with the project";
    pub const SPLITTER: &str = "Drag to resize the Notes panel";
}

/// The Mixer Graph overlay (View > Mixer Graph): the project's routing drawn as nodes and connections.
pub mod mixer_graph {
    pub const CLOSE: &str = "Close the Mixer Graph";
    pub const REMOVE: &str = "Remove the selected connection";
    pub const MODES: [&str; 5] = [
        "Send mode: drag from a track onto a Return to add a send to it",
        "Output mode: drag from a track onto a Return to send its whole output there instead of the Master",
        "Side-chain mode: drag from a track onto one with a compressor to key that compressor from it",
        "Folder mode: drag a track onto another to put it inside that folder",
        "Move mode: drag a track to a new place in the list",
    ];

    pub fn node(name: &str) -> String {
        format!("{name}: drag onto another track to connect them in the chosen mode")
    }

    pub fn edge(from: &str, to: &str, kind: &str) -> String {
        format!("{from} -> {to}: {kind}. Click to select it, then Delete or Remove the connection.")
    }

    pub fn edge_kind(k: &crate::mixer_graph::EdgeKind) -> &'static str {
        use crate::mixer_graph::EdgeKind;
        match k {
            EdgeKind::Send(_) => "a send to this Return",
            EdgeKind::Output => "its output goes to this Return instead of the Master",
            EdgeKind::Folder => "it is a child of this folder",
            EdgeKind::Sidechain(_) => "it keys a compressor or plug-in on this track",
        }
    }
}

/// The Dashboard's Plugin Manager page.
pub mod pluginmgr {
    pub const TABS: [&str; 3] = [
        "Instruments: installed instrument plug-ins",
        "Effects: installed effect plug-ins",
        "Plugins: scan the plug-in folders and see scan results, problems and duplicates",
    ];
    pub const SEARCH: &str = "Search the list by name, vendor or category";
    pub const VENDOR: &str = "Filter by vendor (click to cycle through the vendors found)";
    pub const CATEGORY: &str = "Filter by category (click to cycle through the categories found)";
    pub const VIEW: &str = "Show All, Favorites only, or Recently used";
    pub const FAVORITE: &str = "Mark or unmark the selected plug-in as a favourite";
    pub const ENABLE: &str = "Enable or disable the selected plug-in";
    pub const ADD: &str = "Add the selected plug-in to the selected track (dimmed when it cannot be added; the reason is shown below)";
    pub const TABLE: &str =
        "The installed plug-ins: click a row to select it, click the star to favourite it";
    pub const SCAN: &str = "Scan for new or changed plug-ins";
    pub const RESCAN: &str =
        "Full rescan: check every plug-in again, including ones already scanned";
    pub const CANCEL: &str = "Stop the running scan";
    pub const PROBLEMS: &str = "Plug-ins that failed to scan or load";
    pub const DUPLICATES: &str = "The same plug-in found in more than one folder";
    pub const FOLDERS: &str = "Folders that are scanned for plug-ins";
    pub const FOLDER_INPUT: &str = "Type the path of a plug-in folder to add";
    pub const BROWSE_FOLDER: &str = "Choose a plug-in folder in the system's folder dialog";
    pub const ADD_FOLDER: &str = "Add the typed folder to the scanned folders";
    pub const REMOVE_FOLDER: &str =
        "Remove the selected folder from the scanned folders (the files stay)";
    pub const PROGRESS: &str = "Progress of the running scan";
    pub const STATUS: &str = "What the scan is doing now";

    pub fn row(name: &str) -> String {
        format!("{name}: click to select, click the star to favourite it")
    }
}
