//! Stand-alone Insert Write-mode automation through the real shell: moving a stand-alone Insert's fader or pan on the
//! Beat Lab Mixer, with Automation Write on and the transport running, records the value at the playhead into the
//! Insert's own fader / pan lane (`InsertUi::volume_auto` / `pan_auto`, saved as the channel record's `"automation"` /
//! `"panAutomation"` raw keys - the same keys a Studio track uses, so live, offline and export rendering already
//! follow them with no engine change). Modeled on the JUCE reference scenario
//! `phase6_3g_insert_strip_records_automation_in_write_mode_and_clear_is_one_undo_step`. AUTOMATED headless tests: no
//! sound card, no real timing.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_core::Obj;
use yamaar_gfx::Rect;
use yamaar_model::{Clip, Project, Track, TrackKind};
use yamaar_ui::mixer::{strip_geometry, MASTER_GAP, MASTER_W, SCROLL_H, STRIP_W};
use yamaar_ui::studio::insert_strip;

const WRITE_BTN: (f32, f32) = (1090.0 + 15.0, 10.0 + 16.0);

fn dir(tag: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!(
        "yamaar-insauto-{tag}-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Master, an audio track 1 with clip 10 routed to stand-alone Insert 7.
fn project() -> Project {
    let mut p = Project::new("ia", "Ia");
    p.version = yamaar_project::migrate::TARGET_VERSION; // a current-format project: saving it asks nothing (ADR-0006)
    p.settings.bpm = 120.0;
    p.tracks = vec![
        Track::new(1, "T1", TrackKind::Audio),
        Track::new(100, "Master", TrackKind::Master),
    ];
    p.assets.push(yamaar_model::Asset {
        id: "a".into(),
        storage: "external".into(),
        path: "a.wav".into(),
        relative_path: "a.wav".into(),
        sample_rate: 48000.0,
        duration_seconds: 1.0,
        channels: 2,
        raw: Obj::new(),
    });
    let mut c = Clip::new_audio(10, 1, "a", 0.0, 1.0);
    c.insert_index = 7;
    p.clips.push(c);
    p
}

struct Rig {
    sh: StudioShell,
    path: PathBuf,
}

fn open(dir: &Path, p: &Project) -> Rig {
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    Rig { sh, path }
}

/// Beat Lab, Mixer page, with `edit` applied to the project before it is opened.
fn rig(tag: &str, edit: impl FnOnce(&mut Project)) -> Rig {
    let d = dir(tag);
    let mut p = project();
    edit(&mut p);
    let mut r = open(&d, &p);
    r.sh.app
        .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
    r.pump();
    assert!(r.sh.app.studio.all_inserts);
    assert_eq!(r.sh.app.studio.open_page, 0);
    r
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
    fn click(&mut self, x: f32, y: f32) {
        self.sh.app.mouse_down(x, y);
        self.sh.app.mouse_up_at(Some((x, y)));
        self.pump();
    }
    fn undo(&mut self) {
        assert!(self.sh.app.undo(), "nothing to undo");
        self.pump();
    }
    fn save_and_reload(&mut self) {
        self.sh.app.save_requested = true;
        self.pump();
        let path = self.path.to_str().unwrap().to_string();
        self.sh.load_project(&path, false).unwrap();
        self.pump();
    }
    /// The screen rectangle of stand-alone Insert `n`'s fader / pan control (it must be in view).
    fn rect(&self, n: i64, pick: impl Fn(&yamaar_ui::mixer::StripGeometry) -> Rect) -> Rect {
        let a = mixer_area();
        let k = n - self.sh.app.studio.inserts.first.max(1);
        assert!(
            k >= 0 && (k as f32) * STRIP_W < a.w - MASTER_W - MASTER_GAP,
            "Insert {n} is not in view"
        );
        let s = insert_strip(&self.sh.app.studio, n);
        let g = strip_geometry(STRIP_W, a.h - SCROLL_H, &s);
        let r = pick(&g);
        Rect::new(a.x + k as f32 * STRIP_W + r.x, a.y + r.y, r.w, r.h)
    }
    fn record(&self, n: i64) -> yamaar_ui::insert_mixer::InsertUi {
        self.sh.app.studio.inserts.record(n)
    }
    /// Clicks the open context menu's item whose label contains `text` (position only: the menu was opened by the
    /// caller). Panics if no such item is listed.
    fn pick_menu_containing(&mut self, text: &str) {
        let items = self.sh.app.insert_menu_items().expect("the menu is open");
        let (_, _, rect) = items
            .iter()
            .find(|(_, t, _)| t.contains(text))
            .unwrap_or_else(|| panic!("no menu item contains {text:?}: {items:?}"))
            .clone();
        self.click(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    }
}

#[test]
fn nothing_is_recorded_when_write_is_off_or_stopped() {
    let mut r = rig("off", |_| {});
    let fr = r.rect(7, |g| g.fader);
    // write off, transport stopped
    r.click(fr.x + fr.w * 0.5, fr.y + fr.h * 0.5);
    assert!(r.record(7).volume_auto.is_empty());
    // write on, transport stopped
    r.click(WRITE_BTN.0, WRITE_BTN.1);
    assert!(r.sh.app.studio.header.auto_write);
    r.click(fr.x + fr.w * 0.5, fr.y + fr.h * 0.3);
    assert!(r.record(7).volume_auto.is_empty());
    // write off, transport playing
    r.click(WRITE_BTN.0, WRITE_BTN.1);
    assert!(!r.sh.app.studio.header.auto_write);
    r.sh.app.studio.header.playing = true;
    r.click(fr.x + fr.w * 0.5, fr.y + fr.h * 0.2);
    assert!(r.record(7).volume_auto.is_empty());
}

#[test]
fn a_fader_move_in_write_mode_while_playing_is_recorded_and_undo_removes_it() {
    let mut r = rig("fader", |_| {});
    let fr = r.rect(7, |g| g.fader);
    r.click(WRITE_BTN.0, WRITE_BTN.1);
    r.sh.app.studio.header.playing = true;
    r.sh.app.studio.view.playhead_beats = 2.0;
    r.sh.app.mouse_down(fr.x + fr.w * 0.5, fr.y + fr.h * 0.5);
    r.sh.app.studio.view.playhead_beats = 3.0;
    r.sh.app.mouse_drag(fr.x + fr.w * 0.5, fr.y + fr.h * 0.3);
    r.sh.app.studio.view.playhead_beats = 4.0;
    r.sh.app.mouse_drag(fr.x + fr.w * 0.5, fr.y + fr.h * 0.2);
    r.sh.app
        .mouse_up_at(Some((fr.x + fr.w * 0.5, fr.y + fr.h * 0.2)));
    r.pump();
    let pts = r.record(7).volume_auto;
    assert!(pts.len() >= 3, "{pts:?}");
    assert_eq!(pts[0].beat, 2.0);
    assert_eq!(pts.last().unwrap().beat, 4.0);
    assert!(
        pts.last().unwrap().value > pts[0].value,
        "the fader went up: {pts:?}"
    );
    // the project carries it in the same raw key a Studio track's volume automation uses
    assert!(r
        .p()
        .insert_channels
        .iter()
        .find(|c| c.id == 7)
        .is_some_and(yamaar_model::inserts::has_automation));
    // the transport stops: the take ends
    r.sh.app.studio.header.playing = false;
    r.sh.app.tick(0.01);
    r.pump();
    r.undo();
    assert!(
        r.record(7).volume_auto.is_empty(),
        "one undo removes the take"
    );
}

#[test]
fn a_pan_move_in_write_mode_while_playing_is_recorded_as_pan_automation() {
    let mut r = rig("pan", |_| {});
    let pr = r.rect(7, |g| g.pan);
    let (x, y) = (pr.x + pr.w * 0.5, pr.y + pr.h * 0.5);
    r.click(WRITE_BTN.0, WRITE_BTN.1);
    r.sh.app.studio.header.playing = true;
    r.sh.app.studio.view.playhead_beats = 1.0;
    r.sh.app.mouse_down(x, y);
    r.sh.app.studio.view.playhead_beats = 2.0;
    r.sh.app.mouse_drag(x + 30.0, y);
    r.sh.app.mouse_up_at(Some((x + 30.0, y)));
    r.pump();
    let u = r.record(7);
    assert!(u.volume_auto.is_empty(), "only pan moved");
    assert!(!u.pan_auto.is_empty(), "{:?}", u.pan_auto);
}

#[test]
fn read_mode_names_the_insert_and_parameter_and_the_move_still_applies() {
    let mut r = rig("read", |_| {});
    let fr = r.rect(7, |g| g.fader);
    // first, write some fader automation while Write is on
    r.click(WRITE_BTN.0, WRITE_BTN.1);
    r.sh.app.studio.header.playing = true;
    r.sh.app.studio.view.playhead_beats = 1.0;
    r.click(fr.x + fr.w * 0.5, fr.y + fr.h * 0.3);
    assert!(!r.record(7).volume_auto.is_empty());
    // stop, switch Write off (Automation Read is on by default)
    r.sh.app.studio.header.playing = false;
    r.sh.app.tick(0.01);
    r.click(WRITE_BTN.0, WRITE_BTN.1); // off
    assert!(r.sh.app.studio.header.auto_read);
    assert!(!r.sh.app.studio.header.auto_write);
    let before = r.record(7).volume;
    r.click(fr.x + fr.w * 0.5, fr.y + fr.h * 0.6);
    assert_ne!(r.record(7).volume, before, "the manual move still applies");
    let msg = r.sh.app.studio.status_message.clone();
    assert!(msg.contains("follows its automation"), "{msg}");
    assert!(msg.contains("Insert 7"), "{msg}");
    assert!(msg.contains("volume"), "{msg}");
}

#[test]
fn clearing_fader_and_pan_automation_is_one_undo_step_each() {
    let mut r = rig("clear", |_| {});
    let fr = r.rect(7, |g| g.fader);
    let pr = r.rect(7, |g| g.pan);
    r.click(WRITE_BTN.0, WRITE_BTN.1);
    r.sh.app.studio.header.playing = true;
    r.sh.app.studio.view.playhead_beats = 1.0;
    r.click(fr.x + fr.w * 0.5, fr.y + fr.h * 0.3);
    r.sh.app.studio.view.playhead_beats = 2.0;
    let (px, py) = (pr.x + pr.w * 0.5, pr.y + pr.h * 0.5);
    r.sh.app.mouse_down(px, py);
    r.sh.app.mouse_drag(px + 30.0, py);
    r.sh.app.mouse_up_at(Some((px + 30.0, py)));
    r.pump();
    assert!(!r.record(7).volume_auto.is_empty());
    assert!(!r.record(7).pan_auto.is_empty());
    r.sh.app.studio.header.playing = false;
    r.sh.app.tick(0.01);
    r.click(WRITE_BTN.0, WRITE_BTN.1); // off

    r.sh.app.context_click(fr.x + fr.w * 0.5, fr.y + fr.h * 0.5);
    r.pick_menu_containing("Clear fader automation");
    assert!(r.record(7).volume_auto.is_empty(), "fader lane cleared");
    assert!(!r.record(7).pan_auto.is_empty(), "pan lane untouched");

    r.undo();
    assert!(
        !r.record(7).volume_auto.is_empty(),
        "undo brings the fader lane back"
    );

    // clear is independent per lane: clearing fader again, then pan separately, is two undo steps
    r.sh.app.context_click(fr.x + fr.w * 0.5, fr.y + fr.h * 0.5);
    r.pick_menu_containing("Clear fader automation");
    assert!(r.record(7).volume_auto.is_empty());
    assert!(!r.record(7).pan_auto.is_empty());

    r.sh.app.context_click(pr.x + pr.w * 0.5, pr.y + pr.h * 0.5);
    r.pick_menu_containing("Clear pan automation");
    assert!(r.record(7).pan_auto.is_empty(), "pan lane cleared too");

    r.undo();
    assert!(
        !r.record(7).pan_auto.is_empty(),
        "undo of the pan clear is separate"
    );
    assert!(
        r.record(7).volume_auto.is_empty(),
        "the earlier fader clear is a separate, already-committed undo step"
    );
}

#[test]
fn a_mapped_inserts_track_keeps_no_automation_of_its_own_from_any_of_this() {
    // Insert 7 is the strip of track 1 (mapped): moving its Beat Lab Mixer fader/pan in Write mode must not create
    // any stand-alone-Insert automation record, and must not write automation onto the track either - the JUCE
    // scenario this follows explicitly checks a Studio-mapped Insert keeps no automation of its own.
    let mut r = rig("mapped", |p| {
        p.clips[0].insert_index = 0; // nothing routes through the number any more but the mapping
        p.tracks[0].insert_number = 7;
    });
    let fr = r.rect(7, |g| g.fader);
    let pr = r.rect(7, |g| g.pan);
    r.click(WRITE_BTN.0, WRITE_BTN.1);
    r.sh.app.studio.header.playing = true;
    r.sh.app.studio.view.playhead_beats = 1.0;
    r.click(fr.x + fr.w * 0.5, fr.y + fr.h * 0.3);
    r.sh.app.studio.view.playhead_beats = 2.0;
    r.click(pr.x + pr.w * 0.5 + 15.0, pr.y + pr.h * 0.5);
    assert!(r.record(7).volume_auto.is_empty(), "no stand-alone record");
    assert!(r.record(7).pan_auto.is_empty());
    let track = r.p().tracks.iter().find(|t| t.id == 1).unwrap();
    assert!(
        !yamaar_model::inserts::has_automation(track),
        "the mapped track gained no automation of its own either"
    );
}

#[test]
fn volume_and_pan_automation_round_trips_through_save_and_reload_and_renders_without_a_warning() {
    use yamaar_engine::{render_project, MemorySources, RenderSettings};
    let mut r = rig("roundtrip", |_| {});
    let fr = r.rect(7, |g| g.fader);
    let pr = r.rect(7, |g| g.pan);
    r.click(WRITE_BTN.0, WRITE_BTN.1);
    r.sh.app.studio.header.playing = true;
    r.sh.app.studio.view.playhead_beats = 1.0;
    r.click(fr.x + fr.w * 0.5, fr.y + fr.h * 0.3);
    r.sh.app.studio.view.playhead_beats = 2.0;
    let (px, py) = (pr.x + pr.w * 0.5, pr.y + pr.h * 0.5);
    r.sh.app.mouse_down(px, py);
    r.sh.app.mouse_drag(px + 30.0, py);
    r.sh.app.mouse_up_at(Some((px + 30.0, py)));
    r.pump();
    r.sh.app.studio.header.playing = false;
    r.sh.app.tick(0.01);
    let before = r.record(7);
    assert!(!before.volume_auto.is_empty() && !before.pan_auto.is_empty());

    r.save_and_reload();
    let after = r.record(7);
    assert_eq!(
        after.volume_auto, before.volume_auto,
        "fader lane round-trips"
    );
    assert_eq!(after.pan_auto, before.pan_auto, "pan lane round-trips");

    // the saved project renders through the same virtual-strip path the live engine and export use, with no warning
    // about the Insert: the fader/pan automation is carried as the same raw keys a Studio track's own automation
    // uses, so the offline renderer (which already reads those keys for every entry of `project.tracks`, virtual
    // Insert strips included) honours it with no engine change.
    let mut s = MemorySources::new();
    s.insert(
        "a",
        yamaar_media::AudioBuffer {
            sample_rate: 48000,
            channels: vec![vec![0.5f32; 4800]; 2],
        },
    );
    let out = render_project(
        r.p(),
        &s,
        &RenderSettings {
            sample_rate: 48000,
            tail_seconds: 0.0,
            ..Default::default()
        },
    );
    assert!(
        !out.warnings.iter().any(|w| w.contains("nsert")),
        "{:?}",
        out.warnings
    );
}
