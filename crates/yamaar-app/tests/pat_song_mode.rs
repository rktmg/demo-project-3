//! PAT mode renders: `audition_project` keeps only the selected pattern (G01). AUTOMATED, offline renders.

use yamaar_engine::rack::{audition_project, pattern_beats};
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_model::{ClipKind, Project, TrackKind};

fn song() -> Project {
    // the "Beat Making" template: a pattern clip, a MIDI clip and audio-less tracks
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    p.settings.bpm = 120.0;
    p
}

fn render(p: &Project) -> Vec<f32> {
    render_project(
        p,
        &MemorySources::new(),
        &RenderSettings {
            sample_rate: 48000,
            tail_seconds: 0.0,
            ..Default::default()
        },
    )
    .audio
    .channels[0]
        .clone()
}

fn rms(v: &[f32]) -> f64 {
    (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}

fn pattern_id(p: &Project) -> i64 {
    let c = p
        .clips
        .iter()
        .find(|c| c.kind == ClipKind::Pattern)
        .expect("a pattern clip");
    c.raw.get("patternId").unwrap().f64_or(-1.0) as i64
}

#[test]
fn the_audition_is_one_pattern_long_and_has_no_other_clip() {
    let p = song();
    let id = pattern_id(&p);
    let a = audition_project(&p, id);
    assert_eq!(a.clips.len(), 1);
    assert_eq!(a.clips[0].kind, ClipKind::Pattern);
    assert_eq!(a.clips[0].start, 0.0);
    assert_eq!(a.clips[0].length, pattern_beats(&p, id));
    assert_eq!(pattern_beats(&p, id), 4.0, "16 steps");
    // the song is longer and has more clips; the input is not changed
    assert!(p.clips.len() > 1);
    assert_eq!(p.clips.len(), song().clips.len());
    let l = render(&a);
    assert_eq!(l.len(), 4 * 24000, "one pattern at 120 bpm");
    assert!(rms(&l) > 0.01, "the pattern is audible: {}", rms(&l));
}

#[test]
fn the_audition_equals_the_first_pattern_of_the_song_render() {
    let mut only = song();
    only.clips.retain(|c| c.kind == ClipKind::Pattern);
    let full = render(&only);
    let a = render(&audition_project(&song(), pattern_id(&song())));
    assert_eq!(a.len(), 96000);
    let d = a
        .iter()
        .zip(&full)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0f32, f32::max);
    assert!(d < 1e-5, "same sound as the pattern in the song: {d}");
}

#[test]
fn a_muted_pattern_track_and_other_tracks_solo_do_not_silence_the_audition() {
    let mut p = song();
    let id = pattern_id(&p);
    for t in &mut p.tracks {
        if t.kind == TrackKind::Pattern {
            t.mute = true;
        }
    }
    let song_only = {
        let mut q = p.clone();
        q.clips.retain(|c| c.kind == ClipKind::Pattern);
        rms(&render(&q))
    };
    assert!(
        song_only < 1e-9,
        "the song is silent on a muted pattern track"
    );
    assert!(rms(&render(&audition_project(&p, id))) > 0.01);
    let mut q = song();
    q.tracks[1].solo = true;
    assert!(rms(&render(&audition_project(&q, pattern_id(&q)))) > 0.01);
}

#[test]
fn rack_channel_mute_still_applies_and_a_missing_pattern_is_silent() {
    let p = song();
    let id = pattern_id(&p);
    let mut st = yamaar_app::project_view::studio_from_project(&p);
    st.rack.channels.iter_mut().for_each(|c| c.mute = true);
    let mut q = p.clone();
    assert!(yamaar_app::project_view::apply_ui_to_project(&st, &mut q));
    assert!(rms(&render(&audition_project(&q, id))) < 1e-9);
    let none = audition_project(&p, 9999);
    assert!(none.clips.is_empty());
    assert_eq!(pattern_beats(&p, 9999), 4.0);
}

#[test]
fn a_project_without_a_pattern_track_gets_a_temporary_one_for_the_audition_only() {
    let mut p = song();
    let id = pattern_id(&p);
    p.tracks.retain(|t| t.kind != TrackKind::Pattern);
    p.clips.retain(|c| c.kind != ClipKind::Pattern);
    let before = p.tracks.len();
    let a = audition_project(&p, id);
    assert_eq!(a.tracks.len(), before + 1);
    assert_eq!(p.tracks.len(), before);
    assert!(rms(&render(&a)) > 0.01);
}
