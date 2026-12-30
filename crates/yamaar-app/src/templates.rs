//! Built-in project templates (`ProjectTemplates::build` of the original, rebuilt from its documented layouts).
//! Tracks, 4-bar MIDI clips, sends, insert effects (default parameters plus the template's compressor settings), the Beat
//! Station rack, the inputs of the Recording template and the song settings (tempo, metronome, count-in, key) are created.

use yamaar_model::{Clip, Project, Send, Track, TrackKind};

const BLUE: u32 = 0xff4aa8ff;
const GREEN: u32 = 0xff3ecf8e;
const YELLOW: u32 = 0xffe9b949;
const ORANGE: u32 = 0xffff8a3d;
const PURPLE: u32 = 0xffc678dd;
const PINK: u32 = 0xfff06292;
const CYAN: u32 = 0xff26c6da;
const LIME: u32 = 0xff9ccc65;

pub const NAMES: [&str; 6] = [
    "Empty Project",
    "Beat Making",
    "Music Production",
    "Recording",
    "Mixing and Mastering",
    "MIDI Production",
];

struct B {
    p: Project,
    next_track: i64,
    next_clip: i64,
    bar: f64,
}

impl B {
    fn track(&mut self, name: &str, kind: TrackKind, colour: u32, parent: i64, height: f64) -> i64 {
        let id = self.next_track;
        self.next_track += 1;
        let mut t = Track::new(id, name, kind);
        t.colour = colour;
        t.parent_id = parent;
        t.height = height;
        self.p.tracks.push(t);
        id
    }
    fn get(&mut self, id: i64) -> &mut Track {
        self.p
            .tracks
            .iter_mut()
            .find(|t| t.id == id)
            .expect("track")
    }
    /// Adds an insert of `tag` with default parameters, `set` = (index, real value) overrides (compressor only).
    fn effect(&mut self, track: i64, tag: &str, set: &[(usize, f64)]) {
        let mut params: Vec<f64> = yamaar_dsp::params::default_params(tag)
            .unwrap_or_default()
            .into_iter()
            .map(f64::from)
            .collect();
        for &(i, v) in set {
            params[i] = match i {
                yamaar_dsp::params::COMP_THRESHOLD => (v + 60.0) / 60.0,
                _ => ((v - 1.0) / 19.0).max(0.0).sqrt(), // COMP_RATIO
            };
        }
        let t = self.get(track);
        let id = t.effects.len() as i64 + 1;
        let mut e = yamaar_model::Effect::new(id, yamaar_model::EffectKind::from_tag(tag), params);
        e.name = yamaar_ui::studio::insert_name(tag).to_string();
        t.effects.push(e);
    }
    /// The Beat Station kit (Kick / Snare / Clap / Closed Hat / Open Hat into the drum bus), the patterns "Beat 1" and
    /// "Fill", and a 4 bar "Beat 1" pattern clip on the pattern track.
    fn beat_rack(&mut self, bus: i64) {
        use yamaar_ui::rack::{RackChannel, RackPattern, RackRow, RackState};
        let chans = [
            (1, "Kick", "kick", ORANGE),
            (2, "Snare", "snare", GREEN),
            (3, "Clap", "clap", PURPLE),
            (4, "Closed Hat", "closedhat", YELLOW),
            (5, "Open Hat", "openhat", CYAN),
        ];
        let rows = |v: &[(i64, &[(usize, i32)])]| -> Vec<RackRow> {
            v.iter()
                .map(|(c, s)| RackRow {
                    channel: *c,
                    steps: s.iter().map(|(k, vel)| (*k, *vel, true)).collect(),
                })
                .collect()
        };
        let st = RackState {
            channels: chans
                .iter()
                .map(|(id, n, s, c)| RackChannel {
                    id: *id,
                    name: (*n).into(),
                    source: (*s).into(),
                    colour: *c,
                    volume: 1.0,
                    pan: 0.0,
                    mute: false,
                    solo: false,
                    route_track: bus,
                    insert: 0,
                })
                .collect(),
            patterns: vec![
                RackPattern {
                    id: 1,
                    name: "Beat 1".into(),
                    steps: 16,
                    colour: BLUE,
                    rows: rows(&[
                        (1, &[(0, 110), (7, 90), (10, 100)]),
                        (2, &[(4, 105), (12, 105)]),
                        (3, &[(12, 80)]),
                        (
                            4,
                            &[
                                (0, 70),
                                (2, 90),
                                (4, 70),
                                (6, 90),
                                (8, 70),
                                (10, 90),
                                (12, 70),
                            ],
                        ),
                        (5, &[(14, 80)]),
                    ]),
                    note_sets: Vec::new(),
                },
                RackPattern {
                    id: 2,
                    name: "Fill".into(),
                    steps: 16,
                    colour: ORANGE,
                    rows: rows(&[
                        (1, &[(0, 110), (8, 100)]),
                        (2, &[(4, 100), (10, 90), (12, 100), (14, 110)]),
                    ]),
                    note_sets: Vec::new(),
                },
            ],
            selected_pattern: 1,
            selected_channel: 1,
            selected_step: None,
        };
        crate::rack_io::write_rack(&mut self.p.raw, &st);
        if let Some(track) = self
            .p
            .tracks
            .iter()
            .find(|t| t.kind == TrackKind::Pattern)
            .map(|t| t.id)
        {
            let id = self.next_clip;
            self.next_clip += 1;
            let mut c = Clip::new_audio(id, track, "", 0.0, 16.0);
            c.kind = yamaar_model::ClipKind::Pattern;
            c.name = "Beat 1".into();
            c.source_length = c.length;
            c.raw.set("patternId", yamaar_core::Value::Num(1.0));
            self.p.clips.push(c);
        }
    }
    fn send(&mut self, from: i64, to: i64, level: f64) {
        let t = self.get(from);
        let id = t.sends.len() as i64 + 1;
        t.sends.push(Send::new(id, to, level, false));
    }
    fn midi_clip(&mut self, track: i64, name: &str) {
        let id = self.next_clip;
        self.next_clip += 1;
        let mut c = Clip::new_audio(id, track, "", 0.0, 4.0 * self.bar);
        c.kind = yamaar_model::ClipKind::Midi;
        c.name = name.into();
        c.source_length = c.length;
        self.p.clips.push(c);
    }
}

