//! G02: the Mixer Inserts (View > All Mixer Inserts) through the real shell with real mouse and keyboard events. The strips show the project's
//! Insert model (stand-alone Inserts and Inserts that are the strip of a track), every control writes the project, the project
//! renders through the same `Renderer` the live engine and the export use, and each edit is undone, redone, saved and opened
//! again. AUTOMATED headless tests: no audio device is opened, nothing is drawn on a screen.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_core::Obj;
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_gfx::Rect;
use yamaar_media::{AudioBuffer, SampleFormat};
use yamaar_model::inserts::{self, InsertSettings};
use yamaar_model::{Asset, Clip, EffectKind, Project, Track, TrackKind};
use yamaar_ui::app::AppKey;
use yamaar_ui::mixer::{strip_geometry, MASTER_GAP, MASTER_W, SCROLL_H, STRIP_W};
use yamaar_ui::studio::{insert_strip, lower_zone_rect};

const RATE: u32 = 48000;
const FRAMES: usize = 24000;

fn dir(tag: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!(
        "yamaar-ins-{tag}-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn tone(freq: f64, amp: f32) -> AudioBuffer {
    let v: Vec<f32> = (0..FRAMES)
        .map(|i| {
            (amp as f64 * (2.0 * std::f64::consts::PI * freq * i as f64 / RATE as f64).sin()) as f32
        })
        .collect();
    AudioBuffer {
        sample_rate: RATE,
        channels: vec![v.clone(), v],
    }
}

/// Master, an audio track 1 with clip 10 and an audio track 2 with clip 20 (both from beat 0, one beat long).
fn project(dir: &Path) -> Project {
    std::fs::write(
        dir.join("a.wav"),
        yamaar_media::wav::write(&tone(440.0, 0.5), SampleFormat::Pcm16, None).unwrap(),
    )
    .unwrap();
    std::fs::write(
        dir.join("b.wav"),
        yamaar_media::wav::write(&tone(660.0, 0.4), SampleFormat::Pcm16, None).unwrap(),
    )
    .unwrap();
    let mut p = Project::new("ins", "Ins");
    p.version = yamaar_project::migrate::TARGET_VERSION; // a current-format project: saving it asks nothing (ADR-0006)
    p.settings.bpm = 120.0;
    p.tracks = vec![
        Track::new(1, "T1", TrackKind::Audio),
        Track::new(2, "T2", TrackKind::Audio),
        Track::new(100, "Master", TrackKind::Master),
    ];
    for (id, f) in [("a", "a.wav"), ("b", "b.wav")] {
        p.assets.push(Asset {
            id: id.into(),
            storage: "external".into(),
            path: dir.join(f).to_string_lossy().into(),
            relative_path: f.into(),
            sample_rate: f64::from(RATE),
            duration_seconds: FRAMES as f64 / f64::from(RATE),
            channels: 2,
            raw: Obj::new(),
        });
    }
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 1.0));
    p.clips.push(Clip::new_audio(20, 2, "b", 0.0, 1.0));
    p
}

struct Rig {
    sh: StudioShell,
    path: PathBuf,
    dir: PathBuf,
}

fn open(dir: &Path, p: &Project) -> Rig {
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    Rig {
        sh,
        path,
        dir: dir.to_path_buf(),
    }
}

/// Beat Lab, with `edit` applied to the project before it is opened.
fn rig(tag: &str, edit: impl FnOnce(&mut Project)) -> Rig {
    let d = dir(tag);
    let mut p = project(&d);
    edit(&mut p);
    let mut r = open(&d, &p);
    r.flip();
    assert!(r.sh.app.studio.all_inserts);
    r
}

fn render(p: &Project, dir: &Path) -> Vec<f32> {
    let mut s = MemorySources::new();
    let (a, b) = (tone(440.0, 0.5), tone(660.0, 0.4));
    s.insert("a", a);
    s.insert("b", b);
    let _ = dir;
    let r = render_project(
        p,
        &s,
        &RenderSettings {
            sample_rate: RATE,
            tail_seconds: 0.0,
            ..Default::default()
        },
    );
    assert!(
        !r.warnings.iter().any(|w| w.contains("nsert")),
        "{:?}",
        r.warnings
    );
    r.audio.channels[0].clone()
}

