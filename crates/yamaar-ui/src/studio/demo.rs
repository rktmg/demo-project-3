//! The built-in demo project (used by the demo, screenshots and tests).

use super::*;

pub(super) fn note(pitch: i32, start: f64, length: f64) -> MidiNote {
    MidiNote {
        pitch,
        start,
        length,
        velocity: 0.8,
    }
}

/// The original's demo arrangement (`buildDemoArrangement`): Drums folder (Kick, Snare & Hats), Bass, Lead Synth,
/// Pads, Vocals and Master. The audio clips' waveform seeds are fitted to the original capture.
pub fn demo_state() -> StudioState {
    let tc = TRACK_COLOURS;
    let mk = |name: &str,
              colour: Color,
              parent: Option<Color>,
              icon: Glyph,
              arm: bool,
              vol: f32,
              pan: f32| TrackHeaderState {
        name: name.into(),
        colour,
        parent_colour: parent,
        selected: false,
        armed: false,
        mute: false,
        solo: false,
        show_arm: arm,
        show_solo: true,
        volume: vol,
        pan,
        show_knobs: true,
        icon: Some(icon),
    };
    let mut bass = mk("Bass", tc[1], None, Glyph::Midi, true, 0.9, 0.0);
    bass.selected = true;
    let tracks = vec![
        StudioTrack {
            id: 0,
            origin: 0,
            studio_hidden: false,
            lane: TrackView::default(),
            header: mk("Drums", tc[3], None, Glyph::Folder, false, 1.0, 0.0),
            kind: RowKind::Folder,
            parent: None,
            height: 72.0,
        },
        StudioTrack {
            id: 0,
            origin: 0,
            studio_hidden: false,
            lane: TrackView::default(),
            header: mk("Kick", tc[3], Some(tc[3]), Glyph::Audio, true, 1.0, 0.0),
            kind: RowKind::Audio,
            parent: Some(0),
            height: 72.0,
        },
        StudioTrack {
            id: 0,
            origin: 0,
            studio_hidden: false,
            lane: TrackView::default(),
            header: mk(
                "Snare & Hats",
                tc[3],
                Some(tc[3]),
                Glyph::Audio,
                true,
                1.0,
                0.15,
            ),
            kind: RowKind::Audio,
            parent: Some(0),
            height: 72.0,
        },
        StudioTrack {
            id: 0,
            origin: 0,
            studio_hidden: false,
            lane: TrackView::default(),
            header: bass,
            kind: RowKind::Midi,
            parent: None,
            height: 72.0,
        },
        StudioTrack {
            id: 0,
            origin: 0,
            studio_hidden: false,
            // the original: `findTrack (lead)->showAutomation = true` with these volume points
            lane: TrackView {
                show_automation: true,
                volume: vec![
                    AutoPoint {
                        beat: 0.0,
                        value: 0.3,
                    },
                    AutoPoint {
                        beat: 8.0,
                        value: 0.5,
                    },
                    AutoPoint {
                        beat: 16.0,
                        value: 0.9,
                    },
                    AutoPoint {
                        beat: 24.0,
                        value: 0.4,
                    },
                    AutoPoint {
                        beat: 40.0,
                        value: 0.7,
                    },
                ],
                ..TrackView::default()
            },
            header: mk("Lead Synth", tc[4], None, Glyph::Midi, true, 1.0, 0.25),
            kind: RowKind::Midi,
            parent: None,
            height: 72.0,
        },
        StudioTrack {
            id: 0,
            origin: 0,
            studio_hidden: false,
            lane: TrackView::default(),
            header: mk("Pads", tc[0], None, Glyph::Midi, true, 0.7, -0.3),
            kind: RowKind::Midi,
            parent: None,
            height: 72.0,
        },
        StudioTrack {
            id: 0,
            origin: 0,
            studio_hidden: false,
            lane: TrackView::default(),
            header: mk("Vocals", tc[5], None, Glyph::Audio, true, 1.05, 0.0),
            kind: RowKind::Audio,
            parent: None,
            height: 72.0,
        },
        StudioTrack {
            id: 0,
            origin: 0,
            studio_hidden: false,
            lane: TrackView::default(),
            header: mk("Master", tc[6], None, Glyph::Master, false, 1.0, 0.0),
            kind: RowKind::Master,
            parent: None,
            height: 56.0,
        },
    ];
    let audio = |row, start, length, name: &str, seed| ArrClip {
        id: 0,
        origin: 0,
        trim_beats: 0.0,
        row,
        start,
        length,
        name: name.into(),
        wave_seed: seed,
        selected: false,
        notes: vec![],
        source: None,
        pattern: 0,
        controls: Vec::new(),
        audio_edit: None,
    };
    let mut bass_notes = Vec::new();
    let roots = [36, 36, 34, 39];
    let pattern = [true, false, true, true, false, true, false, true];
    for (b, root) in roots.iter().enumerate() {
        for (s, on) in pattern.iter().enumerate() {
            if *on {
                bass_notes.push(note(*root, b as f64 * 4.0 + s as f64 * 0.5, 0.4));
            }
        }
    }
    let chord = [0, 4, 7, 11];
    let lead_notes: Vec<MidiNote> = (0..32)
        .map(|i| {
            note(
                60 + chord[i % 4] + ((i as i32 / 8) % 2) * 12,
                i as f64 * 0.5,
                0.45,
            )
        })
        .collect();
    let midi = |row, start, name: &str, notes: Vec<MidiNote>| ArrClip {
        id: 0,
        origin: 0,
        trim_beats: 0.0,
        row,
        start,
        length: 16.0,
        name: name.into(),
        wave_seed: 1,
        selected: false,
        notes,
        source: None,
        pattern: 0,
        controls: Vec::new(),
        audio_edit: None,
    };
    let clips = vec![
        audio(1, 0.0, 16.0, "Kick Loop", 3),
        audio(2, 4.0, 12.0, "Hats & Snare", 701),
        audio(1, 16.0, 16.0, "Kick Loop", 920),
        audio(2, 20.0, 12.0, "Hats & Snare", 530),
        audio(1, 32.0, 16.0, "Kick Loop", 412),
        midi(3, 0.0, "Bassline", bass_notes.clone()),
        midi(3, 16.0, "Bassline", bass_notes),
        midi(4, 8.0, "Arp Lead", lead_notes.clone()),
        midi(4, 40.0, "Arp Lead", lead_notes),
    ];
    // `MockProject::extentBeats`: at least 1000 bars of 4/4, same as any other project (the demo arrangement's own
    // clips end at bar 11, far short of it).
    let extent_beats = crate::arrangement::extent_beats(&clips, 4);
    StudioState {
        fx_meters: Default::default(),
        fx_spectra: Default::default(),
        track_meters: Default::default(),
        meter: (0.0, 0.0),
        meter_hold: (0.0, 0.0),
        meter_clip: false,
        header: HeaderState::default(),
        clip_bar: ClipBarState::default(),
        tracks,
        clips,
        view: ArrView {
            extent_beats,
            ..ArrView::default()
        },
        selected_tool: 0,
        selected_auto: None,
        browser: Default::default(),
        notes: Default::default(),
        piano: Default::default(),
        audioed: Default::default(),
        markers: Vec::new(),
        song: Default::default(),
        tempo_ghost: None,
        strip: None,
        asset_waves: Default::default(),
        clip_waves: Default::default(),
        sidebar_page: crate::sidebar::Page::Browser,
        settings: crate::settings::SettingsState::new(crate::settings::Flavour::Sidebar),
        render: crate::render_page::RenderState::new("Neon Skyline"),
        snap_index: 3,
        insert_index: 4,
        open_page: 0,
        panel: Default::default(),
        piano_lane: (crate::pianoroll_lane::VELOCITY, 0),
        piano_custom: None,
        piano_ctl_sel: None,
        device_expanded: Vec::new(),
        insert_scroll: std::collections::HashMap::new(),
        device_scroll: 0.0,
        chain_scroll: 0.0,
        reveal_key: None,
        rack: demo_rack(),
        rack_scroll: 0,
        rack_scroll_y: 0.0,
        rack_chip_scroll: 0,
        plugin_sel: 0,
        hosted_scroll: 0,
        eq_band: 1,
        project_name: "Neon Skyline".into(),
        open_project_path: None,
        status_message: "Workspace: \"Neon Skyline\".".into(),
        input_channels: 0,
        input_channel_names: Vec::new(),
        midi_outputs: Vec::new(),
        midi_inputs: Vec::new(),
        live_rec: None,
        selected_track_name: "Bass".into(),
        pattern_mode: false,
        all_inserts: false,
        lane_silence: false,
        piano_pattern: false,
        project_backed: false,
        deleted_tracks: Vec::new(),
        parked_clips: Vec::new(),
        unassigned_meta: std::collections::BTreeMap::new(),
        inserts: crate::insert_mixer::InsertMixer::default(),
        nav: NavState { scroll_y: 0.0 },
        track_zoom: 1.0,
        hover_pos: None,
        action_press: None,
        toolbar_press: None,
        mixer_scroll: 0,
    }
}

