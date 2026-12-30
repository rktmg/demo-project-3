//! The tempo track, automation clips, the strip under the tracks, takes, MIDI learn and the live Beat Station keyboard through the real
//! shell (ADR-0024 to ADR-0028): real mouse events, real menus, a scripted MIDI controller (a TEST DOUBLE), in both modes.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_core::Obj;
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_midi_io::scripted::Scripted;
use yamaar_model::autoclip::{self, value_at};
use yamaar_model::fx::{self, AutoTarget, Curve};
use yamaar_model::ids::ClipId;
use yamaar_model::recorded::{add_recorded_takes, RecordedTake};
use yamaar_model::routing::ChannelRef;
use yamaar_model::tempo::{self, Clock};
use yamaar_model::{midimap, rack, strip, takes, Asset, Clip, ClipKind, Project, Track, TrackKind};
use yamaar_ui::app::AppKey;
use yamaar_ui::arrangement::clip_rect;
use yamaar_ui::strip::{point_pos, take_row, Shows};
use yamaar_ui::studio::{arrangement_rows, lower_zone_rect};

mod support;
use support::mic::Mic;

const ARR: (f32, f32) = (550.0, 144.0);
const RULER_Y: f32 = 130.0;

struct Rig {
    sh: StudioShell,
    midi: Scripted,
    dir: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn asset(id: &str) -> Asset {
    Asset {
        id: id.into(),
        storage: "absolute".into(),
        path: format!("/nowhere/{id}.wav"),
        sample_rate: 48000.0,
        duration_seconds: 60.0,
        channels: 1,
        raw: Obj::new(),
        ..Default::default()
    }
}

/// 120 BPM: an audio track with one clip of eight beats, a MIDI track, the Master; Studio Mode is shown.
fn rig(change: impl FnOnce(&mut Project)) -> Rig {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("yamaar-song-{n}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("s", "S");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.settings.bpm = 120.0;
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Keys", TrackKind::Midi),
        Track::new(100, "Master", TrackKind::Master),
    ];
    p.assets.push(asset("a"));
    let mut c = Clip::new_audio(1, 1, "a", 0.0, 8.0);
    c.beat_lab_lane = 1;
    p.clips.push(c);
    change(&mut p);
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let midi = Scripted::new();
    midi.add_input("k", "Controller");
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(Mic(ManualBackend::default(), 11)),
        Box::new(midi.clone()),
        Some(dir.join("cfg")),
    ));
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.pump_devices();
    sh.app.clear_history();
    Rig { sh, midi, dir }
}

impl Rig {
    fn p(&self) -> &Project {
        self.sh.project().unwrap()
    }
    fn pump(&mut self) {
        self.sh.pump(Some(Duration::ZERO));
    }
    fn click(&mut self, (x, y): (f32, f32)) {
        self.sh.app.mouse_down(x, y);
        self.sh.app.mouse_up_at(Some((x, y)));
        self.pump();
    }
    fn double_click(&mut self, at: (f32, f32)) {
        self.click(at);
        self.click(at);
        self.sh.app.tick(1.0); // the next press is a click of its own
    }
    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.sh.app.mouse_down(from.0, from.1);
        let mid = ((from.0 + to.0) * 0.5, (from.1 + to.1) * 0.5);
        for (x, y) in [mid, to] {
            self.sh.app.mouse_drag(x, y);
            self.pump();
        }
        self.sh.app.mouse_up_at(Some(to));
        self.pump();
        self.sh.app.tick(1.0);
    }
    /// View > All Mixer Inserts: the Mixer shows the Inserts instead of the track strips, or the tracks again.
    fn toggle_inserts(&mut self) {
        self.sh
            .app
            .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
        self.pump();
        self.sh.app.tick(1.0);
    }
    fn x(&self, beat: f64) -> f32 {
        let v = &self.sh.app.studio.view;
        ARR.0 + (beat * v.ppb - v.scroll_x) as f32
    }
    fn on_clip(&self, id: i64, beat: f64) -> (f32, f32) {
        let st = &self.sh.app.studio;
        let c = st.clips.iter().find(|c| c.id == id).expect("shown");
        let r = clip_rect(&st.view, &arrangement_rows(st)[c.row], c);
        (self.x(c.start + beat), ARR.1 + r.y + 6.0)
    }
    fn menu(&mut self, at: (f32, f32), entry: &str) {
        assert!(self.sh.app.context_click(at.0, at.1), "no menu at {at:?}");
        for name in entry.split(" > ") {
            let items = self.sh.app.open_menu_levels();
            let found = items.iter().rfind(|i| i.0.starts_with(name));
            let r = found
                .unwrap_or_else(|| panic!("no {name:?} in {items:?}"))
                .1;
            let (x, y) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
            self.sh.app.mouse_move(x, y);
            if entry.ends_with(name) {
                self.click((x, y));
            }
        }
        self.sh.app.tick(1.0);
    }
    /// Answers the open prompt.
    fn answer(&mut self, text: &str) {
        for _ in 0..12 {
            self.sh.app.key(AppKey::Backspace);
        }
        for c in text.chars() {
            self.sh.app.text_input(c);
        }
        self.sh.app.key(AppKey::Enter);
        self.pump();
    }
    fn undo(&mut self) {
        assert!(self.sh.app.undo());
        self.pump();
    }
    fn cmd(&mut self, c: C) {
        self.sh.app.apply_command(c).unwrap();
        self.pump();
    }
    fn tempos(&self) -> Vec<(f64, f64)> {
        let v = tempo::changes(self.p());
        v.iter().map(|t| (t.beat, t.bpm)).collect()
    }
    /// The body of the strip under the tracks.
    fn strip_at(&self, beat: f64, value: f64) -> (f32, f32) {
        let st = &self.sh.app.studio;
        let r = st.strip_rects().expect("the strip is open");
        let at = fx::AutoPoint {
            beat,
            value,
            curve: None,
        };
        point_pos(r.body, &st.view, &at)
    }
    /// Turns the scripted controller's knob and waits until the window has it.
    fn knob(&mut self, channel: u8, cc: u8, value: u8) {
        self.midi.inject("k", &[0xB0 | (channel - 1), cc, value]);
        let end = Instant::now() + Duration::from_millis(400);
        while Instant::now() < end {
            self.sh.pump_devices();
            std::thread::sleep(Duration::from_millis(4));
        }
        self.pump();
    }
}