fn rms(v: &[f32]) -> f64 {
    (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}

fn mixer_area() -> Rect {
    Rect::new(
        yamaar_ui::studio::side_w(),
        yamaar_ui::studio::mixer_y(),
        yamaar_ui::studio::vw() - yamaar_ui::studio::side_w(),
        yamaar_ui::studio::vh() - 24.0 - yamaar_ui::studio::mixer_y(),
    )
}

impl Rig {
    fn pump(&mut self) {
        self.sh.pump(Some(Duration::ZERO));
    }
    fn p(&self) -> &Project {
        self.sh.project().unwrap()
    }
    fn text(&self) -> String {
        yamaar_project::write_project_string(self.p())
    }
    fn flip(&mut self) {
        self.sh
            .app
            .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
        self.pump();
    }
    fn click(&mut self, x: f32, y: f32) {
        self.sh.app.mouse_down(x, y);
        self.sh.app.mouse_up_at(Some((x, y)));
        self.pump();
    }
    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.sh.app.mouse_down(from.0, from.1);
        self.sh
            .app
            .mouse_drag((from.0 + to.0) * 0.5, (from.1 + to.1) * 0.5);
        self.sh.app.mouse_drag(to.0, to.1);
        self.sh.app.mouse_up_at(Some(to));
        self.pump();
    }
    /// The strip of Insert `n` as the Mixer draws it.
    fn strip(&self, n: i64) -> yamaar_ui::mixer::StripState {
        insert_strip(&self.sh.app.studio, n)
    }
    /// Screen position of a control of strip `n` (it must be in view).
    fn at(&self, n: i64, pick: impl Fn(&yamaar_ui::mixer::StripGeometry) -> Rect) -> (f32, f32) {
        let st = &self.sh.app.studio;
        let k = n - st.inserts.first.max(1);
        assert!(
            k >= 0 && (k as f32) * STRIP_W < mixer_area().w - MASTER_W - MASTER_GAP,
            "Insert {n} is not in view"
        );
        let a = mixer_area();
        let g = strip_geometry(STRIP_W, a.h - SCROLL_H, &self.strip(n));
        let r = pick(&g);
        (
            a.x + k as f32 * STRIP_W + r.x + r.w * 0.5,
            a.y + r.y + r.h * 0.5,
        )
    }
    fn mute(&mut self, n: i64) {
        let (x, y) = self.at(n, |g| g.mute);
        self.click(x, y);
    }
    fn solo(&mut self, n: i64) {
        let (x, y) = self.at(n, |g| g.solo);
        self.click(x, y);
    }
    /// Screen position of a stand-alone Insert's effect row `slot` (0-based chain position in view).
    fn fx_row(&self, n: i64, slot: usize) -> (f32, f32) {
        let a = mixer_area();
        let k = n - self.sh.app.studio.inserts.first.max(1);
        (
            a.x + k as f32 * STRIP_W + 5.0 + (STRIP_W - 11.0) * 0.5,
            a.y + yamaar_ui::mixer::HEADER_H + slot as f32 * yamaar_ui::mixer::SLOT_PITCH + 7.5,
        )
    }
    /// Screen position of a stand-alone Insert's "+ Sends" row.
    fn sends_row(&self, n: i64) -> (f32, f32) {
        let a = mixer_area();
        let k = n - self.sh.app.studio.inserts.first.max(1);
        (
            a.x + k as f32 * STRIP_W + STRIP_W * 0.5,
            a.y + yamaar_ui::mixer::EFFECTS_BOTTOM + yamaar_ui::mixer::SENDS_H * 0.5,
        )
    }
    fn bypass(&mut self, n: i64) {
        let a = mixer_area();
        let k = n - self.sh.app.studio.inserts.first.max(1);
        self.click(
            a.x + k as f32 * STRIP_W + STRIP_W - 21.0 + 7.0,
            a.y + 6.0 + 7.0,
        );
    }
    /// A click on an Insert selector opens its menu (the original's `showMenu`); "Type a number..." starts typing.
    fn pick_menu_item(&mut self, id: u32) {
        let items = self
            .sh
            .app
            .insert_menu_items()
            .expect("the selector menu is open");
        let (_, _, r) = items
            .iter()
            .find(|(i, _, _)| *i == id)
            .cloned()
            .expect("the item is listed");
        self.click(r.x + r.w * 0.5, r.y + r.h * 0.5);
    }
    fn type_at(&mut self, x: f32, y: f32, text: &str) {
        self.click(x, y);
        self.pick_menu_item(u32::MAX);
        self.type_in(text);
    }
    fn type_in(&mut self, text: &str) {
        for ch in text.chars() {
            self.sh.app.text_input(ch);
        }
        assert!(self.sh.app.key(AppKey::Enter));
        self.pump();
    }
    fn save_and_reload(&mut self) {
        self.sh.app.save_requested = true;
        self.pump();
        let path = self.path.to_str().unwrap().to_string();
        self.sh.load_project(&path, false).unwrap();
        self.pump();
    }
    fn undo(&mut self) {
        assert!(self.sh.app.undo(), "nothing to undo");
        self.pump();
    }
    fn redo(&mut self) {
        assert!(self.sh.app.redo(), "nothing to redo");
        self.pump();
    }
    fn status(&self) -> String {
        self.sh.app.studio.status_message.clone()
    }
    fn record(&self, n: i64) -> Option<InsertSettings> {
        self.p()
            .inserts
            .iter()
            .find(|r| r.index == n)
            .map(|r| r.settings)
    }
    fn render(&self) -> Vec<f32> {
        render(self.p(), &self.dir)
    }
}

fn routed(n: i64) -> impl FnOnce(&mut Project) {
    move |p: &mut Project| {
        p.clips[0].insert_index = n;
        // one clip only: the sound of the Insert is then the whole sound
        p.clips.retain(|c| c.id == 10);
    }
}

#[test]
fn the_mixer_shows_the_projects_inserts_and_looking_changes_nothing() {
    let mut r = rig("shown", |p| {
        p.clips[0].insert_index = 3;
        inserts::set_insert_settings(
            p,
            3,
            InsertSettings {
                volume: 0.5,
                pan: -0.25,
                mute: false,
                solo: true,
            },
        )
        .unwrap();
    });
    let before = r.text();
    let s = r.strip(3);
    assert_eq!((s.fader, s.pan, s.mute, s.solo), (0.5, -0.25, false, true));
    assert_eq!(s.name, "Insert 3");
    assert!(
        !s.arm_disabled,
        "the clip's track plays into Insert 3, so R works"
    );
    let d = r.strip(2);
    assert_eq!((d.fader, d.pan, d.mute, d.solo), (1.0, 0.0, false, false));
    assert!(d.arm_disabled, "nothing plays into Insert 2");
    r.flip();
    r.flip();
    assert_eq!(r.text(), before, "switching modes writes nothing");
}

#[test]
fn mute_solo_fader_and_pan_of_a_standalone_insert_reach_the_project_and_the_render() {
    let mut r = rig("controls", routed(5));
    let base = rms(&r.render());
    assert!(base > 0.05, "the clip is audible at first: {base}");
    assert_eq!(r.record(5), None, "an untouched Insert has no record");

    r.mute(5);
    assert_eq!(r.record(5).map(|s| s.mute), Some(true));
    assert!(r.strip(5).mute);
    assert!(
        rms(&r.render()) < 1e-9,
        "the clip on a muted Insert is silent"
    );
    r.mute(5);
    assert_eq!(
        r.record(5),
        None,
        "back to the defaults: the record is dropped again"
    );
    assert!((rms(&r.render()) - base).abs() < 1e-9);
}

#[test]
fn a_mute_on_one_insert_leaves_the_clips_of_other_inserts_playing() {
    let mut r = rig("independent", |p| {
        p.clips[0].insert_index = 5;
        p.clips[1].insert_index = 6;
    });
    let both = rms(&r.render());
    r.mute(5);
    let only_b = rms(&r.render());
    r.mute(5);
    r.mute(6);
    let only_a = rms(&r.render());
    assert!(only_a > 0.05 && only_b > 0.05 && both > only_a && both > only_b);
    r.mute(5);
    assert!(rms(&r.render()) < 1e-9, "both Inserts muted: silent");
}

#[test]
fn solo_on_an_insert_silences_the_other_inserts_like_a_track_solo() {
    let mut r = rig("solo", |p| {
        p.clips[0].insert_index = 5;
        p.clips[1].insert_index = 6;
    });
    let both = r.render();
    r.solo(5);
    assert_eq!(r.record(5).map(|s| s.solo), Some(true));
    let solo = r.render();
    assert!(
        rms(&solo) < rms(&both) * 0.99,
        "Insert 6 is silenced by the solo of Insert 5"
    );
    assert!(rms(&solo) > 0.05);
}

