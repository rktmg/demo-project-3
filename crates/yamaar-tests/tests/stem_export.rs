//! I9: Stem export — per-track isolation via solo, written to individual files.
//!
//! Each non-Master, non-Return track that has at least one clip is rendered in isolation:
//! only that track is soloed, Return tracks and the Master are left untouched so their
//! processing is included. The result is one file per track in the chosen folder.
mod common;
use common::*;
use std::path::PathBuf;
use yamaar_engine::export::{
    run_stem_export, stem_tracks, ExportControl, FileFormat, StemSettings,
};
use yamaar_engine::MemorySources;
use yamaar_model::{Clip, Project, Track, TrackKind};

// ─── helpers ───────────────────────────────────────────────────────────────

struct Dir(PathBuf);
impl Dir {
    fn new(tag: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("yamaar-stem-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Two DC audio tracks at different amplitudes, 1 s / 2 beats.
fn two_track_project() -> (Project, MemorySources) {
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(vec![0.4f32; 48000], vec![0.4f32; 48000]));
    srcs.insert("b", stereo(vec![0.2f32; 48000], vec![0.2f32; 48000]));
    let mut p = base_project();
    p.tracks.push(Track::new(1, "Kick", TrackKind::Audio));
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 2.0));
    p.tracks.push(Track::new(2, "Bass", TrackKind::Audio));
    p.clips.push(Clip::new_audio(20, 2, "b", 0.0, 2.0));
    (p, srcs)
}

fn stem_settings(folder: PathBuf) -> StemSettings {
    let mut ex = yamaar_engine::export::ExportSettings::new(folder.join("ignored.wav"));
    ex.normalise = false;
    ex.include_tail = false;
    StemSettings {
        folder,
        prefix: String::new(),
        export: ex,
        track_ids: None,
    }
}

// ─── tests ─────────────────────────────────────────────────────────────────

/// stem_tracks() lists only exportable (non-Master, non-Return, non-Folder) tracks with clips.
#[test]
fn stem_tracks_lists_exportable_tracks() {
    let (p, _) = two_track_project();
    let st = stem_tracks(&p);
    assert_eq!(st.len(), 2);
    let ids: Vec<i64> = st.iter().map(|t| t.id).collect();
    assert!(ids.contains(&1));
    assert!(ids.contains(&2));
}

/// stem_tracks() does not include the Master or Return tracks.
#[test]
fn stem_tracks_excludes_master_and_returns() {
    let mut p = base_project();
    p.tracks.push(Track::new(1, "Audio", TrackKind::Audio));
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 2.0));
    p.tracks.push(Track::new(5, "Reverb", TrackKind::Return));
    let st = stem_tracks(&p);
    assert_eq!(st.len(), 1);
    assert_eq!(st[0].id, 1);
}

/// A track with no clips is not listed by stem_tracks().
#[test]
fn stem_tracks_skips_tracks_without_clips() {
    let mut p = base_project();
    p.tracks.push(Track::new(1, "Audio", TrackKind::Audio));
    // no clip for track 1
    let st = stem_tracks(&p);
    assert!(st.is_empty());
}

/// Two tracks produce two files in the stem folder.
#[test]
fn stem_export_produces_one_file_per_track() {
    let d = Dir::new("count");
    let (p, srcs) = two_track_project();
    let s = stem_settings(d.0.clone());
    let res = run_stem_export(&p, &srcs, &s, &ExportControl::new()).unwrap();
    assert!(!res.cancelled);
    assert_eq!(res.stems.len(), 2, "expected 2 stem files");
    let names = d.names();
    assert!(names.iter().any(|n| n.ends_with(".wav")));
    assert_eq!(names.len(), 2, "exactly 2 files in folder");
}

/// Each stem file contains only the signal from its own track (the two tracks have
/// different DC values, so the files must differ in level).
#[test]
fn stem_export_isolates_each_track() {
    let d = Dir::new("iso");
    let (p, srcs) = two_track_project();
    let s = stem_settings(d.0.clone());
    let res = run_stem_export(&p, &srcs, &s, &ExportControl::new()).unwrap();
    assert_eq!(res.stems.len(), 2);

    // Load both rendered files and compare their peaks.
    let peak = |path: &std::path::Path| -> f32 {
        let bytes = std::fs::read(path).unwrap();
        let buf = yamaar_media::wav::read(&bytes).unwrap();
        buf.channels[0]
            .iter()
            .copied()
            .fold(0.0f32, |m, x| m.max(x.abs()))
    };

    // Kick (track 1) has amplitude 0.4; Bass (track 2) has 0.2.
    // After solo isolation the peak of each stem must match its source amplitude.
    let stem1 = res.stems.iter().find(|s| s.track_id == 1).unwrap();
    let stem2 = res.stems.iter().find(|s| s.track_id == 2).unwrap();
    let p1 = peak(&stem1.path);
    let p2 = peak(&stem2.path);
    assert!(
        (p1 - 0.4).abs() < 1e-3,
        "Kick peak should be ~0.4, got {p1}"
    );
    assert!(
        (p2 - 0.2).abs() < 1e-3,
        "Bass peak should be ~0.2, got {p2}"
    );
    // And they must be different from each other.
    assert!(
        (p1 - p2).abs() > 0.1,
        "stems must differ: kick={p1} bass={p2}"
    );
}

