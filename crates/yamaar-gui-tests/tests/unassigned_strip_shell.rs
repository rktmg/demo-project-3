//! Clips without a track (ADR-0030) through the real shell with real mouse and key events: where they are shown after "Delete
//! track", and every way back to a track, in Studio Mode and in Beat Lab. Each change is one undo step that gives back the exact
//! project; nothing is lost.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_core::Value;
use yamaar_gfx::Rect;
use yamaar_model::fx::AutoTarget;
use yamaar_model::routing::ChannelRef;
use yamaar_model::{lanes, unassigned, Asset, Clip, ClipKind, Note, Project, Track, TrackKind};
use yamaar_ui::app::AppKey;
use yamaar_ui::strip::{self, Shows};

struct Rig {
    sh: StudioShell,
    path: std::path::PathBuf,
}

fn project() -> Project {
    let mut p = Project::new("loose", "Loose");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Keys", TrackKind::Midi),
        Track::new(3, "Beats", TrackKind::Pattern),
        Track::new(4, "Spare", TrackKind::Audio),
        Track::new(9, "Master", TrackKind::Master),
    ];
    p.assets = vec![Asset {
        id: "a".into(),
        storage: "external".into(),
        path: "a.wav".into(),
        relative_path: "a.wav".into(),
        sample_rate: 48000.0,
        duration_seconds: 9.0,
        channels: 2,
        ..Default::default()
    }];
    let clip = |id: i64, track: i64, kind: ClipKind, start: f64| {
        let asset = if kind == ClipKind::Audio { "a" } else { "" };
        let mut c = Clip::new_audio(id, track, asset, start, 4.0);
        c.name = format!("clip {id}");
        c.kind = kind;
        c
    };
    let mut keys = clip(20, 2, ClipKind::Midi, 4.0);
    keys.notes = vec![Note {
        id: 1,
        pitch: 60,
        velocity: 0.8,
        start: 0.0,
        length: 1.0,
        raw: Default::default(),
    }]
    .into();
    p.clips = vec![
        clip(10, 1, ClipKind::Audio, 0.0),
        clip(11, 1, ClipKind::Audio, 8.0),
        keys,
    ]
    .into();
    yamaar_model::rack::add_pattern(&mut p).unwrap();
    let mut beat = clip(30, 3, ClipKind::Pattern, 0.0);
    beat.raw.set("patternId", Value::Num(1.0));
    p.clips.push(beat);
    let t = AutoTarget::Volume(ChannelRef::TrackStrip(4));
    yamaar_model::autoclip::add(&mut p, t, "Fade", (12.0, 4.0), None, (3, 0)).unwrap();
    p
}

fn rig(name: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-loose-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&project())).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    Rig { sh, path }
}

