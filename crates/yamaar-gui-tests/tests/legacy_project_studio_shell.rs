//! Projects made while lane rows existed, in Studio Mode (ADR-0032): their lane data keeps its meaning, their clips are shown
//! on tracks or listed as Unassigned, and Studio edits never invent lane data. AUTOMATED headless tests through the real shell
//! with real mouse events.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_model::lanes;
use yamaar_model::{Clip, ClipKind, Project, Track, TrackKind};

struct Rig {
    sh: StudioShell,
    path: PathBuf,
}

fn dir(tag: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!(
        "yamaar-lanes-{tag}-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn open(dir: &Path, p: &Project) -> Rig {
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh.app.studio.view.ppb = 40.0;
    sh.app.studio.view.scroll_x = 0.0;
    Rig { sh, path }
}

/// The "Beat Making" template: Pattern track 1 (pattern clip 2, lane 1), Audio track 2 (no clip), MIDI track 3 (clip 1, lane 3).
fn rig(tag: &str) -> Rig {
    open(
        &dir(tag),
        &yamaar_app::templates::build("Beat Making", 120.0, 4),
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
    fn st(&self) -> &yamaar_ui::studio::StudioState {
        &self.sh.app.studio
    }
    /// Pointer y of the middle of the shown row.
    fn row_y(&self, row: usize) -> f32 {
        let rows = yamaar_ui::studio::arrangement_rows(self.st());
        144.0 + rows[row].y + rows[row].height * 0.5 - self.st().view.scroll_y
    }
    fn x_of(&self, beat: f64) -> f32 {
        yamaar_ui::studio::nav_geometry().hbar.x + (beat * self.st().view.ppb) as f32
    }
    /// Screen rectangle of the clip with project id `id`.
    fn clip_rect(&self, id: i64) -> Rect {
        let rows = yamaar_ui::studio::arrangement_rows(self.st());
        let c = self.st().clips.iter().find(|c| c.id == id).expect("clip");
        let r = yamaar_ui::arrangement::clip_rect(&self.st().view, &rows[c.row], c);
        let g = yamaar_ui::studio::nav_geometry();
        Rect::new(g.hbar.x + r.x, 144.0 + r.y, r.w, r.h)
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
    fn lane_of(&self, id: i64) -> i64 {
        let p = self.p();
        lanes::clip_lane(p, p.clips.iter().find(|c| c.id == id).expect("clip"))
    }
    fn clip(&self, id: i64) -> &Clip {
        self.p().clips.iter().find(|c| c.id == id).expect("clip")
    }
    fn track_ids(&self) -> Vec<i64> {
        self.p().tracks.iter().map(|t| t.id).collect()
    }
    fn save_and_reload(&mut self) {
        self.sh.app.save_requested = true;
        self.pump();
        let path = self.path.to_str().unwrap().to_string();
        self.sh.load_project(&path, false).unwrap();
        self.pump();
        self.sh.app.studio.view.ppb = 40.0;
        self.sh.app.studio.view.scroll_x = 0.0;
    }
    /// Opens the Browser's Home category (Unassigned Content Area below the project).
    fn open_home(&mut self) {
        self.sh.app.studio.sidebar_page = yamaar_ui::sidebar::Page::Browser;
        let lay = yamaar_ui::browser::BrowserLayout::new(
            Rect::new(0.0, 52.0, 320.0, 824.0),
            self.st().browser.open,
        );
        if self.st().browser.open != Some(0) {
            let c = lay.chips[0];
            self.click(c.x + 40.0, c.y + 10.0);
        }
        assert_eq!(self.st().browser.open, Some(0));
    }
    /// The Unassigned rows now listed: (row index, name, detail).
    fn unassigned_rows(&self) -> Vec<(usize, String, String)> {
        self.st()
            .browser
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.kind == "unassigned")
            .map(|(i, r)| (i, r.name.clone(), r.detail.clone()))
            .collect()
    }
    fn home_row_pos(&self, k: usize) -> (f32, f32) {
        let lay =
            yamaar_ui::browser::BrowserLayout::new(Rect::new(0.0, 52.0, 320.0, 824.0), Some(0));
        let l = lay.list.unwrap();
        (
            l.x + 60.0,
            l.y + k as f32 * yamaar_ui::browser::ROW_H - self.st().browser.scroll
                + yamaar_ui::browser::ROW_H * 0.5,
        )
    }
}

fn rms(p: &Project) -> f64 {
    let r = yamaar_engine::render_project(
        p,
        &yamaar_engine::MemorySources::new(),
        &yamaar_engine::RenderSettings {
            sample_rate: 48000,
            tail_seconds: 0.0,
            ..Default::default()
        },
    );
    let v = &r.audio.channels[0];
    (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}

#[test]
fn studio_mode_never_writes_lane_data() {
    let mut r = rig("isolation");
    let before = r.text();
    assert!(!before.contains("beatLabLanes") && !before.contains("\"lane\""));
    // Studio edits: a clip moved between tracks, a track muted
    let id = r.st().clips.iter().find(|c| c.id == 1).unwrap().id;
    let rect = r.clip_rect(id);
    let from = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    r.drag(from, (from.0 + 40.0, r.row_y(1)));
    let after = r.text();
    assert!(
        !after.contains("beatLabLanes"),
        "Studio edits do not make lane headers"
    );
    assert!(!after.contains("\"lane\""), "nor lane numbers");
    assert!(!after.contains("lanes_bypassed"));
}

#[test]
fn loading_an_older_project_shows_its_lane_clips_on_category_studio_tracks_and_keeps_other_unassigned_clips(
) {
    // an older file: a lane clip with no track, and a clip that never had a lane
    let mut p = Project::new("1", "legacy");
    p.tracks.push(Track::new(1, "Master", TrackKind::Master));
    let mut lane = Clip::new_audio(10, -1, "", 4.0, 4.0);
    lane.beat_lab_lane = 2;
    let loose = Clip::new_audio(11, -1, "", 16.0, 4.0);
    p.clips.push(lane);
    p.clips.push(loose);
    let mut r = open(&dir("legacy-migrate"), &p);
    assert_eq!(r.p().clips.len(), 2, "no clip was added or copied");
    let t = r.clip(10).track_id;
    assert!(r.p().track(t).is_some_and(|t| t.kind == TrackKind::Audio));
    assert_eq!(
        r.clip(11).track_id,
        -1,
        "never placed on a lane: stays Unassigned"
    );
    assert_eq!(r.lane_of(10), 2, "still on its lane");
    // Studio shows the very same clip, once, on the new track
    assert_eq!(r.st().clips.iter().filter(|c| c.id == 10).count(), 1);
    assert!(r.st().clips.iter().all(|c| c.id != 11));
    // saving then loading again changes nothing further
    r.save_and_reload();
    assert_eq!(r.clip(10).track_id, t);
    assert_eq!(r.p().tracks.len(), 2);
}

#[test]
fn in_studio_mode_the_area_lists_kept_clips_and_assigning_one_gives_it_a_track_with_undo_and_save()
{
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    // the pattern clip (id 2) and the MIDI clip (id 1) lose their tracks, as when their tracks are deleted
    for c in &mut p.clips {
        c.track_id = -1;
        // as a track deletion leaves them (ADR-0018: the load migration keeps these Unassigned)
        c.raw.set(
            yamaar_model::lanes::KEPT_UNASSIGNED,
            yamaar_core::Value::Bool(true),
        );
    }
    p.clips
        .iter_mut()
        .find(|c| c.id == 2)
        .unwrap()
        .beat_lab_lane = 1;
    p.clips
        .iter_mut()
        .find(|c| c.id == 1)
        .unwrap()
        .beat_lab_lane = 3;
    let mut r = open(&dir("area-studio"), &p);
    let pattern_track = p
        .tracks
        .iter()
        .find(|t| t.kind == TrackKind::Pattern)
        .unwrap()
        .id;
    let midi_track = p
        .tracks
        .iter()
        .find(|t| t.kind == TrackKind::Midi)
        .unwrap()
        .id;
    r.open_home();
    let rows = r.unassigned_rows();
    assert_eq!(
        rows.len(),
        2,
        "both kept clips are listed in Studio Mode: {rows:?}"
    );
    assert!(rows.iter().any(|(_, _, d)| d.starts_with("Pattern")));
    assert!(rows.iter().any(|(_, _, d)| d.starts_with("MIDI")));
    assert!(
        r.st().clips.iter().all(|c| c.id != 2 && c.id != 1),
        "they have no Studio row"
    );
    // double click on the pattern row gives the clip the Pattern track
    let (k, _, _) = rows
        .iter()
        .find(|(_, _, d)| d.starts_with("Pattern"))
        .cloned()
        .unwrap();
    let (x, y) = r.home_row_pos(k);
    r.sh.app.tick(1.0);
    r.click(x, y);
    r.sh.app.tick(0.1);
    r.click(x, y);
    assert_eq!(
        r.clip(2).track_id,
        pattern_track,
        "assigned to the Pattern track"
    );
    assert_eq!(r.clip(1).track_id, -1, "the other is untouched");
    assert_eq!(r.unassigned_rows().len(), 1);
    // undo gives it back to the area; redo assigns it again
    assert!(r.sh.app.undo());
    r.pump();
    assert_eq!(r.clip(2).track_id, -1);
    assert_eq!(r.unassigned_rows().len(), 2);
    assert!(r.sh.app.redo());
    r.pump();
    assert_eq!(r.clip(2).track_id, pattern_track);
    // dropping the MIDI row on the Pattern track is refused with a message; on the MIDI track it assigns
    let (k, _, _) = r
        .unassigned_rows()
        .into_iter()
        .find(|(_, _, d)| d.starts_with("MIDI"))
        .unwrap();
    let (x, y) = r.home_row_pos(k);
    let prow = r
        .st()
        .tracks
        .iter()
        .position(|t| t.id == pattern_track)
        .unwrap();
    r.drag((x, y), (r.x_of(6.0), r.row_y(prow)));
    assert_eq!(r.clip(1).track_id, -1, "wrong kind of track: refused");
    assert!(
        r.st().status_message.contains("MIDI"),
        "{}",
        r.st().status_message
    );
    let mrow = r
        .st()
        .tracks
        .iter()
        .position(|t| t.id == midi_track)
        .unwrap();
    let (k, _, _) = r
        .unassigned_rows()
        .into_iter()
        .find(|(_, _, d)| d.starts_with("MIDI"))
        .unwrap();
    let (x, y) = r.home_row_pos(k);
    r.sh.app.tick(1.0);
    r.drag((x, y), (r.x_of(6.0), r.row_y(mrow)));
    assert_eq!(r.clip(1).track_id, midi_track);
    assert_eq!(r.clip(1).start, 6.0, "dropped at the snapped position");
    assert!(r.unassigned_rows().is_empty(), "the area is empty again");
    r.save_and_reload();
    assert_eq!(r.clip(1).track_id, midi_track);
    assert_eq!(r.clip(2).track_id, pattern_track);
}

#[test]
fn an_unassigned_clip_whose_audio_file_is_missing_is_listed_as_missing_and_kept() {
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    p.tracks.retain(|t| t.kind == TrackKind::Master);
    p.clips.clear();
    p.assets.push(yamaar_model::Asset {
        id: "gone".into(),
        storage: "absolute".into(),
        path: "/definitely/not/here/kick.wav".into(),
        duration_seconds: 1.0,
        sample_rate: 48000.0,
        channels: 2,
        ..Default::default()
    });
    p.clips
        .push(yamaar_model::Clip::new_audio(100, -1, "gone", 0.0, 4.0));
    p.clips.push(yamaar_model::Clip::new_audio(
        101,
        -1,
        "no-such-asset",
        4.0,
        4.0,
    ));
    let mut r = open(&dir("area-missing"), &p);
    r.open_home();
    let rows = r.unassigned_rows();
    assert_eq!(rows.len(), 2, "both clips are listed: {rows:?}");
    assert!(
        rows.iter()
            .all(|(_, _, d)| d.contains("audio file missing")),
        "both are marked missing: {rows:?}"
    );
    // selecting one says why there is no preview and keeps the clip
    let (x, y) = r.home_row_pos(rows[0].0);
    r.click(x, y);
    assert!(
        r.st().status_message.contains("missing"),
        "{}",
        r.st().status_message
    );
    assert_eq!(r.p().clips.len(), 2, "nothing was dropped");
    // after a save and load they are still listed and still kept
    r.save_and_reload();
    assert_eq!(r.p().clips.len(), 2);
    r.open_home();
    assert_eq!(r.unassigned_rows().len(), 2);
}

#[test]
fn a_lane_mute_silences_its_clip_and_solo_on_the_same_lane_wins_after_save_and_load() {
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    p.clips.retain(|c| c.kind == ClipKind::Pattern); // only the pattern clip
    p.clips[0].beat_lab_lane = 1;
    let open_level = rms(&p);
    assert!(open_level > 0.01, "the pattern is audible: {open_level}");
    lanes::edit_header(&mut p, 1, |h| {
        h.mute = true;
        h.solo = false;
    });
    let mut r = open(&dir("playback"), &p);
    assert!(rms(r.p()) < 1e-9, "a muted lane plays nothing");
    assert!(
        !r.p().tracks.iter().any(|t| t.mute),
        "it is not a track Mute"
    );
    r.save_and_reload();
    assert!(rms(r.p()) < 1e-9);
    lanes::edit_header(&mut p, 1, |h| {
        h.mute = true;
        h.solo = true;
    });
    let r = open(&dir("playback-solo"), &p);
    assert!(
        (rms(r.p()) - open_level).abs() < open_level * 1e-6,
        "Solo beats the lane's own Mute"
    );
}

/// A lane-muted clip that is split, duplicated or copied with its track stays silent: the copies are on the same lane,
/// whether the clip stores its lane or takes it from its track.
#[test]
fn copies_of_a_lane_muted_clip_stay_silent() {
    for stored in [0, 1] {
        let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
        p.clips.retain(|c| c.kind == ClipKind::Pattern);
        p.clips[0].beat_lab_lane = stored;
        p.clips[0].start = 0.0;
        p.clips[0].length = 4.0;
        let id = p.clips[0].id;
        let track = p.clips[0].track_id;
        let lane = lanes::clip_lane(&p, &p.clips[0]);
        assert!(lane > 0);
        lanes::edit_header(&mut p, lane, |h| {
            h.mute = true;
            h.solo = false;
        });
        let all_silent = |p: &Project| p.clips.iter().all(|c| lanes::clip_silenced_by_lane(p, c));

        let mut r = open(&dir("copies-dup"), &p);
        r.sh.app.studio.clips[0].selected = true;
        r.sh.app
            .menu_command(yamaar_ui::appmenu::cmd::EDIT_DUPLICATE);
        r.pump();
        assert_eq!(r.p().clips.len(), 2);
        assert!(all_silent(r.p()), "duplicate, stored lane {stored}");

        let mut r = open(&dir("copies-split"), &p);
        r.sh.app.studio.clips[0].selected = true;
        r.sh.app.studio.view.playhead_beats = 2.0;
        r.sh.app.menu_command(yamaar_ui::appmenu::cmd::EDIT_SPLIT);
        r.pump();
        assert_eq!(r.p().clips.len(), 2);
        assert!(all_silent(r.p()), "split, stored lane {stored}");

        let mut r = open(&dir("copies-track"), &p);
        let row = r.st().tracks.iter().position(|t| t.id == track).unwrap();
        let y = r.row_y(row);
        assert!(r
            .sh
            .app
            .context_click(yamaar_ui::studio::side_w() + 30.0, y));
        let e = r.sh.app.menu_entries();
        let item = e.iter().find(|e| e.0 == "Duplicate track").unwrap().2;
        r.click(item.x + 10.0, item.y + item.h * 0.5);
        assert_eq!(r.p().clips.len(), 2);
        assert_ne!(r.p().clips[0].track_id, r.p().clips[1].track_id);
        assert!(all_silent(r.p()), "duplicate track, stored lane {stored}");
        assert_eq!(r.clip(id).track_id, track);
    }
}

#[test]
fn deleting_a_studio_tracks_own_mixer_strip_keeps_track_and_clips_and_clears_routing_with_undo_redo(
) {
    use yamaar_edit::manager::ProjectCommand;
    use yamaar_model::ids::{ClipId, InsertNo};
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let track = p
        .tracks
        .iter()
        .find(|t| t.kind == TrackKind::Audio)
        .unwrap()
        .id;
    let (a, b) = (900, 901);
    p.clips.push(Clip::new_audio(a, track, "", 16.0, 4.0));
    p.clips.push(Clip::new_audio(b, track, "", 24.0, 4.0));
    let mut r = open(&dir("sa-strip"), &p);
    // a project saved before ADR-0020: the Studio track's own strip is Insert 6
    r.sh.app
        .manager
        .as_mut()
        .unwrap()
        .maintain(|p| p.track_mut(track).unwrap().insert_number = 6)
        .unwrap();
    r.pump();
    let ins = InsertNo::new(6).unwrap();
    let apply = |r: &mut Rig, c: ProjectCommand| {
        r.sh.app.manager.as_mut().unwrap().apply(c).unwrap();
        r.pump();
    };
    for id in [a, b] {
        apply(
            &mut r,
            ProjectCommand::AssignClipInsert {
                clip: ClipId::new(id),
                insert: ins,
            },
        );
    }
    // clip unassignment is NOT channel deletion: with one clip left the strip stays
    apply(
        &mut r,
        ProjectCommand::ClearClipInsert {
            clip: ClipId::new(a),
        },
    );
    assert_eq!(r.clip(a).insert_index, 0);
    assert_eq!(r.clip(b).insert_index, 6);
    assert_eq!(
        r.p().track(track).unwrap().insert_number,
        6,
        "the channel stays"
    );
    // deleting the strip: track and both clips stay, every routing reference is cleared
    let (tracks, clips) = (r.track_ids(), r.p().clips.len());
    let before = r.text();
    apply(&mut r, ProjectCommand::DeleteInsert { insert: ins });
    let after = r.text();
    assert_ne!(after, before);
    assert_eq!(r.track_ids(), tracks, "the Studio track stays");
    assert_eq!(r.p().clips.len(), clips, "no clip was deleted");
    assert_eq!(r.p().track(track).unwrap().insert_number, 0);
    assert!(
        r.p().clips.iter().all(|c| c.insert_index != 6),
        "no dangling routing"
    );
    assert!(yamaar_model::validate::validate(r.p()).is_empty());
    assert_eq!(
        r.st()
            .clips
            .iter()
            .filter(|c| c.id == a || c.id == b)
            .count(),
        2
    );
    assert!(
        !r.st().inserts.records.contains_key(&6),
        "no stand-alone Insert 6 either"
    );
    // undo restores the strip and the routing exactly; redo deletes again
    assert!(r.sh.app.undo());
    r.pump();
    assert_eq!(r.text(), before);
    assert_eq!(r.clip(b).insert_index, 6);
    assert!(r.sh.app.redo());
    r.pump();
    assert_eq!(r.text(), after);
}