fn automation_clip(p: &Project) -> &Clip {
    let mut v = p.clips.iter().filter(|c| c.kind == ClipKind::Automation);
    v.next().expect("an automation clip")
}

#[test]
fn a_tempo_change_is_made_on_the_ruler_and_the_song_follows() {
    let mut r = rig(|_| {});
    let at = |r: &Rig, beat: f64| (r.x(beat) + 1.0, RULER_Y);
    r.menu(at(&r, 4.0), "Tempo change here...");
    r.answer("60");
    assert_eq!(r.tempos(), [(4.0, 60.0)]);
    // the tag is dragged along the ruler and double-clicked to type another tempo
    let tag = |r: &Rig, beat: f64| (r.x(beat) + 22.0, RULER_Y - 6.0);
    let (from, to) = (tag(&r, 4.0), tag(&r, 6.0));
    r.drag(from, to);
    assert_eq!(r.tempos(), [(6.0, 60.0)]);
    r.double_click(tag(&r, 6.0));
    r.answer("240");
    assert_eq!(r.tempos(), [(6.0, 240.0)]);
    // the header shows the tempo and the time at the playhead
    let now = |r: &mut Rig, beat: f64| {
        r.sh.app.set_playhead(beat, false);
        let h = &r.sh.app.studio.header;
        (h.bpm_now.clone().unwrap(), h.time.clone())
    };
    assert_eq!(now(&mut r, 2.0), ("120.00".into(), "00:01.000".into()));
    assert_eq!(now(&mut r, 10.0), ("240.00".into(), "00:04.000".into()));
    // a click on the header's tempo there edits this piece of the song, at the start it edits the project tempo
    r.click((600.0, 26.0));
    r.answer("60");
    assert_eq!(r.tempos(), [(6.0, 60.0)]);
    r.sh.app.set_playhead(0.0, false);
    r.click((600.0, 26.0));
    r.answer("100");
    assert_eq!((r.p().settings.bpm, r.tempos()), (100.0, vec![(6.0, 60.0)]));
    r.undo();
    r.undo();
    assert_eq!(
        (r.p().settings.bpm, r.tempos()),
        (120.0, vec![(6.0, 240.0)])
    );
    // a refused tempo changes nothing
    r.double_click(tag(&r, 6.0));
    r.answer("900");
    assert_eq!(r.tempos(), [(6.0, 240.0)]);
    r.menu(tag(&r, 6.0), "Delete tempo change");
    assert!(r.tempos().is_empty() && r.sh.app.studio.header.bpm_now.is_none());
    r.undo();
    assert_eq!(r.tempos(), [(6.0, 240.0)]);
}