impl Rig {
    fn p(&self) -> &Project {
        self.sh.project().unwrap()
    }
    fn clip(&self, id: i64) -> &Clip {
        self.p().clips.iter().find(|c| c.id == id).unwrap()
    }
    fn text(&mut self) -> String {
        self.sh.pump(Some(Duration::ZERO));
        yamaar_project::write_project_string(self.p())
    }
    fn loose(&self) -> Vec<i64> {
        unassigned::list(self.p()).iter().map(|u| u.clip).collect()
    }
    fn click(&mut self, at: (f32, f32)) {
        self.sh.app.tick(1.0); // never the second half of a double click
        self.press(at);
    }
    fn press(&mut self, at: (f32, f32)) {
        self.sh.app.mouse_down(at.0, at.1);
        self.sh.app.mouse_up_at(Some(at));
        self.sh.pump(Some(Duration::ZERO));
    }
    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.sh.app.tick(1.0);
        self.sh.app.mouse_down(from.0, from.1);
        self.sh.app.mouse_drag(from.0 + 8.0, from.1 - 8.0);
        self.sh.app.mouse_drag(to.0, to.1);
        self.sh.app.mouse_up_at(Some(to));
        self.sh.pump(Some(Duration::ZERO));
    }
    fn row_y(&self, row: usize) -> f32 {
        let r = &yamaar_ui::studio::arrangement_rows(&self.sh.app.studio)[row];
        144.0 + r.y + 20.0
    }
    fn x_of(&self, beat: f64) -> f32 {
        let v = &self.sh.app.studio.view;
        yamaar_ui::studio::nav_geometry().hbar.x + (beat * v.ppb - v.scroll_x) as f32
    }
    fn pick(&mut self, item: &str) {
        let of = |v: Vec<(String, bool, Rect)>| v.into_iter().find(|e| e.0 == item);
        let app = &self.sh.app;
        let e = of(app.submenu_entries()).or_else(|| of(app.menu_entries()));
        let e = e.unwrap_or_else(|| panic!("no entry {item}: {:?}", app.menu_entries()));
        assert!(e.1, "{item} is disabled");
        self.press((e.2.x + e.2.w / 2.0, e.2.y + e.2.h / 2.0));
    }
    fn delete_track(&mut self, name: &str) {
        let rows = &self.sh.app.studio.tracks;
        let row = rows.iter().position(|t| t.header.name == name).unwrap();
        let y = self.row_y(row);
        assert!(self
            .sh
            .app
            .context_click(yamaar_ui::studio::side_w() + 30.0, y));
        self.pick("Delete track");
    }
    /// The middle of a clip in the strip.
    fn in_strip(&self, clip: i64) -> (f32, f32) {
        let st = &self.sh.app.studio;
        let r = st.strip_rects().expect("the strip is open");
        assert_eq!(st.strip.as_ref().unwrap().shows, Shows::Unassigned);
        for (k, g) in strip::loose_rows(st).iter().enumerate() {
            if let Some(u) = g.clips.iter().find(|u| u.clip == clip) {
                let at = strip::loose_rect(&r, &st.view, strip::loose_row(&r, k), u);
                return (at.x + at.w / 2.0, at.y + at.h / 2.0);
            }
        }
        panic!("clip {clip} is not in the strip");
    }
    fn selected(&self) -> Vec<i64> {
        let st = &self.sh.app.studio;
        let all = st.clips.iter().chain(&st.parked_clips);
        let mut v: Vec<i64> = all.filter(|c| c.selected).map(|c| c.id).collect();
        v.sort_unstable();
        v
    }
}

#[test]
fn deleting_a_track_shows_where_its_clips_are_and_a_drag_gives_them_a_track_again() {
    let mut r = rig("drag");
    let before = r.text();
    r.delete_track("Vox");
    assert_eq!(r.loose(), [10, 11]);
    let status = r.sh.app.studio.status_message.clone();
    assert!(
        status.contains("Unassigned") && status.contains("under the tracks"),
        "{status}"
    );
    let kept = r.text();
    // the row says which track they are from; a click on the name takes both
    let rects = r.sh.app.studio.strip_rects().unwrap();
    assert_eq!(strip::loose_rows(&r.sh.app.studio)[0].name, "Vox");
    let head = strip::loose_row(&rects, 0);
    r.click((head.x + 20.0, head.y + 10.0));
    assert_eq!(r.selected(), [10, 11]);
    // dropped on a MIDI track they stay, and the message says what they need
    let from = r.in_strip(10);
    let (keys, spare) = (r.row_y(0), r.row_y(2));
    let grab = from.0 - r.x_of(0.0);
    r.drag(from, (r.x_of(4.0) + grab, keys));
    assert_eq!(r.text(), kept);
    let status = &r.sh.app.studio.status_message;
    assert!(status.contains("audio track"), "{status}");
    // on an audio track both go, four beats later, as one step
    let depth = r.sh.app.manager.as_ref().unwrap().depth();
    let from = r.in_strip(10);
    r.drag(from, (r.x_of(4.0) + grab, spare));
    assert!(r.loose().is_empty(), "{}", r.sh.app.studio.status_message);
    assert_eq!((r.clip(10).track_id, r.clip(10).start), (4, 4.0));
    assert_eq!((r.clip(11).track_id, r.clip(11).start), (4, 12.0));
    assert!(r.clip(10).raw.get(lanes::KEPT_UNASSIGNED).is_none());
    assert_eq!(r.sh.app.manager.as_ref().unwrap().depth(), depth + 1);
    assert!(r.sh.app.studio.strip.is_none(), "nothing is left to show");
    let moved = r.text();
    assert!(r.sh.app.undo());
    assert_eq!(r.text(), kept);
    assert!(r.sh.app.undo());
    assert_eq!(r.text(), before);
    assert!(r.sh.app.redo() && r.sh.app.redo());
    assert_eq!(r.text(), moved);
}

