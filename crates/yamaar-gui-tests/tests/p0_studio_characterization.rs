//! P0 characterization tests T6, T7, T11 and T14 (Master Architecture planning package, `P0_CHARACTERIZATION_TESTS.md`).
//! AUTOMATED, headless, through the real shell and the real track context menu. They pin TODAY's behaviour; nothing in the
//! production code is touched.
//!
//! * T6 pinned `known_` behaviour (deleting a track deleted its clips); inverted in P2.6 to `delete_track_keeps_clips_unassigned`.
//! * T7 stays: the sends into a deleted Return go with it.
//! * T11 pins how a clip that belongs to no lane is carried (parked), not drawn, in Beat Lab and never lost.
//! * T14 guards the layering: the engine renders a `Project`, never UI state.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Clip, Effect, EffectKind, Project, Send, Track, TrackKind};

struct Rig {
    sh: StudioShell,
}

/// Vox (audio, EQ, a send into Verb, clip 10), Keys (midi, clip 11), Verb (return), Master.
fn rig(name: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-p0-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    let mut p = Project::new("p0", "P0");
    let mut v = Track::new(1, "Vox", TrackKind::Audio);
    v.effects
        .push(Effect::new(5, EffectKind::Equalizer, vec![]));
    v.sends.push(Send::new(1, 3, 0.5, false));
    let mut k = Track::new(2, "Keys", TrackKind::Midi);
    k.sends.push(Send::new(2, 3, 0.25, false));
    p.tracks = vec![
        v,
        k,
        Track::new(3, "Verb", TrackKind::Return),
        Track::new(4, "Master", TrackKind::Master),
    ];
    p.clips.push(Clip::new_audio(10, 1, "", 0.0, 4.0));
    p.clips.push(Clip::new_audio(11, 2, "", 4.0, 4.0));
    let path = dir.join("song.json");
    fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), false).unwrap();
    sh.pump(Some(Duration::ZERO));
    Rig { sh }
}

impl Rig {
    fn pump(&mut self) {
        self.sh.pump(Some(Duration::ZERO));
    }
    fn p(&self) -> &Project {
        self.sh.project().unwrap()
    }
    fn names(&self) -> Vec<String> {
        self.p().tracks.iter().map(|t| t.name.clone()).collect()
    }
    /// Right click in the middle of Studio row `row`, then choose a menu entry.
    fn row_menu(&mut self, row: usize, entry: &str) {
        let rows = yamaar_ui::studio::arrangement_rows(&self.sh.app.studio);
        let y = 144.0 + rows[row].y + rows[row].height * 0.5 - self.sh.app.studio.view.scroll_y;
        assert!(self.sh.app.context_click(420.0, y), "no menu on row {row}");
        let e = self
            .sh
            .app
            .menu_entries()
            .into_iter()
            .find(|(t, _, _)| t == entry)
            .unwrap_or_else(|| panic!("menu has no {entry:?}"));
        assert!(e.1, "{entry} should be enabled");
        self.sh.app.mouse_down(e.2.x + 10.0, e.2.y + e.2.h * 0.5);
        self.pump();
    }
}