#[test]
fn the_fader_and_the_pan_write_the_value_the_strip_shows() {
    let mut r = rig("faderpan", routed(4));
    let base = rms(&r.render());
    // a press in the middle of the fader, then a drag
    let (x, y) = r.at(4, |g| g.fader);
    r.drag((x, y), (x, y + 30.0));
    let shown = r.strip(4).fader;
    let stored = r.record(4).expect("a record").volume;
    assert!(
        (f64::from(shown) - stored).abs() < 1e-6,
        "{shown} vs {stored}"
    );
    assert!(shown < 1.0 && shown > 0.0);
    let now = rms(&r.render());
    assert!(
        (now / base - stored).abs() < 0.02,
        "the fader scales the Insert's signal: {} vs {stored}",
        now / base
    );
    // the pan knob
    let (px, py) = r.at(4, |g| g.pan);
    r.drag((px, py), (px + 40.0, py));
    let pan = f64::from(r.strip(4).pan);
    assert!(pan > 0.2, "{pan}");
    assert!((r.record(4).unwrap().pan - pan).abs() < 1e-6);
    // pan moves energy to the right channel only
    let mut s = MemorySources::new();
    s.insert("a", tone(440.0, 0.5));
    s.insert("b", tone(660.0, 0.4));
    let out = render_project(
        r.p(),
        &s,
        &RenderSettings {
            sample_rate: RATE,
            tail_seconds: 0.0,
            ..Default::default()
        },
    );
    assert!(
        rms(&out.audio.channels[1]) > rms(&out.audio.channels[0]) * 1.1,
        "panned right"
    );
}

#[test]
fn undo_and_redo_restore_the_mixer_and_the_routing() {
    let mut r = rig("undo", routed(5));
    let start = r.text();
    r.mute(5);
    let (x, y) = r.at(5, |g| g.fader);
    r.drag((x, y), (x, y + 25.0));
    let edited = r.text();
    assert_ne!(edited, start);
    r.undo(); // the fader
    assert_eq!(r.record(5).map(|s| (s.mute, s.volume)), Some((true, 1.0)));
    assert!(r.strip(5).mute);
    r.undo(); // the mute
    assert_eq!(r.text(), start, "the file is what it was, byte for byte");
    assert!(!r.strip(5).mute);
    assert!(rms(&r.render()) > 0.05);
    r.redo();
    r.redo();
    assert_eq!(r.text(), edited);
    assert!(rms(&r.render()) < 1e-9 || r.record(5).unwrap().volume < 1.0);
}

#[test]
fn inserts_and_routing_survive_save_and_reopen() {
    let mut r = rig("saved", routed(5));
    r.mute(5);
    let (x, y) = r.at(5, |g| g.fader);
    r.drag((x, y), (x, y + 25.0));
    let rec = r.record(5).unwrap();
    r.save_and_reload();
    let text = r.text();
    assert!(
        text.contains("beatLabInserts"),
        "the Insert record is in the file"
    );
    assert_eq!(r.record(5), Some(rec));
    assert_eq!(
        r.p().clips[0].insert_index,
        5,
        "the clip still plays through Insert 5"
    );
    r.flip(); // Beat Lab again after the reload
    let s = r.strip(5);
    assert!(s.mute && (f64::from(s.fader) - rec.volume).abs() < 1e-6);
    assert!(
        rms(&r.render()) < 1e-9,
        "a muted Insert stays muted after reopening"
    );
}

#[test]
fn a_legacy_file_with_insert_records_opens_unchanged_and_round_trips() {
    let d = dir("legacy");
    let mut p = project(&d);
    p.clips[0].insert_index = 7;
    inserts::set_insert_settings(
        &mut p,
        7,
        InsertSettings {
            volume: 0.8,
            pan: 0.5,
            mute: false,
            solo: false,
        },
    )
    .unwrap();
    inserts::set_insert_settings(
        &mut p,
        9,
        InsertSettings {
            mute: true,
            ..Default::default()
        },
    )
    .unwrap();
    let mut r = open(&d, &p);
    let before = r.text();
    r.flip();
    assert_eq!((r.strip(7).fader, r.strip(7).pan), (0.8, 0.5));
    r.flip();
    assert_eq!(
        r.text(),
        before,
        "opening and looking does not rewrite the Insert data"
    );
    r.save_and_reload();
    let key = |p: &Project| {
        p.inserts
            .iter()
            .map(|r| (r.index, r.settings))
            .collect::<Vec<_>>()
    };
    assert_eq!(key(r.p()), key(&p), "records are kept exactly");
    assert_eq!(r.p().clips[0].insert_index, 7);
}

#[test]
fn the_clip_selector_in_the_audio_editor_routes_the_clip_and_the_mixer_follows() {
    let mut r = rig("selector", |_| {});
    let i =
        r.sh.app
            .studio
            .clips
            .iter()
            .position(|c| c.id == 10)
            .unwrap();
    for (k, c) in r.sh.app.studio.clips.iter_mut().enumerate() {
        c.selected = k == i;
    }
    r.sh.app.studio.open_page = 4;
    r.pump();
    let st = yamaar_ui::studio::audio_editor_state(&r.sh.app.studio);
    let rect = st.insert_rect().expect("Beat Lab shows the selector");
    let z = lower_zone_rect();
    let (x, y) = (z.x + rect.x + rect.w * 0.5, z.y + rect.y + rect.h * 0.5);
    // a click without a drag opens the menu; "Type a number..." starts typing
    r.click(x, y);
    let first =
        r.sh.app
            .insert_menu_items()
            .and_then(|v| v.first().map(|i| i.1.clone()));
    assert_eq!(first.as_deref(), Some("No insert (the normal route)"));
    r.pick_menu_item(u32::MAX);
    assert!(yamaar_ui::studio::audio_editor_state(&r.sh.app.studio)
        .insert_editing
        .is_some());
    r.type_in("3");
    assert_eq!(r.p().clips[0].insert_index, 3);
    assert_eq!(
        r.p().tracks[0].insert_number,
        0,
        "the clip's Studio track keeps its own strip (ADR-0020)"
    );
    assert_eq!(
        yamaar_ui::studio::audio_editor_state(&r.sh.app.studio).insert_value,
        3
    );
    // Insert 3 is a channel of its own: its Mute is not the track's Mute
    r.sh.app.studio.open_page = 0;
    r.pump();
    assert!(
        !r.strip(3).bypass_disabled,
        "a fixed Insert has a chain bypass of its own"
    );
    r.mute(3);
    assert!(!r.p().tracks[0].mute, "the Studio track is not muted");
    assert!(yamaar_model::inserts::insert_settings(r.p(), 3).mute);
    assert!(
        rms(&r.render()) > 0.05,
        "only clip 10 is on the muted Insert; clip 20 still plays"
    );
    // undo: the mute, then the routing
    r.undo();
    assert!(!yamaar_model::inserts::insert_settings(r.p(), 3).mute);
    r.undo();
    assert_eq!(r.p().clips[0].insert_index, 0);
    assert_eq!(r.p().tracks[0].insert_number, 0);
    r.redo();
    assert_eq!(r.p().clips[0].insert_index, 3);
}