#[test]
fn every_kind_of_clip_comes_back_on_new_tracks_with_the_old_names() {
    let mut r = rig("new");
    let before = r.text();
    let old = r.p().clone();
    for t in ["Vox", "Keys", "Beats"] {
        r.delete_track(t);
    }
    assert_eq!(
        r.loose().len(),
        5,
        "two audio, one MIDI, one pattern, one automation"
    );
    let rows = strip::loose_rows(&r.sh.app.studio);
    let names: Vec<&str> = rows.iter().map(|g| g.name).collect();
    assert_eq!(names, ["Vox", "Keys", "Beats"]);
    // saved and opened again they are still there, and know where they come from
    let kept = r.text();
    r.sh.app.key(AppKey::Save);
    r.sh.pump(Some(Duration::ZERO));
    let path = r.path.clone();
    r.sh.load_project(path.to_str().unwrap(), true).unwrap();
    assert_eq!(r.text(), kept);
    let list = unassigned::list(r.p());
    assert!(list.iter().all(|u| u.from.is_some()));
    assert_eq!(list.iter().filter(|u| u.silent).count(), 1);
    // the empty part of the arrangement opens the list again
    r.sh.app.clear_history();
    let at = (r.x_of(20.0), r.row_y(0));
    assert!(r.sh.app.context_click(at.0, at.1));
    r.pick("Show unassigned clips (5)");
    // a right click on the name of a deleted track is for all of its clips, not for the track the strip covers
    let rects = r.sh.app.studio.strip_rects().unwrap();
    let head = strip::loose_row(&rects, 0);
    assert!(r.sh.app.context_click(head.x + 20.0, head.y + 10.0));
    let menu = r.sh.app.menu_entries();
    assert!(
        menu.iter()
            .any(|e| e.0 == "New audio track from these clips"),
        "{menu:?}"
    );
    assert!(menu.iter().any(|e| e.0 == "Delete 2 clips"), "{menu:?}");
    r.pick("Give every clip a new track");
    assert!(r.loose().is_empty());
    for (id, name) in [(10, "Vox"), (11, "Vox"), (20, "Keys"), (30, "Beats")] {
        let t = r.p().track(r.clip(id).track_id).unwrap();
        assert_eq!(t.name, name, "clip {id}");
        let was = old.clips.iter().find(|c| c.id == id).unwrap();
        assert_eq!(r.clip(id).start, was.start);
        assert_eq!(r.clip(id).notes, was.notes);
    }
    assert_eq!(r.p().tracks.last().unwrap().kind, TrackKind::Master);
    assert!(r.sh.app.undo());
    assert_eq!(r.text(), kept, "one step");
    assert_ne!(kept, before);
}

#[test]
fn the_delete_key_deletes_the_clip_chosen_in_the_strip_and_nothing_else() {
    let mut r = rig("key");
    r.delete_track("Vox");
    let kept = r.text();
    let at = r.in_strip(11);
    r.click(at);
    assert_eq!(r.selected(), [11]);
    assert!(r.sh.app.key(AppKey::Delete));
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.loose(), [10]);
    assert!(r.sh.app.undo());
    assert_eq!(r.text(), kept);
    // a clip chosen on the tracks takes the place of the one chosen in the strip
    let at = r.in_strip(11);
    r.click(at);
    let at = (r.x_of(6.0), r.row_y(0));
    r.click(at);
    assert_eq!(r.selected(), [20]);
    // a double click finds a track by itself
    let at = r.in_strip(11);
    r.click(at);
    r.press(at);
    assert_eq!(r.clip(11).track_id, 4);
    assert_eq!(r.clip(11).start, 8.0);
}
