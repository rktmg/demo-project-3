//! C01 regression: looking at and editing a project must never replace or delete its data. AUTOMATED headless tests through the
//! real shell. A project with tracks, clips, an effect, a send, a return and a Master is loaded, edited, undone, saved,
//! reloaded and auto-saved, and the project text must come out as it should.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Clip, Effect, EffectKind, Project, Send, Track, TrackKind};

struct Rig {
    sh: StudioShell,
    dir: PathBuf,
    path: PathBuf,
}

fn rig(name: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-c01-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    let mut p = Project::new("c01", "C01");
    let mut v = Track::new(1, "Vox", TrackKind::Audio);
    v.volume = 0.6;
    v.effects
        .push(Effect::new(5, EffectKind::Equalizer, vec![]));
    v.sends.push(Send::new(1, 3, 0.5, false));
    p.tracks = vec![
        v,
        Track::new(2, "Keys", TrackKind::Midi),
        Track::new(3, "Verb", TrackKind::Return),
        Track::new(4, "Master", TrackKind::Master),
    ];
    p.clips.push(Clip::new_audio(10, 1, "", 0.0, 4.0));
    p.clips.push(Clip::new_audio(11, 2, "", 4.0, 4.0));
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), false).unwrap();
    sh.pump(Some(Duration::ZERO));
    Rig { sh, dir, path }
}

impl Rig {
    fn text(&self) -> String {
        yamaar_project::write_project_string(self.sh.project().unwrap())
    }
    fn names(&self) -> Vec<String> {
        self.sh
            .project()
            .unwrap()
            .tracks
            .iter()
            .map(|t| t.name.clone())
            .collect()
    }
    fn wait(&mut self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            self.sh.pump(Some(Duration::from_millis(5)));
        }
    }
}

#[test]
fn opening_a_project_and_changing_editor_tabs_leaves_it_byte_identical() {
    let mut r = rig("bytes");
    let before = r.text();
    for page in [0, 1, 2, 3, 4, 5, 0] {
        r.sh.app.studio.open_page = page;
        r.sh.pump(Some(Duration::ZERO));
        assert_eq!(r.text(), before, "page {page} changed the project");
    }
    assert_eq!(r.names(), ["Vox", "Keys", "Verb", "Master"]);
}

#[test]
fn an_edit_undoes_and_redoes_without_losing_tracks() {
    let mut r = rig("undo");
    let before = r.text();
    r.sh.app.remember_for_undo();
    r.sh.app.studio.tracks[0].header.mute = true;
    r.sh.pump(Some(Duration::ZERO));
    let edited = r.text();
    assert!(r.sh.app.undo());
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.text(), before);
    assert!(r.sh.app.redo());
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.text(), edited);
    assert_eq!(r.names(), ["Vox", "Keys", "Verb", "Master"]);
    assert_eq!(r.sh.project().unwrap().clips.len(), 2);
}

fn choose(sh: &mut StudioShell, text: &str) {
    let e = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|(t, _, _)| t == text)
        .unwrap_or_else(|| panic!("menu has no {text:?}"));
    assert!(e.1, "{text} should be enabled");
    sh.app.mouse_down(e.2.x + 10.0, e.2.y + e.2.h * 0.5);
    sh.pump(Some(Duration::ZERO));
}

#[test]
fn only_an_explicit_delete_removes_a_track_and_undo_brings_the_same_track_back() {
    let mut r = rig("delete");
    let before = r.text();
    // a track that is merely missing from the UI rows is not deleted
    let hidden = r.sh.app.studio.tracks.remove(1);
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.names(), ["Vox", "Keys", "Verb", "Master"]);
    assert_eq!(r.sh.project().unwrap().clips.len(), 2);
    r.sh.app.studio.tracks.insert(1, hidden);
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.text(), before);
    // the user deletes "Vox" (effects, a send and a clip) through the real track menu
    let mut y = 144.0 - r.sh.app.studio.nav.scroll_y;
    y += 20.0;
    assert!(r.sh.app.context_click(420.0, y));
    choose(&mut r.sh, "Delete track");
    assert_eq!(r.names(), ["Keys", "Verb", "Master"]);
    // ADR-0004: the deleted track's clip is kept (Unassigned), not destroyed
    assert_eq!(r.sh.project().unwrap().clips.len(), 2);
    assert!(r.sh.app.undo());
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.names(), ["Vox", "Keys", "Verb", "Master"]);
    assert_eq!(r.sh.project().unwrap().clips.len(), 2);
    let sorted = |p: &Project| {
        let mut q = p.clone();
        q.clips.sort_by_key(|c| c.id);
        yamaar_project::write_project_string(&q)
    };
    let mut orig = yamaar_project::read_project_str(&before).unwrap();
    orig.clips.sort_by_key(|c| c.id);
    assert_eq!(
        sorted(r.sh.project().unwrap()),
        yamaar_project::write_project_string(&orig),
        "the undone delete is not the original track"
    );
    // redo deletes it again
    assert!(r.sh.app.redo());
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.names(), ["Keys", "Verb", "Master"]);
}

#[test]
fn a_saved_file_and_a_reload_match() {
    let mut r = rig("save");
    let before = std::fs::read_to_string(&r.path).unwrap();
    r.sh.app.save_requested = true;
    r.sh.pump(Some(Duration::ZERO));
    let saved = std::fs::read_to_string(&r.path).unwrap();
    let a = yamaar_project::read_project_str(&before).unwrap();
    let b = yamaar_project::read_project_str(&saved).unwrap();
    assert_eq!(a.tracks.len(), b.tracks.len());
    assert_eq!(a.clips.len(), b.clips.len());
    assert_eq!(b.tracks[0].effects.len(), 1);
    assert_eq!(b.tracks[0].sends.len(), 1);
    r.sh.load_project(r.path.to_str().unwrap(), false).unwrap();
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.names(), ["Vox", "Keys", "Verb", "Master"]);
    assert_eq!(r.sh.project().unwrap().clips.len(), 2);
}

#[test]
fn autosave_never_writes_a_damaged_project() {
    let mut r = rig("autosave");
    r.sh.app.studio.settings.auto_save = true;
    r.sh.app.studio.settings.auto_save_secs = 1;
    r.sh.app.remember_for_undo();
    r.sh.app.studio.tracks[0].header.mute = true;
    r.wait(1300);
    r.sh.app.undo();
    r.wait(1300);
    let dir = r.dir.join("cfg").join("recovery");
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let t = std::fs::read_to_string(e.path()).unwrap_or_default();
        if let Ok(p) = yamaar_project::read_project_str(&t) {
            assert_eq!(p.tracks.len(), 4, "a recovery copy lost tracks");
            assert_eq!(p.clips.len(), 2, "a recovery copy lost clips");
        }
    }
}
