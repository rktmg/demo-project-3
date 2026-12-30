//! Campaign 9: Studio tracks, sends per track and effects per track have NO fixed limit (they used to stop at 512, 16 and 32).
//! A project is bounded by memory only. These tests cover validation, serialisation, loading, the manager's undo / redo, the
//! engine snapshot and an offline render at sizes well past the old limits. AUTOMATED, Linux.
mod common;
use common::*;
use yamaar_edit::manager::{ProjectCommand as C, ProjectManager};
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_model::ids::TrackId;
use yamaar_model::{EffectKind, Project, Track, TrackKind};

const BASE: i64 = 1000; // track ids BASE+1 ..= BASE+TRACKS (the Master is 100, returns 10000+)
const TRACKS: i64 = 1500; // old limit 512
const SENDS: i64 = 40; // old limit 16
const EFFECTS: usize = 120; // old limit 32

fn id(n: i64) -> TrackId {
    TrackId::new(n)
}

fn big() -> Project {
    let mut p = base_project();
    for r in 0..SENDS {
        p.tracks.push(Track::new(
            10_000 + r,
            &format!("Ret{r}"),
            TrackKind::Return,
        ));
    }
    for t in 1..=TRACKS {
        p.tracks
            .push(Track::new(BASE + t, &format!("T{t}"), TrackKind::Audio));
    }
    p
}

#[test]
fn a_project_past_every_old_limit_validates_saves_loads_and_round_trips() {
    let mut p = big();
    for r in 0..SENDS {
        let tr = p.track_mut(BASE + 1).unwrap();
        tr.sends
            .push(yamaar_model::Send::new(r + 1, 10_000 + r, 0.5, false));
    }
    for _ in 0..EFFECTS {
        yamaar_model::fx::add_effect(&mut p, id(BASE + 1).into(), EffectKind::Delay, vec![0.5])
            .unwrap();
    }
    assert!(p.tracks.len() > 1500);
    assert!(
        yamaar_model::validate::validate(&p).is_empty(),
        "{:?}",
        yamaar_model::validate::validate(&p)
    );
    let text = yamaar_project::write_project_string(&p);
    let back = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(back.tracks.len(), p.tracks.len());
    assert_eq!(back.track(BASE + 1).unwrap().sends.len(), SENDS as usize);
    assert_eq!(back.track(BASE + 1).unwrap().effects.len(), EFFECTS);
    assert_eq!(yamaar_project::write_project_string(&back), text);
}

#[test]
fn the_manager_adds_tracks_sends_and_effects_past_the_old_limits_with_exact_undo_and_redo() {
    let mut m = ProjectManager::new(big());
    let before = m.project().clone();
    for r in 0..SENDS {
        m.apply(C::AddSend {
            channel: id(BASE + 1).into(),
            to: id(10_000 + r),
        })
        .unwrap_or_else(|e| panic!("send {r}: {e:?}"));
    }
    for _ in 0..EFFECTS {
        m.apply(C::AddEffect {
            channel: id(BASE + 1).into(),
            kind: EffectKind::Delay,
            params: vec![0.5],
        })
        .unwrap();
    }
    m.apply(C::AddTrack {
        index: m.project().tracks.len(),
        track: Box::new(Track::new(BASE + TRACKS + 1, "Extra", TrackKind::Audio)),
    })
    .unwrap();
    let after = m.project().clone();
    assert_eq!(after.track(BASE + 1).unwrap().sends.len(), SENDS as usize);
    assert_eq!(after.track(BASE + 1).unwrap().effects.len(), EFFECTS);
    assert!(yamaar_model::validate::validate(&after).is_empty());
    // the engine snapshot carries all of it
    let snap = m.snapshot();
    assert_eq!(
        snap.project().track(BASE + 1).unwrap().effects.len(),
        EFFECTS
    );
    assert_eq!(snap.project().tracks.len(), after.tracks.len());
    // undo every step, then redo every step: exact
    let steps = m.depth();
    assert_eq!(steps, (SENDS as usize) + EFFECTS + 1);
    while m.undo() {}
    assert_eq!(m.project(), &before);
    while m.redo() {}
    assert_eq!(m.project(), &after);
}

#[test]
fn an_offline_render_mixes_every_track_of_a_project_past_the_old_track_limit() {
    let frames = 960;
    let src = vec![0.001f32; frames];
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(src.clone(), src.clone()));
    let mut p = base_project();
    for t in 1..=TRACKS {
        add_audio_track(&mut p, BASE + t, "a", frames as f64 / FS as f64 * 2.0);
    }
    let r = render_project(
        &p,
        &srcs,
        &RenderSettings {
            sample_rate: FS,
            ..Default::default()
        },
    );
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let want = 0.001f32 * TRACKS as f32;
    for i in [0usize, 100, 959] {
        assert!(
            (r.audio.channels[0][i] - want).abs() < 1e-3,
            "all {TRACKS} tracks are in the mix: {} vs {want}",
            r.audio.channels[0][i]
        );
    }
}