#[test]
fn a_drag_on_the_selector_changes_the_number_and_a_bad_entry_is_refused() {
    let mut r = rig("drag", |_| {});
    let i =
        r.sh.app
            .studio
            .clips
            .iter()
            .position(|c| c.id == 10)
            .unwrap();
    for (k, c) in r.sh.app.studio.clips.iter_mut().enumerate() {
        c.selected = k == i;
    }
    r.sh.app.studio.open_page = 4;
    r.pump();
    let rect = yamaar_ui::studio::audio_editor_state(&r.sh.app.studio)
        .insert_rect()
        .unwrap();
    let z = lower_zone_rect();
    let (x, y) = (z.x + rect.x + rect.w * 0.5, z.y + rect.y + rect.h * 0.5);
    r.drag((x, y), (x, y - 24.0)); // four steps up
    assert_eq!(r.p().clips[0].insert_index, 4);
    for bad in ["abc", "-1", "1000000001", "", "1.5"] {
        r.type_at(x, y, bad);
        assert_eq!(
            r.p().clips[0].insert_index,
            4,
            "{bad:?} was refused and the old value stays"
        );
        assert!(
            r.status().contains("not changed"),
            "{bad:?}: {}",
            r.status()
        );
    }
    // Escape cancels a typed number
    r.click(x, y);
    r.sh.app.text_input('9');
    r.sh.app.key(AppKey::Escape);
    r.pump();
    assert_eq!(r.p().clips[0].insert_index, 4);
    // the largest number is accepted
    r.type_at(x, y, "1000000000");
    assert_eq!(r.p().clips[0].insert_index, 1_000_000_000);
    // and 0 clears the routing
    r.type_at(x, y, "0");
    assert_eq!(r.p().clips[0].insert_index, 0);
}

#[test]
fn an_insert_with_its_own_settings_takes_a_clip_without_a_track_taking_its_number() {
    let mut r = rig("conflict", |p| {
        inserts::set_insert_settings(
            p,
            6,
            InsertSettings {
                volume: 0.4,
                ..Default::default()
            },
        )
        .unwrap();
    });
    let i =
        r.sh.app
            .studio
            .clips
            .iter()
            .position(|c| c.id == 10)
            .unwrap();
    for (k, c) in r.sh.app.studio.clips.iter_mut().enumerate() {
        c.selected = k == i;
    }
    r.sh.app.studio.open_page = 4;
    r.pump();
    let rect = yamaar_ui::studio::audio_editor_state(&r.sh.app.studio)
        .insert_rect()
        .unwrap();
    let z = lower_zone_rect();
    r.type_at(z.x + rect.x + 5.0, z.y + rect.y + 5.0, "6");
    assert_eq!(r.p().clips[0].insert_index, 6);
    assert_eq!(
        r.p().tracks[0].insert_number,
        0,
        "Insert 6 keeps its own fader: no track became Insert 6"
    );
    assert_eq!(r.record(6).map(|s| s.volume), Some(0.4));
    let loud = {
        let mut p = r.p().clone();
        inserts::set_insert_settings(&mut p, 6, InsertSettings::default()).unwrap();
        rms(&render(&p, &r.dir))
    };
    assert!(
        rms(&r.render()) < loud,
        "the clip plays through Insert 6's fader (0.4)"
    );
}

#[test]
fn chain_bypass_switches_a_standalone_inserts_effects_off_and_a_track_strip_refuses_it() {
    let mut r = rig("bypass", |p| {
        routed(5)(p);
        // Insert 5 is a channel record with an equalizer that boosts everything
        let mut c = Track::new(5, "Insert 5", TrackKind::Audio);
        let mut params: Vec<f64> = yamaar_ui::fxmath::default_params("eq")
            .unwrap()
            .iter()
            .map(|x| *x as f64)
            .collect();
        let n = params.len();
        params[n - 1] = 1.0; // output +12 dB
        c.effects
            .push(yamaar_model::Effect::new(1, EffectKind::Equalizer, params));
        p.insert_channels.push(c);
    });
    let with_fx = r.render();
    let dry = {
        let mut p = r.p().clone();
        p.insert_channels.clear();
        render(&p, &r.dir)
    };
    assert!(
        rms(&with_fx) > rms(&dry) * 1.5,
        "the chain is audible: {} vs {}",
        rms(&with_fx),
        rms(&dry)
    );
    assert_eq!(
        r.strip(5).inserts[0]
            .as_deref()
            .map(|s| s.contains("Equalizer") || !s.is_empty()),
        Some(true)
    );
    r.bypass(5);
    assert!(r.strip(5).bypass_on);
    assert!(inserts::insert_chain_bypass(r.p(), 5));
    let bypassed = r.render();
    assert!(
        (rms(&bypassed) - rms(&dry)).abs() < 1e-6,
        "the dry signal passes"
    );
    r.bypass(5);
    assert!((rms(&r.render()) - rms(&with_fx)).abs() < 1e-6);
    r.undo();
    r.undo();
    assert!(!inserts::insert_chain_bypass(r.p(), 5), "undone");
    // the switch is saved with the project and still passes the dry signal after reopening
    r.bypass(5);
    r.save_and_reload();
    assert!(inserts::insert_chain_bypass(r.p(), 5), "saved and reopened");
    assert!(r.strip(5).bypass_on);
    assert!((rms(&r.render()) - rms(&dry)).abs() < 1e-6);
}

#[test]
fn the_strip_row_scrolls_without_an_end_and_a_far_insert_comes_into_view() {
    let mut r = rig("scroll", |_| {});
    assert_eq!(r.sh.app.studio.inserts.first, 1);
    let a = mixer_area();
    let y = a.y + a.h * 0.5;
    // the wheel moves the row one strip at a time, the end of the row is never reached
    for _ in 0..40 {
        r.sh.app.wheel(a.x + 200.0, y, 0.0, 1.0);
    }
    assert!(
        r.sh.app.studio.inserts.first >= 30,
        "{}",
        r.sh.app.studio.inserts.first
    );
    let shown = yamaar_ui::studio::mixer_strips(&r.sh.app.studio).0;
    assert_eq!(
        shown[0].name,
        format!("Insert {}", r.sh.app.studio.inserts.first)
    );
    // the thumb is a real control: dragging it moves the row
    let before = r.sh.app.studio.inserts.first;
    let bar_y = a.y + a.h - SCROLL_H * 0.5;
    r.drag((a.x + 40.0, bar_y), (a.x + 10.0, bar_y));
    assert!(r.sh.app.studio.inserts.first != before || before == 1);
    // routing a clip to a far Insert selects and shows it
    let i =
        r.sh.app
            .studio
            .clips
            .iter()
            .position(|c| c.id == 10)
            .unwrap();
    for (k, c) in r.sh.app.studio.clips.iter_mut().enumerate() {
        c.selected = k == i;
    }
    r.sh.app.studio.open_page = 4;
    r.pump();
    let rect = yamaar_ui::studio::audio_editor_state(&r.sh.app.studio)
        .insert_rect()
        .unwrap();
    let z = lower_zone_rect();
    r.type_at(z.x + rect.x + 5.0, z.y + rect.y + 5.0, "5000");
    assert_eq!(r.sh.app.studio.inserts.selected, 5000);
    let first = r.sh.app.studio.inserts.first;
    let vis = yamaar_ui::insert_mixer::visible_count(a.w);
    assert!(
        (first..first + vis).contains(&5000),
        "Insert 5000 is in view: {first}"
    );
    assert_eq!(r.p().clips[0].insert_index, 5000);
}

