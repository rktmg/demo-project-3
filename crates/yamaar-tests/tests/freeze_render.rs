//! Freeze / Bounce in place (original: Phase 10): the isolated render of a track and the playback of a frozen track.
//! Engine level, real renderer, real DSP, in-memory sources. The host side (worker thread, undo, UI) is tested in
//! `yamaar-gui-tests/tests/freeze_shell.rs`.
mod common;
use common::*;
use yamaar_engine::track_render::isolated_project;
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_model::{Asset, Clip, ClipKind, EffectKind, Project, Track, TrackKind};

fn settings(start: f64, end: Option<f64>, tail: f64) -> RenderSettings {
    RenderSettings {
        sample_rate: FS,
        start_beat: start,
        end_beat: end,
        tail_seconds: tail,
        live_channel: None,
    }
}

fn asset(id: &str) -> Asset {
    Asset {
        id: id.into(),
        storage: "absolute".into(),
        path: format!("/{id}.wav"),
        relative_path: String::new(),
        sample_rate: FS as f64,
        duration_seconds: 2.0,
        channels: 2,
        raw: yamaar_core::Obj::new(),
    }
}

/// Two audio tracks; track 1 has EQ + reverb, a fader, a pan; the master is at 0.9.
fn project() -> (Project, MemorySources) {
    let a = sine(220.0, 0.4, 96000, FS);
    let b = sine(330.0, 0.3, 96000, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(a.clone(), a));
    srcs.insert("b", stereo(b.clone(), b));
    let mut p = base_project();
    p.assets.push(asset("a"));
    p.assets.push(asset("b"));
    add_audio_track(&mut p, 1, "a", 4.0);
    add_audio_track(&mut p, 2, "b", 4.0);
    p.tracks[1].effects.push(eq_effect(7, |_| {}));
    p.tracks[1]
        .effects
        .push(effect(8, EffectKind::Reverb, "reverb"));
    p.tracks[1].volume = 0.7;
    p.tracks[1].pan = -0.3;
    p.tracks[0].volume = 0.9; // the master
    (p, srcs)
}

fn energy(v: &[f32]) -> f64 {
    v.iter().map(|x| (*x as f64) * (*x as f64)).sum()
}

#[test]
fn the_isolated_render_is_the_track_alone_before_its_fader_with_the_tail() {
    let (p, srcs) = project();
    let (iso, s, e) = isolated_project(&p, 1).unwrap();
    assert_eq!((s, e), (0.0, 4.0));
    let alone = render_project(&iso, &srcs, &settings(s, Some(e), 2.0));
    // the same track with its fader at unity, alone, in a master at unity
    let mut q = p.clone();
    q.tracks.retain(|t| t.id != 2);
    q.clips.retain(|c| c.track_id != 2);
    q.tracks[1].volume = 1.0;
    q.tracks[1].pan = 0.0;
    q.tracks[0].volume = 1.0;
    let by_hand = render_project(&q, &srcs, &settings(0.0, Some(4.0), 2.0));
    assert_eq!(
        alone.audio.channels[0].len(),
        by_hand.audio.channels[0].len()
    );
    assert!(max_abs_diff(&alone.audio.channels[0], &by_hand.audio.channels[0]) < 1e-6);
    // the reverb tail rings past the last clip: the tail is part of the render
    let n = alone.audio.channels[0].len();
    assert!(n > 96000, "clip frames plus a tail: {n}");
    assert!(
        energy(&alone.audio.channels[0][96100..]) > 1e-6,
        "audible tail"
    );
    // and track 2 is not in it
    let mut only2 = p.clone();
    only2.tracks.retain(|t| t.id != 1);
    only2.clips.retain(|c| c.track_id != 1);
}

#[test]
fn a_frozen_track_sounds_like_the_live_track_and_does_not_apply_its_inserts_twice() {
    let (p, srcs) = project();
    let want = render_project(&p, &srcs, &settings(0.0, Some(4.0), 2.0));

    // freeze track 1 the way the host does: render it alone, keep its clips inside the track, play the rendered clip
    let (iso, s, e) = isolated_project(&p, 1).unwrap();
    let r = render_project(&iso, &srcs, &settings(s, Some(e), 2.0));
    let frames = r.audio.channels[0].len();
    let mut srcs2 = MemorySources::new();
    srcs2.insert("b", srcs_get(&srcs, "b"));
    srcs2.insert("frozen-1", r.audio.clone());
    let mut f = p.clone();
    f.assets.push(asset("frozen-1"));
    let own: Vec<Clip> = f
        .clips
        .iter()
        .filter(|c| c.track_id == 1)
        .cloned()
        .collect();
    f.clips.retain(|c| c.track_id != 1);
    let len_beats = frames as f64 / FS as f64 * 120.0 / 60.0;
    f.clips
        .push(Clip::new_audio(99, 1, "frozen-1", s, len_beats));
    let t = f.tracks.iter_mut().find(|t| t.id == 1).unwrap();
    t.set_freeze(99, &own);
    let got = render_project(&f, &srcs2, &settings(0.0, Some(4.0), 2.0));

    assert_eq!(got.audio.channels[0].len(), want.audio.channels[0].len());
    for ch in 0..2 {
        let d = max_abs_diff(&got.audio.channels[ch], &want.audio.channels[ch]);
        assert!(d < 2e-5, "channel {ch}: frozen differs from live by {d}");
    }
    // the inserts are still in the project (Unfreeze brings them back) but were NOT run over the rendered audio:
    // running them again would change the signal
    assert_eq!(f.tracks[1].effects.len(), 2);
    let mut twice = f.clone();
    twice.tracks[1].clear_freeze(); // not frozen any more: the same clip now passes through EQ + reverb again
    let again = render_project(&twice, &srcs2, &settings(0.0, Some(4.0), 2.0));
    assert!(max_abs_diff(&again.audio.channels[0], &got.audio.channels[0]) > 1e-3);
}

fn srcs_get(s: &MemorySources, id: &str) -> yamaar_media::AudioBuffer {
    use yamaar_engine::SourceProvider;
    s.audio(id).unwrap().clone()
}

#[test]
fn the_rendered_clip_of_a_frozen_midi_track_plays_and_its_own_notes_do_not() {
    let a = sine(440.0, 0.5, 48000, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("r", stereo(a.clone(), a));
    let mut p = base_project();
    p.assets.push(asset("r"));
    p.tracks.push(Track::new(5, "Keys", TrackKind::Midi));
    p.clips.push(Clip::new_audio(40, 5, "r", 0.0, 2.0));
    // without the freeze mark an audio clip on a MIDI track is not played
    let silent = render_project(&p, &srcs, &settings(0.0, Some(2.0), 0.0));
    assert!(energy(&silent.audio.channels[0]) < 1e-9);
    let mut own = Clip::new_audio(41, 5, "", 0.0, 2.0);
    own.kind = ClipKind::Midi;
    p.tracks[1].set_freeze(40, &[own]);
    let on = render_project(&p, &srcs, &settings(0.0, Some(2.0), 0.0));
    assert!(
        energy(&on.audio.channels[0]) > 1.0,
        "the frozen audio plays"
    );
}