#[test]
fn a_render_with_a_long_effect_chain_and_many_sends_runs_every_effect() {
    let frames = 2400;
    let src = sine(440.0, 0.25, frames, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(src.clone(), src.clone()));
    let mut p = base_project();
    for r in 0..SENDS {
        p.tracks
            .push(Track::new(10_000 + r, "R", TrackKind::Return));
    }
    add_audio_track(&mut p, BASE + 1, "a", frames as f64 / FS as f64 * 2.0);
    for r in 0..SENDS {
        p.tracks
            .iter_mut()
            .find(|t| t.id == BASE + 1)
            .unwrap()
            .sends
            .push(yamaar_model::Send::new(r + 1, 10_000 + r, 0.1, false));
    }
    let r = render_project(
        &p,
        &srcs,
        &RenderSettings {
            sample_rate: FS,
            ..Default::default()
        },
    );
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    // 40 returns each carry 0.1 of the source (unity returns): the sum is the dry signal plus 40 * 0.1 of it
    let dry = &src;
    for i in [10usize, 500, 2000] {
        let want = dry[i] * (1.0 + 0.1 * SENDS as f32);
        assert!(
            (r.audio.channels[0][i] - want).abs() < 1e-3,
            "{} vs {want}",
            r.audio.channels[0][i]
        );
    }
    // and a chain of 100 effects renders without a warning
    let mut q = p.clone();
    q.tracks.iter_mut().for_each(|t| t.sends.clear());
    for _ in 0..100 {
        yamaar_model::fx::add_effect(
            &mut q,
            id(BASE + 1).into(),
            EffectKind::Delay,
            yamaar_dsp::params::default_params("delay")
                .unwrap()
                .iter()
                .map(|v| *v as f64)
                .collect::<Vec<f64>>(),
        )
        .ok();
    }
    assert!(q.track(BASE + 1).unwrap().effects.len() >= 100);
    let r2 = render_project(
        &q,
        &srcs,
        &RenderSettings {
            sample_rate: FS,
            ..Default::default()
        },
    );
    assert!(r2.warnings.is_empty(), "{:?}", r2.warnings);
}

#[test]
fn beat_lab_lanes_and_mixer_inserts_have_no_fixed_limit_either() {
    use yamaar_model::lanes::edit_header;
    let mut p = base_project();
    // lanes far beyond the old 4096
    for lane in [1i64, 4096, 4097, 50_000, 1_000_000] {
        edit_header(&mut p, lane, |h| h.name = Some(format!("L{lane}")));
    }
    edit_header(&mut p, 0, |h| h.mute = true); // there is no lane 0
    assert_eq!(p.beat_lab_lanes.len(), 5);
    let back = yamaar_project::read_project_str(&yamaar_project::write_project_string(&p)).unwrap();
    assert_eq!(back.beat_lab_lanes.len(), 5);
    // many Mixer Inserts survive a save / load (the Insert mixer has never had a cap)
    let mut q = base_project();
    for n in 1..=3000i64 {
        let s = yamaar_model::inserts::InsertSettings {
            mute: true,
            ..Default::default()
        };
        yamaar_model::inserts::set_insert_settings(&mut q, n, s).unwrap();
    }
    assert_eq!(q.inserts.len(), 3000);
    let back = yamaar_project::read_project_str(&yamaar_project::write_project_string(&q)).unwrap();
    assert_eq!(back.inserts.len(), 3000);
    assert!(yamaar_model::inserts::insert_settings(&back, 2999).mute);
}

#[test]
fn undo_history_is_bounded_by_memory_not_by_a_step_count() {
    // far more than the old 60 steps are kept under the default (memory-derived) budget ...
    let mut m = ProjectManager::new(big());
    for k in 0..300 {
        m.apply(C::AddEffect {
            channel: id(BASE + 1 + (k % 50)).into(),
            kind: EffectKind::Delay,
            params: vec![0.5],
        })
        .unwrap();
    }
    assert_eq!(m.depth(), 300, "no step-count cap");
    // ... and a small explicit budget drops the OLDEST steps first, always keeping the newest
    let mut small = ProjectManager::with_budget(big(), 1 << 20);
    for k in 0..300 {
        small
            .apply(C::AddEffect {
                channel: id(BASE + 1 + (k % 50)).into(),
                kind: EffectKind::Delay,
                params: vec![0.5],
            })
            .unwrap();
    }
    assert!(
        small.depth() >= 1 && small.depth() < 300,
        "{}",
        small.depth()
    );
    let last = small.project().clone();
    assert!(small.undo());
    assert!(small.redo());
    assert_eq!(small.project(), &last, "the retained steps are exact");
}
