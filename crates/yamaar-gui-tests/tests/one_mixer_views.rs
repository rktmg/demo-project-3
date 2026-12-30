//! ADR-0020: one project and one Mixer. An edit made through the real shell with real mouse events in the Mixer of the track
//! strips or in the view of all Inserts is seen in the other, undone from there, and heard through the renderer the live engine and
//! the export use.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_core::Obj;
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_gfx::Rect;
use yamaar_media::AudioBuffer;
use yamaar_model::ids::{ClipId, InsertNo};
use yamaar_model::routing::ChannelRef;
use yamaar_model::{strip, Asset, Clip, Project, Track, TrackKind};
use yamaar_ui::mixer::STRIP_W;
use yamaar_ui::studio::{lower_zone_rect, mixer_strips, plugins_state};

const RATE: u32 = 48000;

struct Rig {
    sh: StudioShell,
    dir: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn tone() -> AudioBuffer {
    let v: Vec<f32> = (0..24000)
        .map(|i| (0.5 * (i as f64 * 0.0576).sin()) as f32)
        .collect();
    AudioBuffer {
        sample_rate: RATE,
        channels: vec![v.clone(), v],
    }
}

/// One audio track with two clips at the same place in time, on lanes 1 and 2; a Return; the Master. Studio Mode is shown.
fn rig() -> Rig {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-onemix-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("one", "One");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.settings.bpm = 120.0;
    p.tracks = vec![
        Track::new(1, "Audio 1", TrackKind::Audio),
        Track::new(2, "Verb", TrackKind::Return),
        Track::new(100, "Master", TrackKind::Master),
    ];
    p.assets.push(Asset {
        id: "a".into(),
        storage: "external".into(),
        path: dir.join("a.wav").to_string_lossy().into(),
        relative_path: "a.wav".into(),
        sample_rate: f64::from(RATE),
        duration_seconds: 0.5,
        channels: 2,
        raw: Obj::new(),
    });
    for (id, lane) in [(10, 1), (11, 2)] {
        let mut c = Clip::new_audio(id, 1, "a", 0.0, 1.0);
        c.beat_lab_lane = lane;
        p.clips.push(c);
    }
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    Rig { sh, dir }
}

impl Rig {
    fn p(&self) -> &Project {
        self.sh.project().unwrap()
    }
    fn text(&self) -> String {
        yamaar_project::write_project_string(self.p())
    }
    fn pump(&mut self) {
        self.sh.pump(Some(Duration::ZERO));
    }
    fn click(&mut self, x: f32, y: f32) {
        self.sh.app.mouse_down(x, y);
        self.sh.app.mouse_up_at(Some((x, y)));
        self.pump();
    }
    /// Between the Mixer's track strips and the view of all Mixer Inserts.
    fn flip(&mut self) {
        self.sh
            .app
            .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
        self.pump();
    }
    fn cmd(&mut self, c: C) {
        self.sh.app.apply_command(c).unwrap();
        self.pump();
    }
    fn undo(&mut self) {
        assert!(self.sh.app.undo());
        self.pump();
    }
    fn route(&mut self, clip: i64, insert: i64) {
        self.cmd(C::AssignClipInsert {
            clip: ClipId::new(clip),
            insert: InsertNo::new(insert).unwrap(),
        });
    }
    /// Opens the Plugins tab.
    fn plugins_tab(&mut self) {
        self.sh.app.studio.open_page = 3;
        self.pump();
    }
    fn in_zone(&self, r: Rect) -> (f32, f32) {
        let z = lower_zone_rect();
        (z.x + r.x + r.w * 0.5, z.y + r.y + r.h * 0.5)
    }
    fn pick(&mut self, text: &str) {
        let items = self.sh.app.insert_menu_items().expect("a menu is open");
        let (_, _, r) = items
            .iter()
            .find(|i| i.1.contains(text))
            .unwrap_or_else(|| panic!("no item {text}"))
            .clone();
        self.click(r.x + r.w * 0.5, r.y + r.h * 0.5);
    }
    /// The Mixer strip named `name` in the mode shown: the middle of its header.
    fn strip_at(&self, name: &str) -> (f32, f32) {
        let k = mixer_strips(&self.sh.app.studio)
            .0
            .iter()
            .position(|s| s.name == name)
            .unwrap_or_else(|| panic!("no strip {name}"));
        let z = lower_zone_rect();
        (z.x + (k as f32 + 0.3) * STRIP_W, z.y + 14.0)
    }
    fn select_strip(&mut self, name: &str) {
        self.sh.app.studio.open_page = 0;
        self.pump();
        let (x, y) = self.strip_at(name);
        self.click(x, y);
    }
    fn render(&self) -> Vec<f32> {
        let mut s = MemorySources::new();
        s.insert("a", tone());
        let settings = RenderSettings {
            sample_rate: RATE,
            tail_seconds: 0.5,
            ..Default::default()
        };
        let r = render_project(self.p(), &s, &settings);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        r.audio.channels[0].clone()
    }
}

fn energy(v: &[f32]) -> f64 {
    v.iter().map(|x| f64::from(*x) * f64::from(*x)).sum()
}

#[test]
fn every_clip_edit_made_in_one_mode_is_the_same_edit_in_the_other_and_undoes_from_there() {
    let edits: [(&str, fn(&mut Rig)); 5] = [
        ("move", |r| {
            r.sh.app
                .studio
                .clips
                .iter_mut()
                .find(|c| c.id == 10)
                .unwrap()
                .start = 6.0;
        }),
        ("resize", |r| {
            r.sh.app
                .studio
                .clips
                .iter_mut()
                .find(|c| c.id == 10)
                .unwrap()
                .length = 0.5;
        }),
        ("rename", |r| {
            r.sh.app
                .studio
                .clips
                .iter_mut()
                .find(|c| c.id == 10)
                .unwrap()
                .name = "Hook".into();
        }),
        ("delete", |r| {
            for c in r.sh.app.studio.clips.iter_mut() {
                c.selected = c.id == 10;
            }
            r.sh.app.key(yamaar_ui::app::AppKey::Delete);
        }),
        ("route", |r| r.route(10, 4)),
    ];
    for start_in_beat_lab in [false, true] {
        for (name, edit) in &edits {
            let mut r = rig();
            if start_in_beat_lab {
                r.flip();
            }
            let before = r.text();
            if !matches!(*name, "delete" | "route") {
                r.sh.app.remember_for_undo(); // what a mouse gesture does before it changes a clip
            }
            edit(&mut r);
            r.pump();
            let after = r.text();
            assert_ne!(after, before, "{name}: the project changed");
            r.flip();
            assert_eq!(r.text(), after, "{name}: looking changes nothing");
            let shown = r.sh.app.studio.clips.iter().find(|c| c.id == 10);
            let held = r.p().clips.iter().find(|c| c.id == 10);
            assert_eq!(shown.is_some(), held.is_some(), "{name}");
            if let (Some(s), Some(h)) = (shown, held) {
                assert_eq!((s.start, s.length), (h.start, h.length));
                assert!(h.name.is_empty() || s.name == h.name, "{name}");
            }
            assert!(
                r.sh.app.studio.clips.iter().any(|c| c.id == 11),
                "{name}: the other clip is untouched"
            );
            r.undo();
            assert_eq!(r.text(), before, "{name}: undone from the other mode");
        }
    }
}

#[test]
fn an_insert_is_a_fixed_channel_and_never_takes_a_studio_tracks_strip() {
    let mut r = rig();
    r.flip();
    let tracks = r.p().tracks.clone();
    r.route(10, 5);
    r.cmd(C::SetInsertSettings {
        insert: InsertNo::new(5).unwrap(),
        settings: yamaar_model::inserts::InsertSettings {
            mute: true,
            ..Default::default()
        },
    });
    assert_eq!(r.p().tracks, tracks);
    assert!(
        energy(&r.render()) > 1.0,
        "clip 11 was not routed and still plays on its track"
    );
    r.route(11, 5);
    assert!(
        energy(&r.render()) < 1e-9,
        "both clips are on muted Insert 5"
    );
    r.route(10, 6);
    assert!(
        energy(&r.render()) > 1.0,
        "Insert 6 does not take the Mute of 5 along"
    );
}

#[test]
fn an_effect_added_and_turned_in_beat_lab_is_the_same_effect_in_studio_mode() {
    let mut r = rig();
    r.flip();
    r.route(10, 3);
    r.route(11, 3);
    let dry = r.render();
    r.select_strip("Insert 3");
    r.plugins_tab();
    let (x, y) = r.in_zone(yamaar_ui::plugins::add_button());
    r.click(x, y);
    r.pick("Reverb");
    let three = ChannelRef::Insert(3);
    let e = strip::strip(r.p(), three).unwrap().effects[0].clone();
    assert_eq!(e.kind.tag(), "reverb");
    assert_eq!(plugins_state(&r.sh.app.studio).title, "Insert 3");
    // turn a knob with a drag: one undo step, heard in the render
    let z = lower_zone_rect();
    let lay =
        yamaar_ui::fxeditor::editor_layout(yamaar_ui::plugins::editor_rect(z.w, z.h), "reverb", 0);
    let (param, knob) = lay.knobs[0];
    let (kx, ky) = r.in_zone(knob);
    let depth = r.sh.app.manager.as_ref().unwrap().depth();
    r.sh.app.mouse_down(kx, ky);
    for d in 1..=4 {
        r.sh.app.mouse_drag(kx, ky - 10.0 * d as f32);
        r.pump();
    }
    r.sh.app.mouse_up_at(Some((kx, ky - 40.0)));
    r.pump();
    let turned = strip::strip(r.p(), three).unwrap().effects[0].clone();
    assert!(turned.params[param] > e.params[param], "{turned:?}");
    assert_eq!(r.sh.app.manager.as_ref().unwrap().depth(), depth + 1);
    assert_ne!(r.render(), dry);
    // Studio Mode shows Insert 3 after its tracks, and edits the very same effect
    r.flip();
    r.select_strip("Insert 3");
    r.plugins_tab();
    let shown = plugins_state(&r.sh.app.studio);
    assert_eq!(shown.title, "Insert 3");
    let (_, tag, params, ..) = shown.editor.expect("the effect's editor");
    assert_eq!(tag, "reverb");
    assert!((f64::from(params[param]) - turned.params[param]).abs() < 1e-6);
    let g = yamaar_ui::plugins::card_rects_at(1, 0.0)[0];
    let (bx, by) = r.in_zone(g.bypass);
    r.click(bx, by);
    assert!(strip::strip(r.p(), three).unwrap().effects[0].bypassed);
    // back in Beat Lab the strip says so; undo there takes back Studio's edit first, then Beat Lab's
    r.flip();
    r.sh.app.studio.open_page = 0;
    r.pump();
    let names = |r: &Rig| yamaar_ui::studio::insert_strip(&r.sh.app.studio, 3).inserts;
    assert_eq!(names(&r)[0].as_deref(), Some("Reverb (off)"));
    r.undo();
    assert_eq!(names(&r)[0].as_deref(), Some("Reverb"));
    r.undo();
    let back = strip::strip(r.p(), three).unwrap().effects[0].clone();
    assert_eq!(back.params, e.params);
    r.undo();
    assert!(
        strip::strip(r.p(), three).is_none(),
        "the Insert is empty again"
    );
}

#[test]
fn selecting_a_track_in_studio_mode_gives_the_plugins_tab_back_to_the_track() {
    let mut r = rig();
    r.route(10, 2);
    r.select_strip("Insert 2");
    assert_eq!(r.sh.app.studio.fx_insert(), Some(2));
    r.select_strip("Audio 1");
    assert_eq!(r.sh.app.studio.fx_insert(), None);
    assert!(r.sh.app.studio.tracks[0].header.selected);
}

#[test]
fn a_send_a_side_chain_and_automation_belong_to_the_insert_in_both_modes() {
    use yamaar_model::fx::{AutoPoint, AutoTarget};
    let mut r = rig();
    let ch = ChannelRef::Insert(7);
    r.route(10, 7);
    r.cmd(C::AddSend {
        channel: ch,
        to: yamaar_model::ids::TrackId::new(2),
    });
    r.cmd(C::AddEffect {
        channel: ch,
        kind: yamaar_model::EffectKind::Equalizer,
        params: vec![0.5; 13],
    });
    let e = strip::strip(r.p(), ch).unwrap().effects[0].id;
    let point = |beat, value| AutoPoint {
        beat,
        value,
        curve: None,
    };
    for target in [
        AutoTarget::Volume(ch),
        AutoTarget::Effect {
            channel: ch,
            effect: e,
            param: 1,
        },
    ] {
        r.cmd(C::SetAutomation {
            target,
            points: vec![point(0.0, 0.1), point(1.0, 0.9)],
        });
    }
    let text = r.text();
    r.flip();
    r.flip();
    assert_eq!(
        r.text(),
        text,
        "neither view writes the Insert back differently"
    );
    let rec = r.sh.app.studio.inserts.record(7);
    assert_eq!((rec.send_returns.len(), rec.volume_auto.len()), (1, 2));
    // the parameter automation is heard: without it the render differs
    let with = r.render();
    r.cmd(C::SetAutomation {
        target: AutoTarget::Effect {
            channel: ch,
            effect: e,
            param: 1,
        },
        points: vec![],
    });
    assert_ne!(r.render(), with);
}

#[test]
fn every_new_effect_plays_on_a_track_and_on_an_insert_and_has_an_editor() {
    for k in yamaar_fxparams::kit::KITS {
        let mut r = rig();
        r.route(10, 1);
        let kind = yamaar_model::EffectKind::from_tag(k.tag);
        assert_eq!(kind.tag(), k.tag);
        assert!(!matches!(kind, yamaar_model::EffectKind::Other(_)));
        for channel in [ChannelRef::Insert(1), ChannelRef::TrackStrip(1)] {
            r.cmd(C::AddEffect {
                channel,
                kind: kind.clone(),
                params: k.defaults().into_iter().map(f64::from).collect(),
            });
        }
        assert!(energy(&r.render()) > 1.0, "{}", k.tag); // `render` refuses any warning
        for strip in ["Insert 1", "Audio 1"] {
            r.select_strip(strip);
            r.plugins_tab();
            let s = plugins_state(&r.sh.app.studio);
            assert_eq!(s.cards[0].name, k.name, "{strip}");
            let (_, tag, params, ..) = s.editor.unwrap();
            assert_eq!((tag.as_str(), params.len()), (k.tag, k.params.len()));
            let z = lower_zone_rect();
            let e = yamaar_ui::plugins::editor_rect(z.w, z.h);
            let knobs = yamaar_ui::fxeditor::editor_layout(e, k.tag, 0).knobs;
            assert_eq!(knobs.len(), k.params.len(), "every parameter has a knob");
        }
    }
}