#[test]
fn a_rack_channel_selector_plays_the_channel_through_that_insert() {
    let d = dir("rack");
    let p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let mut r = open(&d, &p);
    r.flip();
    r.sh.app.studio.open_page = 5;
    r.pump();
    let z = lower_zone_rect();
    let sel = yamaar_ui::beatstation::insert_selector(0);
    let (x, y) = (z.x + sel.x + sel.w * 0.5, z.y + sel.y + sel.h * 0.5);
    let id = r.sh.app.studio.rack.channels[0].id;
    r.type_at(x, y, "4");
    let ch = |r: &Rig| {
        let rack = r.p().raw.get("rack").and_then(|v| v.as_obj()).unwrap();
        rack.get("channels").and_then(|v| v.as_arr()).unwrap()[0]
            .as_obj()
            .unwrap()
            .get("insert")
            .map(|v| v.f64_or(0.0) as i64)
    };
    assert_eq!(ch(&r), Some(4), "channel {id} plays into Insert 4");
    assert_eq!(r.sh.app.studio.rack.channels[0].insert, 4);
    // muting Insert 4 is the same as muting the channel
    r.sh.app.studio.open_page = 0;
    r.pump();
    let mut sources = MemorySources::new();
    sources.insert("a", tone(440.0, 0.5));
    let go = |p: &Project| {
        render_project(
            p,
            &sources,
            &RenderSettings {
                sample_rate: RATE,
                tail_seconds: 0.0,
                ..Default::default()
            },
        )
        .audio
        .channels[0]
            .clone()
    };
    let open = go(r.p());
    r.mute(4);
    let muted_insert = go(r.p());
    assert!(
        rms(&muted_insert) < rms(&open),
        "the Insert's Mute silences the channel"
    );
    // the same project with the channel muted itself and no Insert
    let mut q = r.p().clone();
    let mut rs = yamaar_app::rack_io::read_rack(&q.raw);
    rs.channels[0].insert = 0;
    rs.channels[0].mute = true;
    assert!(yamaar_app::rack_io::write_rack(&mut q.raw, &rs));
    let muted_channel = go(&q);
    assert_eq!(
        muted_insert, muted_channel,
        "bit for bit the channel muted at its own M"
    );
    // undo: the mute of the Insert, then the channel's Insert
    r.undo();
    r.undo();
    assert_eq!(ch(&r), None, "the Insert key is gone again");
}