#[test]
fn audio_keeps_its_place_when_it_is_split_or_trimmed_across_a_tempo_change() {
    let mut r = rig(|p| tempo::set(p, 4.0, 60.0).unwrap());
    // beat 6 is 2 s + 2 s into the clip
    r.sh.app.set_playhead(6.0, false);
    r.menu(r.on_clip(1, 2.0), "Split at playhead");
    let right = r.p().clips.iter().max_by_key(|c| c.id).unwrap();
    assert_eq!((right.start, right.length), (6.0, 2.0));
    assert!((right.source_offset_seconds - 4.0).abs() < 1e-9);
    let id = right.id;
    // its left edge one beat back: one second at 60 BPM
    let (x, y) = r.on_clip(id, 0.0);
    r.drag((x + 1.0, y), (r.x(5.0) + 1.0, y));
    let c = r.p().clips.iter().find(|c| c.id == id).unwrap();
    assert_eq!((c.start, c.length), (5.0, 3.0));
    assert!((c.source_offset_seconds - 3.0).abs() < 1e-9, "{c:?}");
}

/// The fader of Insert 1 while the Mixer shows all Inserts.
fn insert_fader() -> (f32, f32) {
    let z = lower_zone_rect();
    (z.x + 62.0, z.y + 200.0)
}

#[test]
fn an_automation_clip_is_made_from_a_fader_drawn_in_the_strip_and_shown() {
    let mut r = rig(|_| {});
    r.toggle_inserts();
    r.sh.app.studio.open_page = 0;
    r.menu(insert_fader(), "New automation clip");
    let c = automation_clip(r.p()).clone();
    let target = AutoTarget::Volume(ChannelRef::Insert(1));
    assert_eq!(autoclip::target_of(&c), Some(target));
    assert_eq!((c.start, c.length), (0.0, 16.0));
    assert_eq!(c.name, "Insert 1 - Volume");
    let shows = |r: &Rig| r.sh.app.studio.strip.as_ref().map(|s| s.shows);
    assert_eq!(shows(&r), Some(Shows::Clip(c.id)), "its curve opened");
    assert_eq!(autoclip::points_of(&c).len(), 1, "it holds the fader");
    // a double click adds a point, a drag moves it, each is one step
    r.double_click(r.strip_at(8.0, 0.2));
    let curve = |r: &Rig| -> Vec<(f64, f64)> {
        let p = autoclip::points_of(automation_clip(r.p()));
        p.iter()
            .map(|q| (q.beat, (q.value * 50.0).round() / 50.0))
            .collect()
    };
    assert_eq!(curve(&r), [(0.0, 0.8), (8.0, 0.2)]);
    let (from, to) = (r.strip_at(8.0, 0.2), r.strip_at(4.0, 0.5));
    r.drag(from, to);
    assert_eq!(curve(&r), [(0.0, 0.8), (4.0, 0.5)]);
    r.menu(r.strip_at(2.0, 0.1), "Hold, then jump");
    assert_eq!(
        autoclip::points_of(automation_clip(r.p()))[0].curve,
        Some(Curve::Hold)
    );
    r.undo();
    r.undo();
    assert_eq!(curve(&r), [(0.0, 0.8), (8.0, 0.2)]);

    // Studio Mode: the same clip on a track of its own, with its curve; it moves and is copied like any clip
    r.toggle_inserts();
    let track = r.p().track(c.track_id).unwrap();
    assert_eq!(
        (track.name.as_str(), track.kind.clone()),
        ("Automation", TrackKind::Pattern)
    );
    assert_eq!(r.sh.app.studio.song.auto_clips[&c.id].points.len(), 2);
    r.click(r.on_clip(c.id, 1.0));
    let (from, to) = (r.on_clip(c.id, 1.0), r.on_clip(c.id, 5.0));
    r.drag(from, to);
    assert_eq!(automation_clip(r.p()).start, 4.0);
    r.menu(r.on_clip(c.id, 1.0), "Duplicate");
    let all: Vec<&Clip> = r
        .p()
        .clips
        .iter()
        .filter(|c| c.kind == ClipKind::Automation)
        .collect();
    assert_eq!(all.len(), 2);
    assert_eq!(autoclip::points_of(all[0]), autoclip::points_of(all[1]));
    r.undo();
    // split: both halves play their part of one curve
    r.sh.app.set_playhead(8.0, false);
    r.menu(r.on_clip(c.id, 1.0), "Split at playhead");
    let v = autoclip::resolve(r.p()).unwrap();
    let lane = fx::lane_full(&v, target).unwrap();
    for (beat, want) in [(6.0, 0.65), (8.0, 0.5), (11.99, 0.2), (20.0, 0.2)] {
        let got = value_at(&lane, beat).unwrap();
        assert!((got - want).abs() < 0.02, "{beat}: {got}");
    }
    r.undo();
    // the selected clip is given another control: here the fader of the track "Vox"
    r.click(r.on_clip(c.id, 1.0));
    r.menu(insert_fader(), "Give this control to the selected");
    let given = automation_clip(r.p());
    let vox = AutoTarget::Volume(ChannelRef::TrackStrip(1));
    assert_eq!(autoclip::target_of(given), Some(vox));
    assert_eq!(given.name, "Vox - Volume");
    r.undo();
    assert_eq!(autoclip::target_of(automation_clip(r.p())), Some(target));
    // the last word is Delete, from the mode it was not made in
    r.click(r.on_clip(c.id, 1.0));
    r.sh.app.key(AppKey::Delete);
    r.pump();
    assert!(r.p().clips.iter().all(|c| c.kind != ClipKind::Automation));
    assert!(
        r.sh.app.studio.strip.is_none(),
        "the strip closes with its clip"
    );
}