/// T6 (inverted in P2.6, ADR-0004; was `known_deleting_track_removes_its_clips`): deleting a track keeps its clips as
/// Unassigned content; Undo puts the track and its clips back together.
#[test]
fn delete_track_keeps_clips_unassigned() {
    let mut r = rig("t6");
    assert_eq!(r.names(), ["Vox", "Keys", "Verb", "Master"]);
    let ids = |r: &Rig| {
        let mut v = r.p().clips.iter().map(|c| c.id).collect::<Vec<_>>();
        v.sort();
        v
    };
    assert_eq!(ids(&r), [10, 11]);
    r.row_menu(0, "Delete track"); // Vox, which owns clip 10
    assert_eq!(r.names(), ["Keys", "Verb", "Master"]);
    assert_eq!(ids(&r), [10, 11], "no clip was destroyed");
    let kept = r.p().clips.iter().find(|c| c.id == 10).unwrap();
    assert_eq!(kept.track_id, -1, "the clip is Unassigned (no track)");
    assert!(
        yamaar_model::inserts::is_unassigned_audio(r.p(), kept),
        "and the engine plays it to the Master"
    );
    assert!(
        r.sh.app.studio.status_message.contains("Unassigned"),
        "{}",
        r.sh.app.studio.status_message
    );
    assert_eq!(r.p().clips.iter().find(|c| c.id == 11).unwrap().track_id, 2);
    // the project saves and loads with the Unassigned clip
    let text = yamaar_project::write_project_string(r.p());
    let back = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(back.clips.len(), 2);
    // undo brings the track back and the clip returns to it
    assert!(r.sh.app.undo());
    r.pump();
    assert_eq!(r.names(), ["Vox", "Keys", "Verb", "Master"]);
    assert_eq!(ids(&r), [10, 11]);
    assert_eq!(r.p().clips.iter().find(|c| c.id == 10).unwrap().track_id, 1);
    // redo deletes the track again and keeps the clip again
    assert!(r.sh.app.redo());
    r.pump();
    assert_eq!(r.names(), ["Keys", "Verb", "Master"]);
    assert_eq!(ids(&r), [10, 11]);
    assert_eq!(
        r.p().clips.iter().find(|c| c.id == 10).unwrap().track_id,
        -1
    );
}

/// T7
#[test]
fn current_delete_track_removes_sends_into_deleted_return() {
    let mut r = rig("t7");
    assert_eq!(r.p().tracks[0].sends.len(), 1);
    assert_eq!(r.p().tracks[1].sends.len(), 1);
    r.row_menu(2, "Delete track"); // the Return "Verb"
    assert_eq!(r.names(), ["Vox", "Keys", "Master"]);
    assert!(
        r.p().tracks.iter().all(|t| t.sends.is_empty()),
        "every send into the deleted Return went with it"
    );
    assert_eq!(r.p().clips.len(), 2, "no clip was on the Return");
    assert_eq!(r.p().tracks[0].effects.len(), 1, "other track data stays");
    // undo restores the Return and the sends into it
    assert!(r.sh.app.undo());
    r.pump();
    assert_eq!(r.names(), ["Vox", "Keys", "Verb", "Master"]);
    assert_eq!(r.p().tracks[0].sends.len(), 1);
    assert_eq!(r.p().tracks[1].sends.len(), 1);
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn deps_of(name: &str) -> Vec<String> {
    let m = fs::read_to_string(root().join("crates").join(name).join("Cargo.toml")).unwrap();
    let mut out = Vec::new();
    let mut in_deps = false;
    for l in m.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            in_deps = t == "[dependencies]" || t.starts_with("[dependencies.");
            continue;
        }
        if in_deps && !t.is_empty() && !t.starts_with('#') {
            if let Some((k, _)) = t.split_once('=') {
                out.push(k.trim().to_string());
            }
        }
    }
    out.sort();
    out
}

/// T14
#[test]
fn current_engine_build_does_not_read_ui_state() {
    // the engine and the model are built from a `Project` and below: their dependency lists name no UI, window, graphics,
    // app or project-file crate, so no UI state can reach a render
    assert_eq!(
        deps_of("yamaar-engine"),
        ["yamaar-core", "yamaar-dsp", "yamaar-media", "yamaar-model"]
    );
    assert_eq!(deps_of("yamaar-model"), ["yamaar-core"]);
    assert_eq!(deps_of("yamaar-edit"), ["yamaar-core", "yamaar-model"]);
    // and nothing in their sources names a UI crate
    for c in ["yamaar-engine", "yamaar-model", "yamaar-edit"] {
        let mut stack = vec![root().join("crates").join(c).join("src")];
        while let Some(d) = stack.pop() {
            for e in fs::read_dir(d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let s = fs::read_to_string(&p).unwrap();
                    for banned in [
                        "yamaar_ui",
                        "yamaar_gfx",
                        "yamaar_window",
                        "yamaar_app",
                        "StudioState",
                    ] {
                        assert!(!s.contains(banned), "{p:?} mentions {banned}");
                    }
                }
            }
        }
    }
}