#[test]
fn the_record_arm_of_an_insert_arms_the_tracks_playing_into_it_and_is_disabled_with_none() {
    let mut r = rig("arm", routed(5));
    assert!(!r.strip(5).arm_disabled);
    assert!(r.strip(2).arm_disabled, "nothing plays into Insert 2");
    let before = r.text();
    // Insert 2: R is disabled, a click says why and changes nothing
    let (x, y) = r.at(2, |g| g.arm.expect("an R button"));
    r.click(x, y);
    assert_eq!(r.text(), before);
    assert!(
        r.status().contains("nothing plays into Insert 2"),
        "{}",
        r.status()
    );
    // Insert 5: R arms track 1 (the clip's track) and only that track
    let (x, y) = r.at(5, |g| g.arm.unwrap());
    r.click(x, y);
    let armed = |r: &Rig| {
        r.p()
            .tracks
            .iter()
            .filter(|t| t.armed)
            .map(|t| t.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(armed(&r), [1]);
    assert!(r.strip(5).armed);
    r.click(x, y);
    assert!(armed(&r).is_empty() && !r.strip(5).armed);
    r.click(x, y);
    r.undo();
    assert!(armed(&r).is_empty(), "undone");
}

#[test]
fn a_standalone_insert_strip_shows_the_meter_of_the_engine_strip_it_is_rendered_as() {
    let mut r = rig("meter", routed(5));
    // the id the Mixer reads is the id the engine renders Insert 5's strip under
    let id = inserts::standalone_strip_id(r.p(), 5);
    let routed_project = inserts::route_inserts(r.p()).expect("the clip routes through Insert 5");
    assert!(
        routed_project.tracks.iter().any(|t| t.id == id),
        "the engine renders Insert 5 at id {id}"
    );
    assert_eq!(
        r.sh.app.studio.inserts.virtual_base,
        inserts::virtual_base(r.p())
    );
    assert_eq!(r.strip(5).level, (0.0, 0.0), "silent before anything plays");
    // the engine's post-fader peak for that strip reaches the strip, another Insert gets nothing
    r.sh.app.set_track_peaks(&[(id, 0.6, 0.5)], 0.05);
    let lvl = r.strip(5).level;
    assert!(lvl.0 > 0.0 && lvl.1 > 0.0, "meter moved: {lvl:?}");
    assert_eq!(r.strip(6).level, (0.0, 0.0));
    // a peak that the engine stops reporting decays back to silence
    for _ in 0..200 {
        r.sh.app.set_track_peaks(&[], 0.05);
    }
    assert!(r.strip(5).level.0 < lvl.0);
}

#[test]
fn the_wheel_over_a_rack_channels_insert_selector_steps_its_number_as_one_undo_step() {
    // the Beat Making template has a rack with its channels
    let d = dir("rackwheel");
    let p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let mut r = open(&d, &p);
    r.flip();
    r.sh.app.studio.open_page = 5;
    r.pump();
    // the first Channel Rack channel in view: its selector is at this screen point
    let sel = yamaar_ui::beatstation::insert_selector(0);
    let z = lower_zone_rect();
    let (x, y) = (z.x + sel.x + sel.w * 0.5, z.y + sel.y + sel.h * 0.5);
    let before = r.sh.app.studio.rack.channels[0].insert;
    r.sh.app.wheel(x, y, 0.0, -1.0);
    let after = r.sh.app.studio.rack.channels[0].insert;
    assert_eq!(after, before + 1, "up raises the number by one");
    r.undo();
    assert_eq!(r.sh.app.studio.rack.channels[0].insert, before);
}

#[test]
fn the_selector_menu_lists_used_and_next_free_numbers_and_a_pick_is_one_undo_step() {
    let d = dir("menu");
    let p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let mut r = open(&d, &p);
    r.flip();
    r.sh.app.studio.open_page = 5;
    r.pump();
    let z = lower_zone_rect();
    let sel = yamaar_ui::beatstation::insert_selector(0);
    let (x, y) = (z.x + sel.x + sel.w * 0.5, z.y + sel.y + sel.h * 0.5);
    let labels = |r: &Rig| -> Vec<String> {
        r.sh.app
            .insert_menu_items()
            .map(|v| v.into_iter().map(|i| i.1).collect())
            .unwrap_or_default()
    };
    // nothing is used yet: the menu offers the first free number
    r.click(x, y);
    assert!(
        labels(&r).contains(&"Insert 1".to_string()),
        "{:?}",
        labels(&r)
    );
    assert!(
        !labels(&r).iter().any(|l| l == "Insert 5"),
        "unused numbers are not listed"
    );
    // a number nothing uses yet is typed
    r.pick_menu_item(u32::MAX);
    r.type_in("5");
    assert_eq!(r.sh.app.studio.rack.channels[0].insert, 5);
    r.undo();
    assert_eq!(
        r.sh.app.studio.rack.channels[0].insert, 0,
        "typing is one undo step"
    );
    r.redo();
    assert_eq!(r.sh.app.studio.rack.channels[0].insert, 5);
    // the used number is listed now, and the first free one is still offered
    r.click(x, y);
    let l = labels(&r);
    assert!(
        l.contains(&"Insert 5".to_string()) && l.contains(&"Insert 1".to_string()),
        "{l:?}"
    );
    r.pick_menu_item(1 + 2); // "Insert 1"
    assert_eq!(r.sh.app.studio.rack.channels[0].insert, 1);
    // each pick is one undo step
    r.undo();
    assert_eq!(r.sh.app.studio.rack.channels[0].insert, 5);
    r.undo();
    assert_eq!(r.sh.app.studio.rack.channels[0].insert, 0);
    // "No insert" clears the routing
    r.click(x, y);
    r.pick_menu_item(1);
    assert_eq!(r.sh.app.studio.rack.channels[0].insert, 0);
}

#[test]
fn a_standalone_inserts_effects_are_added_bypassed_removed_from_the_mixer_strip_undone_and_saved() {
    let mut r = rig("fxedit", routed(5));
    assert!(r.p().insert_channels.iter().all(|c| c.id != 5));
    // row 0 is empty: a click opens "Add effect"
    let (x, y) = r.fx_row(5, 0);
    r.click(x, y);
    let items = r.sh.app.insert_menu_items().expect("Add effect menu");
    assert!(items.iter().any(|(_, t, _)| t == "Parametric EQ"));
    r.pick_menu_item(1); // Parametric EQ
    let channel = |r: &Rig| r.p().insert_channels.iter().find(|c| c.id == 5).cloned();
    let c = channel(&r).expect("the channel record now exists");
    assert_eq!(c.effects.len(), 1);
    assert_eq!(c.effects[0].kind, EffectKind::Equalizer);
    assert!(!c.effects[0].bypassed);
    assert_eq!(r.strip(5).insert_count, 1);

    // the real chain renders: boost the EQ's output gain directly in the project and compare to dry
    let boosted = {
        let mut p = r.p().clone();
        let n = p.insert_channels[0].effects[0].params.len();
        p.insert_channels[0].effects[0].params[n - 1] = 1.0;
        render(&p, &r.dir)
    };
    let dry = {
        let mut p = r.p().clone();
        p.insert_channels.clear();
        render(&p, &r.dir)
    };
    assert!(
        rms(&boosted) > rms(&dry) * 1.2,
        "the added effect is real engine processing: {} vs {}",
        rms(&boosted),
        rms(&dry)
    );

    // row 0 is occupied now: a click opens Bypass / Remove
    r.click(x, y);
    let items = r.sh.app.insert_menu_items().expect("Bypass/Remove menu");
    assert!(items.iter().any(|(_, t, _)| t == "Bypass"));
    r.pick_menu_item(1); // Bypass
    assert!(channel(&r).unwrap().effects[0].bypassed);
    r.undo();
    assert!(
        !channel(&r).unwrap().effects[0].bypassed,
        "bypass is one undo step"
    );
    r.redo();
    assert!(channel(&r).unwrap().effects[0].bypassed);

    // un-bypass, then Remove
    r.click(x, y);
    r.pick_menu_item(1); // Un-bypass
    assert!(!channel(&r).unwrap().effects[0].bypassed);
    r.click(x, y);
    r.pick_menu_item(2); // Remove
    assert!(
        channel(&r).is_none(),
        "an empty, non-bypassed channel is pruned"
    );
    r.undo();
    assert_eq!(
        channel(&r).unwrap().effects.len(),
        1,
        "remove is one undo step"
    );

    // save and reopen: the chain survives
    r.save_and_reload();
    assert_eq!(channel(&r).unwrap().effects[0].kind, EffectKind::Equalizer);
}

#[test]
fn a_standalone_inserts_sends_are_added_and_removed_from_the_sends_row_and_reach_the_render() {
    let mut r = rig("fxsend", |p| {
        routed(5)(p);
        let mut ret = Track::new(900, "Verb Return", TrackKind::Return);
        ret.effects.push(yamaar_model::Effect::new(
            1,
            EffectKind::Reverb,
            yamaar_ui::fxmath::default_params("reverb")
                .unwrap()
                .iter()
                .map(|x| *x as f64)
                .collect(),
        ));
        p.tracks.insert(p.tracks.len() - 1, ret); // in front of Master
    });
    let (x, y) = r.sends_row(5);
    r.click(x, y);
    let items = r.sh.app.insert_menu_items().expect("Add send menu");
    let (id, _, _) = items
        .iter()
        .find(|(_, t, _)| t.contains("Verb Return"))
        .cloned()
        .expect("the Return is offered");
    r.pick_menu_item(id);
    let channel = |r: &Rig| r.p().insert_channels.iter().find(|c| c.id == 5).cloned();
    let c = channel(&r).expect("adding a send makes the channel record");
    assert_eq!(c.sends.len(), 1);
    assert_eq!(c.sends[0].return_id, 900);
    assert_eq!(r.strip(5).sends_text.as_deref(), Some("Sends: 1"));

    let sent = render(r.p(), &r.dir);
    let no_send = {
        let mut p = r.p().clone();
        p.insert_channels[0].sends.clear();
        render(&p, &r.dir)
    };
    assert!(
        rms(&sent) > rms(&no_send) * 1.01,
        "the send reaches the Return's reverb: {} vs {}",
        rms(&sent),
        rms(&no_send)
    );

    // remove it
    r.click(x, y);
    let items = r.sh.app.insert_menu_items().unwrap();
    let (id, _, _) = items
        .iter()
        .find(|(_, t, _)| t.starts_with("Remove send"))
        .cloned()
        .unwrap();
    r.pick_menu_item(id);
    assert!(channel(&r).is_none());
    r.undo();
    assert_eq!(
        channel(&r).unwrap().sends.len(),
        1,
        "removing a send is one undo step"
    );
}

#[test]
fn a_double_click_on_the_clip_selector_in_the_audio_editor_types_a_number_directly() {
    let mut r = rig("dblclip", |_| {});
    let i =
        r.sh.app
            .studio
            .clips
            .iter()
            .position(|c| c.id == 10)
            .unwrap();
    for (k, c) in r.sh.app.studio.clips.iter_mut().enumerate() {
        c.selected = k == i;
    }
    r.sh.app.studio.open_page = 4;
    r.pump();
    let st = yamaar_ui::studio::audio_editor_state(&r.sh.app.studio);
    let rect = st.insert_rect().expect("Beat Lab shows the selector");
    let z = lower_zone_rect();
    let (x, y) = (z.x + rect.x + rect.w * 0.5, z.y + rect.y + rect.h * 0.5);
    // two real presses, close together and in place: the first opens the click menu (like a single click always
    // does), the second recognises the double click on that same menu and types directly instead of picking from it
    r.click(x, y);
    assert!(
        r.sh.app.insert_menu_items().is_some(),
        "the first press alone still opens the click menu, unchanged"
    );
    r.click(x, y);
    assert!(
        r.sh.app.insert_menu_items().is_none(),
        "the double click's second press takes over from the menu, it does not pick an item from it"
    );
    assert!(
        yamaar_ui::studio::audio_editor_state(&r.sh.app.studio)
            .insert_editing
            .is_some(),
        "the type box is open"
    );
    r.type_in("4");
    assert_eq!(r.p().clips[0].insert_index, 4);
    r.undo();
    assert_eq!(r.p().clips[0].insert_index, 0, "typing is one undo step");
    r.redo();
    // the ordinary single click menu and the wheel are unchanged by any of this
    r.click(x, y);
    assert!(
        r.sh.app.insert_menu_items().is_some(),
        "a lone single click still opens the menu afterwards"
    );
    r.pick_menu_item(1); // "No insert", closes the menu without starting another double click
    assert_eq!(r.p().clips[0].insert_index, 0);
    r.undo();
    assert_eq!(r.p().clips[0].insert_index, 4);
    assert!(
        r.sh.app.wheel(x, y, 0.0, -1.0),
        "the wheel still steps the selector"
    );
    r.pump();
    assert_eq!(r.p().clips[0].insert_index, 5);
    r.undo();
    assert_eq!(r.p().clips[0].insert_index, 4);
}

#[test]
fn a_double_click_on_a_rack_channels_insert_selector_types_a_number_directly() {
    let d = dir("dblrack");
    let p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let mut r = open(&d, &p);
    r.flip();
    r.sh.app.studio.open_page = 5;
    r.pump();
    let sel = yamaar_ui::beatstation::insert_selector(0);
    let z = lower_zone_rect();
    let (x, y) = (z.x + sel.x + sel.w * 0.5, z.y + sel.y + sel.h * 0.5);
    r.click(x, y);
    assert!(
        r.sh.app.insert_menu_items().is_some(),
        "the first press opens the menu as usual"
    );
    r.click(x, y);
    assert!(
        r.sh.app.insert_menu_items().is_none(),
        "the second, fast press types directly instead of picking from the menu"
    );
    r.type_in("6");
    assert_eq!(r.sh.app.studio.rack.channels[0].insert, 6);
    r.undo();
    assert_eq!(
        r.sh.app.studio.rack.channels[0].insert, 0,
        "typing is one undo step"
    );
    r.redo();
    // the wheel still works on the selector afterwards
    r.sh.app.wheel(x, y, 0.0, -1.0);
    assert_eq!(r.sh.app.studio.rack.channels[0].insert, 7);
}

#[test]
fn the_rack_route_menu_in_studio_lists_the_projects_real_tracks() {
    // the route menu is read from the real Studio tracks even while Beat Lab shows lane rows in their place (the
    // the "+ Sends" menu must list the real tracks' Returns
    let d = dir("rackroute");
    let p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let mut r = open(&d, &p);
    r.flip();
    assert!(r.sh.app.studio.all_inserts);
    r.sh.app.studio.open_page = 5;
    r.pump();
    let z = lower_zone_rect();
    let btn = yamaar_ui::beatstation::route_btn(0);
    let (x, y) = (z.x + btn.x + btn.w * 0.5, z.y + btn.y + btn.h * 0.5);
    r.click(x, y);
    let items =
        r.sh.app
            .insert_menu_items()
            .expect("the route menu is open");
    assert!(items.iter().any(|(_, t, _)| t == "Master"), "{items:?}");
    let track_name = r
        .sh
        .app
        .studio
        .tracks
        .iter()
        .find(|t| {
            t.id > 0
                && matches!(
                    t.kind,
                    yamaar_ui::arrangement::RowKind::Audio | yamaar_ui::arrangement::RowKind::Midi
                )
        })
        .map(|t| t.header.name.clone())
        .expect("the template has at least one real Audio/MIDI track");
    let (id, _, rect) = items
        .iter()
        .find(|(_, t, _)| *t == track_name)
        .cloned()
        .unwrap_or_else(|| panic!("the real track {track_name:?} is offered: {items:?}"));
    let track_id =
        r.sh.app
            .studio
            .tracks
            .iter()
            .find(|t| t.header.name == track_name)
            .map(|t| t.id)
            .unwrap();
    let channel = r.sh.app.studio.rack.channels[0].id;
    r.click(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    let _ = id;
    assert_eq!(
        r.sh.app
            .studio
            .rack
            .channels
            .iter()
            .find(|c| c.id == channel)
            .unwrap()
            .route_track,
        track_id,
        "the channel now routes to the real track, not a lane row"
    );
}

#[test]
fn an_unassigned_clip_is_routed_to_a_previously_unused_insert_with_undo_redo_and_save_load() {
    // clip 10 has no track (Unassigned); no Insert exists anywhere
    let mut r = rig("unassigned-route", |p| {
        p.clips.iter_mut().find(|c| c.id == 10).unwrap().track_id = -1;
        p.clips
            .iter_mut()
            .find(|c| c.id == 10)
            .unwrap()
            .beat_lab_lane = 3;
        // left Unassigned by a track deletion (the ADR-0018 load migration keeps such a clip Unassigned)
        p.clips.iter_mut().find(|c| c.id == 10).unwrap().raw.set(
            yamaar_model::lanes::KEPT_UNASSIGNED,
            yamaar_core::Value::Bool(true),
        );
    });
    let tracks: Vec<i64> = r.p().tracks.iter().map(|t| t.id).collect();
    let before = rms(&r.render());
    // Studio routes a clip without a track from the menu of its Browser row (Unassigned)
    r.sh.app.studio.sidebar_page = yamaar_ui::sidebar::Page::Browser;
    let area = Rect::new(0.0, 52.0, 320.0, 824.0);
    let lay = yamaar_ui::browser::BrowserLayout::new(area, r.sh.app.studio.browser.open);
    if r.sh.app.studio.browser.open != Some(0) {
        let c = lay.chips[0];
        r.click(c.x + 40.0, c.y + 10.0);
    }
    let k =
        r.sh.app
            .studio
            .browser
            .rows
            .iter()
            .position(|row| row.kind == "unassigned")
            .expect("the Unassigned row is listed");
    let l = yamaar_ui::browser::BrowserLayout::new(area, Some(0))
        .list
        .unwrap();
    let y = l.y + k as f32 * yamaar_ui::browser::ROW_H - r.sh.app.studio.browser.scroll
        + yamaar_ui::browser::ROW_H * 0.5;
    assert!(r.sh.app.context_click(l.x + 60.0, y));
    for name in ["Mixer Insert", "Route to: new Insert 1"] {
        let items = r.sh.app.open_menu_levels();
        let found = items.iter().rfind(|i| i.0 == name);
        let at = found
            .unwrap_or_else(|| {
                // a menu of the clip alone lists the routes directly
                items
                    .iter()
                    .rfind(|i| i.0 == "Route to: new Insert 1")
                    .expect("the route")
            })
            .1;
        r.sh.app.mouse_move(at.x + at.w * 0.5, at.y + at.h * 0.5);
        if name != "Mixer Insert" {
            r.click(at.x + at.w * 0.5, at.y + at.h * 0.5);
        }
    }
    let c = r.p().clips.iter().find(|c| c.id == 10).unwrap();
    assert_eq!(
        (c.track_id, c.insert_index),
        (-1, 1),
        "routed, still Unassigned"
    );
    assert_eq!(
        r.p().tracks.iter().map(|t| t.id).collect::<Vec<_>>(),
        tracks,
        "no track was made or changed"
    );
    assert!(r.p().tracks.iter().all(|t| t.insert_number != 1));
    assert!(
        (rms(&r.render()) - before).abs() < before * 1e-6,
        "a default Insert keeps the sound"
    );
    r.undo();
    assert_eq!(
        r.p()
            .clips
            .iter()
            .find(|c| c.id == 10)
            .unwrap()
            .insert_index,
        0
    );
    r.redo();
    assert_eq!(
        r.p()
            .clips
            .iter()
            .find(|c| c.id == 10)
            .unwrap()
            .insert_index,
        1
    );
    r.save_and_reload();
    let c = r.p().clips.iter().find(|c| c.id == 10).unwrap();
    assert_eq!(
        (c.track_id, c.insert_index),
        (-1, 1),
        "kept by save and load"
    );
}

/// Phase D/E: Delete Insert through the real shell. The UI result is held against the project manager's `DeleteInsert` on the
/// same starting project (differential), content is kept, and the delete is one undo step that survives save and load.
#[test]
fn delete_insert_from_the_strip_menu_matches_the_project_manager_keeps_content_and_undoes() {
    use yamaar_edit::manager::{ProjectCommand, ProjectManager};
    use yamaar_model::ids::InsertNo;
    let mut r = rig("delete", routed(5));
    r.mute(5); // Insert 5 now has a record (muted)
    assert!(r.record(5).is_some());
    let start = r.p().clone();
    let start_text = r.text();
    let clips_before = start.clips.len();

    // the manager's answer on the same project
    let mut m = ProjectManager::new(start.clone());
    m.apply(ProjectCommand::DeleteInsert {
        insert: InsertNo::new(5).unwrap(),
    })
    .unwrap();

    // right-click the strip header, pick "Delete Insert 5"
    let a = mixer_area();
    let k = 5 - r.sh.app.studio.inserts.first.max(1);
    let (x, y) = (a.x + k as f32 * STRIP_W + 20.0, a.y + 12.0);
    assert!(r.sh.app.context_click(x, y), "the header has a menu");
    r.pick_menu_item(1);

    assert!(r.record(5).is_none(), "the Insert's record is gone");
    assert_eq!(r.p().clips.len(), clips_before, "no clip was deleted");
    assert!(r.p().clips.iter().all(|c| c.insert_index == 0));
    assert_eq!(r.p().tracks, start.tracks, "no track was made or deleted");
    assert_eq!(r.p().clips, m.project().clips, "clips == the manager's");
    assert_eq!(
        r.p().inserts,
        m.project().inserts,
        "records == the manager's"
    );
    assert_eq!(
        r.p().insert_channels,
        m.project().insert_channels,
        "channels == the manager's"
    );
    assert!(rms(&r.render()) > 0.05, "the clip still plays (Master)");
    assert!(r.status().contains("Deleted Insert 5"), "{}", r.status());

    r.undo();
    assert_eq!(
        r.text(),
        start_text,
        "one undo restores the file byte for byte"
    );
    r.redo();
    assert!(r.record(5).is_none());
    r.save_and_reload();
    assert!(r.record(5).is_none(), "the delete is saved");
    assert_eq!(r.p().clips.len(), clips_before);
}

/// Phase E: DeleteClip through the real shell (Delete key) matches the manager's `DeleteClip`, is one undo step, and is saved.
#[test]
fn delete_clip_from_the_keyboard_matches_the_project_manager_and_undoes() {
    use yamaar_edit::manager::{ProjectCommand, ProjectManager};
    use yamaar_model::ids::ClipId;
    let mut r = rig("delete-clip", |_| {});
    let start = r.p().clone();
    let start_text = r.text();
    let mut m = ProjectManager::new(start.clone());
    m.apply(ProjectCommand::DeleteClip {
        clip: ClipId::new(10),
    })
    .unwrap();
    let i =
        r.sh.app
            .studio
            .clips
            .iter()
            .position(|c| c.id == 10)
            .expect("clip 10 is on a lane");
    for (k, c) in r.sh.app.studio.clips.iter_mut().enumerate() {
        c.selected = k == i;
    }
    assert!(r.sh.app.key(AppKey::Delete));
    r.pump();
    assert_eq!(r.p().clips, m.project().clips, "clips == the manager's");
    assert_eq!(r.p().tracks, start.tracks, "no track was deleted");
    r.undo();
    assert_eq!(r.text(), start_text, "undo restores the file byte for byte");
    r.redo();
    r.save_and_reload();
    assert!(r.p().clips.iter().all(|c| c.id != 10));
}

fn typed(r: &Rig) -> u64 {
    r.sh.app.manager.as_ref().unwrap().typed_count()
}

#[test]
fn insert_mute_fader_and_clip_routing_go_through_typed_project_commands() {
    // ADR-0007 family 1: the strip's Mute / fader and the clip's Insert selector are `SetInsertSettings`,
    // `AssignClipInsert` / `ClearClipInsert` of the ProjectManager, not a write-back of the view.
    let mut r = rig("typed", routed(5));
    let t0 = typed(&r);
    r.mute(5);
    assert_eq!(typed(&r), t0 + 1, "Mute is one typed command");
    let (x, y) = r.at(5, |g| g.fader);
    r.drag((x, y), (x, y + 25.0));
    assert!(typed(&r) > t0 + 1, "the fader drag sent typed commands");
    // still exactly one undo step per gesture
    r.undo();
    assert_eq!(r.record(5).map(|s| (s.mute, s.volume)), Some((true, 1.0)));
    r.undo();
    assert!(!r.strip(5).mute);
    r.redo();
    r.redo();
    assert!(r.record(5).unwrap().volume < 1.0 && r.record(5).unwrap().mute);
}