#[test]
fn the_knob_of_an_effect_on_an_insert_has_a_lane_on_screen_and_writes_into_it() {
    let mut r = rig(|p| {
        let n = ChannelRef::Insert(1);
        fx::add_effect(p, n, yamaar_model::EffectKind::Reverb, vec![0.5; 5]).unwrap();
    });
    let knob = AutoTarget::Effect {
        channel: ChannelRef::Insert(1),
        effect: 1,
        param: 0,
    };
    r.toggle_inserts();
    r.sh.app.studio.inserts.selected = 1;
    r.sh.app.studio.open_page = 3;
    r.pump();
    let at = {
        let z = lower_zone_rect();
        let card = yamaar_ui::plugins::editor_rect(z.w, z.h);
        let lay = yamaar_ui::fxeditor::editor_layout(card, "reverb", 0);
        let k = lay.knobs.iter().find(|(p, _)| *p == 0).unwrap().1;
        (z.x + k.x + k.w * 0.5, z.y + k.y + k.h * 0.5)
    };
    r.menu(at, "Show automation lane");
    assert_eq!(
        r.sh.app.studio.strip.as_ref().unwrap().shows,
        Shows::Lane(knob)
    );
    r.double_click(r.strip_at(2.0, 0.25));
    r.double_click(r.strip_at(6.0, 0.75));
    let lane = |r: &Rig| fx::lane_points(r.p(), knob).unwrap();
    assert_eq!(lane(&r).iter().map(|p| p.0).collect::<Vec<_>>(), [2.0, 6.0]);
    // Studio Mode shows the same lane; Delete removes the point that is selected
    r.toggle_inserts();
    r.click(r.strip_at(6.0, 0.75));
    r.sh.app.key(AppKey::Delete);
    r.pump();
    assert_eq!(lane(&r).len(), 1);
    r.undo();
    assert_eq!(lane(&r).len(), 2);
    // the lane becomes an automation clip from the first bar to the last point, in one step
    r.menu(r.strip_at(4.0, 0.1), "Turn into an automation clip");
    assert!(lane(&r).is_empty());
    let c = automation_clip(r.p());
    assert_eq!((c.start, c.length), (0.0, 8.0));
    r.undo();
    assert_eq!(lane(&r).len(), 2);
    assert!(r.p().clips.iter().all(|c| c.kind != ClipKind::Automation));

    // Automation Write: turning the knob while the song plays writes what it does. The clicks on the lane selected its
    // track, so the Insert is selected again, as a click on its strip does
    r.toggle_inserts();
    r.sh.app.studio.open_page = 3;
    for t in r.sh.app.studio.tracks.iter_mut() {
        t.header.selected = false;
    }
    r.sh.app.select_insert(1);
    r.pump();
    r.sh.app.studio.header.auto_write = true;
    r.sh.app.studio.header.playing = true;
    r.sh.app.studio.view.playhead_beats = 3.0;
    r.sh.app.mouse_down(at.0, at.1);
    r.sh.app.mouse_drag(at.0, at.1 - 30.0);
    r.sh.app.studio.view.playhead_beats = 4.0;
    r.sh.app.mouse_drag(at.0, at.1 - 60.0);
    r.sh.app.mouse_up_at(Some((at.0, at.1 - 60.0)));
    r.sh.app.studio.header.playing = false;
    r.pump();
    let written = lane(&r);
    let inside: Vec<_> = written
        .iter()
        .filter(|p| (3.0..=4.0).contains(&p.0))
        .collect();
    assert!(
        inside.len() >= 2 && inside[0].1 < inside[1].1,
        "{written:?}"
    );
    r.undo();
    assert_eq!(lane(&r).len(), 2, "one step");
}