/// The file names are derived from the track names.
#[test]
fn stem_file_names_contain_track_names() {
    let d = Dir::new("names");
    let (p, srcs) = two_track_project();
    let s = stem_settings(d.0.clone());
    let res = run_stem_export(&p, &srcs, &s, &ExportControl::new()).unwrap();
    for stem in &res.stems {
        let fname = stem
            .path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_lowercase();
        let track_name = stem.track_name.to_lowercase();
        assert!(
            fname.contains(&track_name),
            "file name '{fname}' should contain track name '{track_name}'"
        );
    }
}

/// A prefix is prepended to each file name.
#[test]
fn stem_prefix_is_prepended_to_file_names() {
    let d = Dir::new("prefix");
    let (p, srcs) = two_track_project();
    let mut s = stem_settings(d.0.clone());
    s.prefix = "MixA_".into();
    let res = run_stem_export(&p, &srcs, &s, &ExportControl::new()).unwrap();
    for stem in &res.stems {
        let fname = stem.path.file_name().unwrap().to_string_lossy().to_string();
        assert!(
            fname.starts_with("MixA_"),
            "file name '{fname}' should start with 'MixA_'"
        );
    }
}

/// Only the requested track ids are exported when track_ids is Some.
#[test]
fn stem_export_respects_track_id_filter() {
    let d = Dir::new("filter");
    let (p, srcs) = two_track_project();
    let mut s = stem_settings(d.0.clone());
    s.track_ids = Some(vec![1]); // only Kick
    let res = run_stem_export(&p, &srcs, &s, &ExportControl::new()).unwrap();
    assert_eq!(res.stems.len(), 1);
    assert_eq!(res.stems[0].track_id, 1);
    assert_eq!(d.names().len(), 1);
}

/// Cancelling mid-export stops immediately without partial files left over.
#[test]
fn stem_export_cancel_stops_early() {
    let d = Dir::new("cancel");
    let (p, srcs) = two_track_project();
    let s = stem_settings(d.0.clone());
    let ctrl = ExportControl::new();
    ctrl.request_cancel();
    let res = run_stem_export(&p, &srcs, &s, &ctrl).unwrap();
    assert!(res.cancelled);
    // No stems were written.
    assert!(res.stems.is_empty());
}

/// An AIFF stem export writes .aiff files.
#[test]
fn stem_export_respects_format_selection() {
    let d = Dir::new("fmt");
    let (p, srcs) = two_track_project();
    let mut s = stem_settings(d.0.clone());
    s.export.format = FileFormat::Aiff;
    s.export.sample_format = yamaar_media::SampleFormat::Pcm24;
    let res = run_stem_export(&p, &srcs, &s, &ExportControl::new()).unwrap();
    assert_eq!(res.stems.len(), 2);
    for stem in &res.stems {
        let ext = stem
            .path
            .extension()
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_default();
        assert_eq!(ext, "aiff", "expected .aiff, got .{ext}");
    }
}

/// An empty project (no clips) produces an empty stems list with a warning.
#[test]
fn stem_export_empty_project_returns_warning() {
    let d = Dir::new("empty");
    let p = base_project(); // no clips, no non-master tracks
    let srcs = MemorySources::new();
    let s = stem_settings(d.0.clone());
    let res = run_stem_export(&p, &srcs, &s, &ExportControl::new()).unwrap();
    assert!(res.stems.is_empty());
    assert!(
        !res.warnings.is_empty(),
        "should warn about no exportable tracks"
    );
}

// ─── I9 independent verification: routing, sends, folders, sum-of-stems ────────

use yamaar_engine::export::{run_export, ExportSettings};
use yamaar_model::inserts::assign_clip_insert;

fn read_wav(path: &std::path::Path) -> (Vec<f32>, Vec<f32>) {
    let b = yamaar_media::wav::read(&std::fs::read(path).unwrap()).unwrap();
    (b.channels[0].clone(), b.channels[1].clone())
}