/// The project of template `name` (unknown names give the empty project) with the given tempo and time signature.
/// The settings a new project from a template is built with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tune {
    pub bpm: f64,
    pub sig_num: i64,
    pub sig_den: i64,
    pub metronome: bool,
    /// `true` when the user chose the tempo on the Dashboard's template page: it then replaces the template's own tempo.
    pub explicit: bool,
}

/// A new project from the named built-in template, with the open project's tempo and numerator (the template's own tempo
/// wins for "Beat Making", "Recording" and "MIDI Production").
pub fn build(name: &str, bpm: f64, sig_num: i64) -> Project {
    build_tuned(
        name,
        &Tune {
            bpm,
            sig_num,
            sig_den: 4,
            metronome: false,
            explicit: false,
        },
    )
}

/// A new project from the named built-in template with the given settings.
pub fn build_tuned(name: &str, tune: &Tune) -> Project {
    let (bpm, sig_num) = (tune.bpm, tune.sig_num);
    let mut b = B {
        p: {
            let mut p = Project::new(
                &format!("tpl-{}", name.to_lowercase().replace(' ', "-")),
                name,
            );
            // O-5 / ADR-0006: a new project is written as the current format from its first save
            p.version = yamaar_project::migrate::TARGET_VERSION;
            p
        },
        next_track: 1,
        next_clip: 1,
        bar: sig_num.clamp(1, 16) as f64,
    };
    let (a, m, f, r) = (
        TrackKind::Audio,
        TrackKind::Midi,
        TrackKind::Folder,
        TrackKind::Return,
    );
    match name {
        "Beat Making" => {
            b.track("Beats", TrackKind::Pattern, 0xff8a6cff, -1, 56.0);
            let bus = b.track("Drum Bus", a, ORANGE, -1, 72.0);
            b.effect(
                bus,
                "compressor",
                &[
                    (yamaar_dsp::params::COMP_THRESHOLD, -14.0),
                    (yamaar_dsp::params::COMP_RATIO, 3.0),
                ],
            );
            let bass = b.track("Bass", m, GREEN, -1, 72.0);
            b.midi_clip(bass, "Bass");
            b.beat_rack(bus);
        }
        "Music Production" => {
            let drums = b.track("Drums", f, ORANGE, -1, 72.0);
            for n in ["Kick", "Snare", "Hats"] {
                b.track(n, a.clone(), ORANGE, drums, 72.0);
            }
            let bass = b.track("Bass", m.clone(), GREEN, -1, 72.0);
            let keys = b.track("Keys", m.clone(), BLUE, -1, 72.0);
            let lead = b.track("Lead", m, PURPLE, -1, 72.0);
            let vox = b.track("Vocals", a, PINK, -1, 72.0);
            let verb = b.track("Reverb", r.clone(), CYAN, -1, 56.0);
            b.effect(verb, "reverb", &[]);
            let delay = b.track("Delay", r, LIME, -1, 56.0);
            b.effect(delay, "delay", &[]);
            for t in [keys, lead, vox] {
                b.send(t, verb, 0.35);
            }
            b.send(lead, delay, 0.25);
            b.send(vox, delay, 0.2);
            for (t, n) in [(bass, "Bass"), (keys, "Keys"), (lead, "Lead")] {
                b.midi_clip(t, n);
            }
        }
        "Recording" => {
            for (input, (n, c)) in [
                ("Vocal", PINK),
                ("Guitar", YELLOW),
                ("Bass DI", GREEN),
                ("Room", CYAN),
            ]
            .into_iter()
            .enumerate()
            {
                let t = b.track(n, a.clone(), c, -1, 72.0);
                b.get(t).input_channel = input as i64;
            }
            b.p.settings.count_in_bars = 1;
        }
        "Mixing and Mastering" => {
            let bus = b.track("Drum Bus", f, ORANGE, -1, 72.0);
            b.effect(bus, "compressor", &[(yamaar_dsp::params::COMP_RATIO, 2.0)]);
            for n in ["Kick", "Snare", "Overheads"] {
                let t = b.track(n, a.clone(), ORANGE, bus, 72.0);
                b.effect(t, "eq", &[]);
                b.effect(t, "compressor", &[]);
            }
            let verb = b.track("Reverb", r, CYAN, -1, 56.0);
            b.effect(verb, "reverb", &[]);
            for n in ["Bass", "Guitar", "Keys", "Lead Vocal", "Backing Vocals"] {
                let t = b.track(
                    n,
                    a.clone(),
                    if n.contains("Vocal") { PINK } else { BLUE },
                    -1,
                    72.0,
                );
                b.effect(t, "eq", &[]);
                b.effect(t, "compressor", &[]);
                if n.contains("Vocal") || n == "Keys" {
                    b.send(t, verb, 0.3);
                }
            }
        }
        "MIDI Production" => {
            for (n, c) in [
                ("Piano", BLUE),
                ("Bass", GREEN),
                ("Strings", PURPLE),
                ("Lead", YELLOW),
            ] {
                let t = b.track(n, m.clone(), c, -1, 72.0);
                b.midi_clip(t, n);
            }
        }
        _ => {}
    }
    let master = b.track("Master", TrackKind::Master, CYAN, -1, 56.0);
    if name == "Mixing and Mastering" {
        b.effect(master, "eq", &[]);
        b.effect(
            master,
            "compressor",
            &[
                (yamaar_dsp::params::COMP_THRESHOLD, -8.0),
                (yamaar_dsp::params::COMP_RATIO, 2.0),
            ],
        );
    }
    let mut p = b.p;
    p.settings.bpm = if tune.explicit {
        bpm
    } else {
        match name {
            "Beat Making" => 140.0,
            "Recording" => 100.0,
            "MIDI Production" => 110.0,
            _ => bpm,
        }
    }
    .clamp(20.0, 300.0);
    p.settings.sig_num = sig_num.clamp(1, 16);
    p.settings.sig_den = tune.sig_den.clamp(1, 16);
    // settings that were chosen by hand (`explicit`) are taken as they are
    p.settings.metronome_on =
        tune.metronome || !tune.explicit && matches!(name, "Recording" | "MIDI Production");
    if name == "MIDI Production" {
        crate::project_view::write_key(&mut p.settings, 0, 0, true); // C major, a key to snap to
    }
    p.settings.loop_start = 0.0;
    p.settings.loop_end = 4.0 * p.settings.sig_num as f64;
    p.settings.playhead_beats = 0.0;
    p
}