#[test]
fn takes_are_chosen_by_dragging_over_them() {
    let mut r = rig(|p| {
        p.clips.clear();
        for (n, start, length) in [(1, 0.0, 8.0), (2, 0.0, 8.0)] {
            let take = RecordedTake {
                track_id: 1,
                path: format!("/nowhere/Take {n}.wav"),
                channels: 1,
                sample_rate: 48000.0,
                duration_seconds: 10.0,
                start_beats: start,
                length_beats: length,
                offset_seconds: 0.0,
            };
            add_recorded_takes(p, &[take]);
        }
    });
    let id = r.p().clips[0].id;
    r.menu(r.on_clip(id, 1.0), "Show takes");
    let group = takes::groups(r.p())[0].id;
    let rows = |r: &Rig, k: usize, beat: f64| {
        let rects = r.sh.app.studio.strip_rects().unwrap();
        (r.x(beat), take_row(&rects, k).y + 12.0)
    };
    let heard = |r: &Rig| -> Vec<(f64, f64, i64)> {
        let g = takes::group(r.p(), group).unwrap();
        g.comp.iter().map(|c| (c.from, c.to, c.take)).collect()
    };
    let before = yamaar_project::write_project_string(r.p());
    r.drag(rows(&r, 0, 2.0), rows(&r, 0, 4.0));
    assert_eq!(heard(&r), [(0.0, 2.0, 2), (2.0, 4.0, 1), (4.0, 8.0, 2)]);
    assert_eq!(r.p().clips.len(), 3);
    // the clips are ordinary clips of both modes
    assert_eq!(r.sh.app.studio.clips.len(), 3);
    assert!(r.sh.app.studio.strip.is_some());
    r.double_click(rows(&r, 0, 6.0));
    assert_eq!(heard(&r), [(0.0, 8.0, 1)]);
    r.undo();
    r.undo();
    assert_eq!(yamaar_project::write_project_string(r.p()), before);
    r.menu(rows(&r, 0, 6.0), "Rename take...");
    r.answer("Warm-up");
    assert_eq!(takes::group(r.p(), group).unwrap().takes[0].name, "Warm-up");
    r.menu(rows(&r, 0, 6.0), "Keep what is chosen");
    assert!(takes::groups(r.p()).is_empty() && r.sh.app.studio.strip.is_none());
}

#[test]
fn a_hardware_knob_is_learned_moves_its_control_and_is_one_step() {
    let mut r = rig(|_| {});
    r.toggle_inserts();
    r.sh.app.studio.open_page = 0;
    let target = AutoTarget::Volume(ChannelRef::Insert(1));
    let volume = |r: &Rig| yamaar_model::inserts::insert_settings(r.p(), 1).volume;
    r.menu(insert_fader(), "MIDI learn");
    r.knob(3, 21, 64);
    let learned = midimap::Knob { channel: 3, cc: 21 };
    assert_eq!(midimap::knob_of(r.p(), target), Some(learned));
    assert_eq!(volume(&r), 1.0, "learning moves nothing");
    for v in [10, 60, 127] {
        r.knob(3, 21, v);
    }
    assert!((volume(&r) - 1.25).abs() < 1e-9);
    assert_eq!(
        r.sh.app.studio.inserts.record(1).volume,
        1.25,
        "and on screen"
    );
    r.knob(3, 22, 0);
    assert!(
        (volume(&r) - 1.25).abs() < 1e-9,
        "another knob does nothing"
    );
    for _ in 0..10 {
        r.sh.app.tick(0.1);
    }
    r.undo();
    assert_eq!(volume(&r), 1.0, "the whole movement is one step");
    // Studio Mode: the knob goes on working; forgetting it ends that
    r.toggle_inserts();
    r.knob(3, 21, 0);
    assert_eq!(volume(&r), 0.0);
    r.toggle_inserts();
    r.menu(insert_fader(), "Forget this MIDI knob");
    r.knob(3, 21, 100);
    assert_eq!(volume(&r), 0.0);
    // Escape ends a learn that is waiting
    r.menu(insert_fader(), "MIDI learn");
    assert!(r.sh.app.midi_learning() && r.sh.app.key(AppKey::Escape));
    r.knob(3, 21, 100);
    assert!(midimap::all(r.p()).is_empty());
}