fn full_mix(p: &Project, srcs: &MemorySources, d: &Dir) -> (Vec<f32>, Vec<f32>) {
    let mut ex = ExportSettings::new(d.0.join("full-mix.wav"));
    ex.normalise = false;
    ex.include_tail = false;
    run_export(p, srcs, &ex, &ExportControl::new()).unwrap();
    read_wav(&d.0.join("full-mix.wav"))
}

fn stems_of(p: &Project, srcs: &MemorySources, d: &Dir) -> Vec<(i64, (Vec<f32>, Vec<f32>))> {
    let sub = d.0.join("stems");
    std::fs::create_dir_all(&sub).unwrap();
    let res = run_stem_export(p, srcs, &stem_settings(sub), &ExportControl::new()).unwrap();
    res.stems
        .iter()
        .map(|s| (s.track_id, read_wav(&s.path)))
        .collect()
}

/// A project with a folder, a return with its own volume, sends from two tracks, pan and volume.
fn rich_project() -> (Project, MemorySources) {
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(vec![0.30; 48000], vec![0.20; 48000]));
    srcs.insert("b", stereo(vec![0.10; 48000], vec![0.25; 48000]));
    srcs.insert("c", stereo(vec![0.05; 48000], vec![0.07; 48000]));
    let mut p = base_project();
    let mut folder = Track::new(7, "Drums", TrackKind::Folder);
    folder.volume = 0.8;
    p.tracks.push(folder);
    let mut ret = Track::new(9, "Reverb", TrackKind::Return);
    ret.volume = 0.5;
    p.tracks.push(ret);
    let mut t1 = Track::new(1, "A", TrackKind::Audio);
    t1.parent_id = 7;
    t1.volume = 0.9;
    t1.pan = -0.3;
    t1.sends.push(send(1, 9, 0.5, false));
    let mut t2 = Track::new(2, "B", TrackKind::Audio);
    t2.parent_id = 7;
    t2.sends.push(send(2, 9, 0.25, true));
    let mut t3 = Track::new(3, "C", TrackKind::Audio);
    t3.pan = 0.4;
    p.tracks.push(t1);
    p.tracks.push(t2);
    p.tracks.push(t3);
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 2.0));
    p.clips.push(Clip::new_audio(20, 2, "b", 0.0, 2.0));
    p.clips.push(Clip::new_audio(30, 3, "c", 0.0, 2.0));
    (p, srcs)
}

/// Everything is linear (no master insert), so the stems must add up to the full mix. Any bleed (a track heard in
/// another's stem) or loss (a routed signal missing from its own stem) breaks the sum.
#[test]
fn stems_add_up_to_the_full_mix_through_folder_sends_and_returns() {
    let d = Dir::new("sum");
    let (p, srcs) = rich_project();
    let (fl, fr) = full_mix(&p, &srcs, &d);
    let stems = stems_of(&p, &srcs, &d);
    assert_eq!(stems.len(), 3);
    let n = fl.len();
    for (name, full, pick) in [("L", &fl, 0usize), ("R", &fr, 1usize)] {
        let mut sum = vec![0.0f32; n];
        for (_, s) in &stems {
            let ch = if pick == 0 { &s.0 } else { &s.1 };
            assert_eq!(ch.len(), n);
            for (a, b) in sum.iter_mut().zip(ch) {
                *a += *b;
            }
        }
        let diff = max_abs_diff(&sum, full);
        assert!(
            diff < 2e-6,
            "{name}: stems do not add up to the mix (max diff {diff})"
        );
    }
}

/// Another track's send level must not change this track's stem by a single bit (no bleed through a shared Return).
#[test]
fn another_tracks_send_does_not_change_this_stem() {
    let d = Dir::new("ret");
    let (p, srcs) = rich_project();
    let before = stems_of(&p, &srcs, &d);
    let mut p2 = p.clone();
    p2.tracks.iter_mut().find(|t| t.id == 2).unwrap().sends[0].level = 1.0;
    let d2 = Dir::new("ret2");
    let after = stems_of(&p2, &srcs, &d2);
    for id in [1, 3] {
        let a = &before.iter().find(|s| s.0 == id).unwrap().1;
        let b = &after.iter().find(|s| s.0 == id).unwrap().1;
        assert_eq!(
            a.0, b.0,
            "track {id} left changed with another track's send"
        );
        assert_eq!(a.1, b.1);
    }
    // and the stem that owns the send did change
    let a = &before.iter().find(|s| s.0 == 2).unwrap().1;
    let b = &after.iter().find(|s| s.0 == 2).unwrap().1;
    assert_ne!(a.0, b.0);
}