/// The original's default Beat Station pattern (Kick / Snare / Clap / Closed Hat, 16 steps; fitted to the capture).
pub fn demo_rack() -> crate::rack::RackState {
    use crate::rack::{RackChannel as Ch, RackPattern, RackRow, RackState};
    let tc = TRACK_COLOURS;
    let chans: [(&str, &str, Color, &[usize]); 4] = [
        ("Kick", "kick", tc[3], &[0, 4, 8, 12]),
        ("Snare", "snare", tc[1], &[]),
        ("Clap", "clap", tc[4], &[4, 12]),
        ("Closed Hat", "closedhat", tc[2], &[2, 6, 10, 14]),
    ];
    let mut channels = Vec::new();
    let mut rows = Vec::new();
    for (i, (name, src, col, on)) in chans.iter().enumerate() {
        let id = i as i64 + 1;
        channels.push(Ch {
            id,
            name: (*name).into(),
            source: (*src).into(),
            colour: colour_u32(*col),
            volume: 1.0,
            pan: 0.0,
            mute: false,
            solo: false,
            route_track: -1,
            insert: 0,
        });
        rows.push(RackRow {
            channel: id,
            steps: on.iter().map(|k| (*k, 100, true)).collect(),
        });
    }
    RackState {
        channels,
        patterns: vec![RackPattern {
            id: 1,
            name: "Pattern 1".into(),
            steps: 16,
            colour: colour_u32(tc[0]),
            rows,
            note_sets: Vec::new(),
        }],
        selected_pattern: 1,
        selected_channel: 1,
        selected_step: None,
    }
}

/// The default demo pattern as a painter state (kept for the capture test).
pub fn beat_station_state(_p: &Palette) -> BeatStationState {
    let mut st = demo_state();
    st.rack = demo_rack();
    beat_station_view(&st)
}