#[test]
fn a_track_fader_can_be_learned_and_its_automation_is_written_by_the_knob() {
    let mut r = rig(|_| {});
    r.sh.app.studio.open_page = 0;
    let z = lower_zone_rect();
    let target = AutoTarget::Volume(ChannelRef::TrackStrip(1));
    r.menu((z.x + 62.0, z.y + 200.0), "MIDI learn");
    r.knob(1, 7, 100);
    assert!(midimap::knob_of(r.p(), target).is_some());
    let st = &mut r.sh.app.studio;
    (st.header.auto_write, st.header.playing) = (true, true);
    st.view.playhead_beats = 4.0;
    r.sh.app
        .midi_knobs_moved(&[(midimap::Knob { channel: 1, cc: 7 }, 0)]);
    r.sh.app.studio.view.playhead_beats = 5.0;
    r.sh.app
        .midi_knobs_moved(&[(midimap::Knob { channel: 1, cc: 7 }, 127)]);
    r.sh.app.studio.header.playing = false;
    for _ in 0..10 {
        r.sh.app.tick(0.1);
    }
    r.pump();
    let lane = fx::lane_points(r.p(), target).unwrap();
    assert_eq!(lane.first().map(|p| p.1), Some(0.0), "{lane:?}");
    assert_eq!(lane.last().map(|p| p.1), Some(1.0));
    assert_eq!(r.sh.app.studio.tracks[0].lane.volume.len(), lane.len());
    r.undo();
    assert!(fx::lane_points(r.p(), target).unwrap().is_empty());
}

#[test]
fn the_computer_keyboard_plays_the_selected_beat_station_channel() {
    let mut r = rig(|p| {
        rack::add_channel(p, "Lead", "synth", 0, None).unwrap();
        rack::add_channel(p, "Kick", "kick", 0, None).unwrap();
    });
    let ids: Vec<i64> = {
        let k = rack::Rack::read(&r.p().raw).unwrap();
        k.channels.iter().map(|c| c.id.get()).collect()
    };
    r.sh.app.studio.open_page = 0;
    r.sh.app.studio.rack.selected_channel = ids[0];
    assert_eq!(
        r.sh.app.live_rack_channel(),
        None,
        "Studio Mode, Beat Station closed"
    );
    r.sh.app.studio.open_page = 5;
    assert_eq!(r.sh.app.live_rack_channel(), Some(ids[0]));
    r.sh.app.studio.rack.selected_channel = ids[1];
    assert_eq!(r.sh.app.live_rack_channel(), Some(ids[1]));
    r.sh.pump_devices();
    let text = &r.sh.app.studio.settings.keyboard.target;
    assert_eq!(text, "Kick (Beat Station channel)");
    // an armed MIDI track goes first
    r.cmd(C::Track(yamaar_edit::Command::SetArm {
        track: 2,
        value: true,
    }));
    assert_eq!(r.sh.app.live_rack_channel(), None);
}

#[test]
fn everything_new_is_in_the_file_and_comes_back() {
    let mut r = rig(|_| {});
    let knob = midimap::Knob { channel: 1, cc: 74 };
    let target = AutoTarget::Pan(ChannelRef::TrackStrip(1));
    r.cmd(C::SetTempoChange {
        beat: 8.0,
        bpm: 90.0,
    });
    r.cmd(C::SetMidiKnob {
        target,
        knob: Some(knob),
    });
    r.cmd(C::AddAutomationClip {
        target,
        name: "Pan".into(),
        start: 0.0,
        length: 4.0,
        points: None,
        track: None,
        lane: 0,
    });
    let text = yamaar_project::write_project_string(r.p());
    let back = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(yamaar_project::write_project_string(&back), text);
    assert_eq!(Clock::of(&back).bpm_at(9.0), 90.0);
    assert_eq!(midimap::knob_of(&back, target), Some(knob));
    let c = automation_clip(&back);
    assert_eq!(autoclip::target_of(c), Some(target));
    let id = ClipId::new(c.id);
    let mut p = back.clone();
    assert!(autoclip::set_points(&mut p, id, vec![]).is_err());
    assert!(strip::exists(&back, target.channel()));
}