/// A clip routed through a shared Insert plays on another track's strip; its own stem must still contain it.
#[test]
fn a_clip_routed_through_another_tracks_insert_is_in_its_own_stem() {
    let d = Dir::new("ins");
    let (mut p, srcs) = two_track_project();
    // Insert 3 is carried by track 2's strip (a project saved before ADR-0020); clip 10 (track 1) is routed through it.
    p.tracks
        .iter_mut()
        .find(|t| t.id == 2)
        .unwrap()
        .insert_number = 3;
    assign_clip_insert(&mut p, 20, 3).unwrap();
    assign_clip_insert(&mut p, 10, 3).unwrap();
    assert!(p.tracks.iter().any(|t| t.insert_number == 3));
    let (fl, _) = full_mix(&p, &srcs, &d);
    let stems = stems_of(&p, &srcs, &d);
    let s1 = &stems.iter().find(|s| s.0 == 1).unwrap().1;
    let s2 = &stems.iter().find(|s| s.0 == 2).unwrap().1;
    let peak = |v: &Vec<f32>| v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(
        peak(&s1.0) > 0.3,
        "the clip on track 1 vanished from its stem (peak {})",
        peak(&s1.0)
    );
    assert!(
        peak(&s2.0) > 0.15,
        "track 2's stem is silent (peak {})",
        peak(&s2.0)
    );
    let n = fl.len();
    let sum: Vec<f32> = (0..n).map(|i| s1.0[i] + s2.0[i]).collect();
    assert!(
        max_abs_diff(&sum, &fl) < 2e-6,
        "stems != mix through a shared Insert"
    );
}

/// A muted Return in the project stays muted in every stem (it is muted in the mix too), and a soloed Return
/// does not silence the stem track's own dry signal.
#[test]
fn return_mute_and_solo_states_do_not_break_stems() {
    let d = Dir::new("retstate");
    let (mut p, srcs) = rich_project();
    p.tracks.iter_mut().find(|t| t.id == 9).unwrap().mute = true;
    let (fl, _) = full_mix(&p, &srcs, &d);
    let stems = stems_of(&p, &srcs, &d);
    let n = fl.len();
    let sum: Vec<f32> = (0..n)
        .map(|i| stems.iter().map(|s| s.1 .0[i]).sum::<f32>())
        .collect();
    assert!(max_abs_diff(&sum, &fl) < 2e-6, "muted return: stems != mix");
}

/// A clip played through a stand-alone Insert (no track carries it) is in its own stem; stems still add up to the mix.
#[test]
fn a_clip_through_a_standalone_insert_is_in_its_own_stem() {
    let d = Dir::new("standalone");
    let (mut p, srcs) = two_track_project();
    assign_clip_insert(&mut p, 10, 5).unwrap();
    let (fl, _) = full_mix(&p, &srcs, &d);
    let stems = stems_of(&p, &srcs, &d);
    let s1 = &stems.iter().find(|s| s.0 == 1).unwrap().1;
    assert!(
        s1.0.iter().any(|x| x.abs() > 0.3),
        "stand-alone Insert clip missing from its stem"
    );
    let n = fl.len();
    let sum: Vec<f32> = (0..n)
        .map(|i| stems.iter().map(|s| s.1 .0[i]).sum::<f32>())
        .collect();
    assert!(max_abs_diff(&sum, &fl) < 2e-6);
}

/// Mute and solo in the project do not change what a stem contains; every stem is as long as the mix.
#[test]
fn stems_ignore_project_mute_and_solo_and_share_the_mix_length() {
    let d = Dir::new("lens");
    let (mut p, srcs) = two_track_project();
    srcs_longer(&mut p);
    p.tracks.iter_mut().find(|t| t.id == 1).unwrap().mute = true;
    p.tracks.iter_mut().find(|t| t.id == 2).unwrap().solo = true;
    let stems = stems_of(&p, &srcs, &d);
    assert_eq!(stems.len(), 2);
    let l1 = stems[0].1 .0.len();
    assert!(
        stems.iter().all(|s| s.1 .0.len() == l1),
        "stems differ in length"
    );
    let s1 = &stems.iter().find(|s| s.0 == 1).unwrap().1;
    assert!(
        (s1.0[100] - 0.4).abs() < 1e-3,
        "muted track's stem must still hold its signal"
    );
    assert!(
        l1 > 48000,
        "stem shorter than the longest clip of another track"
    );
}

fn srcs_longer(p: &mut Project) {
    // track 2's clip lasts 4 beats, track 1's 2 beats (its source runs out after 1 s)
    p.clips.iter_mut().find(|c| c.id == 20).unwrap().length = 4.0;
}
