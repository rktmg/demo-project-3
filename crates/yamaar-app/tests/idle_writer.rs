//! The view's writer runs on every frame. When the view changed nothing it must say so and write nothing: not even an equal value, because
//! the first write into a project that shares its memory makes a copy of the clip list (ADR-0029).

use yamaar_app::project_view::{studio_from_project, sync_ui_to_project};
use yamaar_model::fx::AutoTarget;
use yamaar_model::routing::ChannelRef;
use yamaar_model::{Asset, Clip, ClipKind, Note, Project, Track, TrackKind};

/// Every kind of clip, on tracks and without one, with lanes of their own and without, trimmed, edited and routed.
fn project() -> Project {
    let mut p = Project::new("idle", "Idle");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.settings.bpm = 131.0;
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Keys", TrackKind::Midi),
        Track::new(3, "Beats", TrackKind::Pattern),
        Track::new(9, "Master", TrackKind::Master),
    ];
    p.assets = vec![Asset {
        id: "a".into(),
        storage: "external".into(),
        path: "a.wav".into(),
        relative_path: "a.wav".into(),
        sample_rate: 48000.0,
        duration_seconds: 60.0,
        channels: 2,
        ..Default::default()
    }];
    yamaar_model::rack::add_pattern(&mut p).unwrap();
    let kinds = [ClipKind::Audio, ClipKind::Midi, ClipKind::Pattern];
    for i in 0..18i64 {
        let k = (i % 3) as usize;
        let asset = if k == 0 { "a" } else { "" };
        let track = if i >= 12 { -1 } else { 1 + k as i64 };
        let mut c = Clip::new_audio(10 + i, track, asset, i as f64 * 1.3, 3.7);
        c.name = if i == 4 {
            String::new()
        } else {
            format!("c{i}")
        };
        c.kind = kinds[k].clone();
        c.beat_lab_lane = i % 5;
        if track == -1 {
            c.raw.set("keptUnassigned", yamaar_core::Value::Bool(true));
        }
        match k {
            0 => {
                c.source_offset_seconds = 0.37 * i as f64;
                c.insert_index = i / 3;
                if i % 2 == 0 {
                    let mut e = yamaar_core::Obj::new();
                    e.set("gainDb", yamaar_core::Value::Num(-3.0));
                    c.raw.set("audioEdit", yamaar_core::Value::Obj(e));
                }
            }
            1 => {
                c.notes = vec![Note {
                    id: 7,
                    pitch: 61,
                    velocity: 0.33,
                    start: 0.1,
                    length: 0.7,
                    raw: Default::default(),
                }]
                .into();
            }
            _ => {
                c.raw.set("patternId", yamaar_core::Value::Num(1.0));
                if i % 2 == 1 {
                    c.raw.set("patternOffset", yamaar_core::Value::Num(1.5));
                }
            }
        }
        p.clips.push(c);
    }
    let t = AutoTarget::Volume(ChannelRef::TrackStrip(1));
    yamaar_model::autoclip::add(&mut p, t, "Fade", (3.0, 4.0), None, (3, 0)).unwrap();
    p
}

#[test]
fn a_view_that_changed_nothing_writes_nothing() {
    let p = project();
    let mut st = studio_from_project(&p);
    // the first write settles what a rounded view value cannot keep; from then on the view and the project agree
    let mut settled = p.clone();
    sync_ui_to_project(&mut st, &mut settled);
    for _ in 0..3 {
        let mut work = settled.clone();
        assert!(!sync_ui_to_project(&mut st, &mut work));
        assert!(work.shares_with(&settled), "a clip was written");
        assert_eq!(work, settled);
    }
}

#[test]
fn a_change_of_one_clip_copies_that_clip_and_shares_the_notes_of_the_others() {
    let p = project();
    let mut st = studio_from_project(&p);
    let mut settled = p.clone();
    sync_ui_to_project(&mut st, &mut settled);
    let i = st.clips.iter().position(|c| c.id == 11).unwrap();
    st.clips[i].start += 2.0;
    let mut work = settled.clone();
    assert!(sync_ui_to_project(&mut st, &mut work));
    assert!(!work.shares_with(&settled));
    let differ: Vec<i64> = (work.clips.iter().zip(&settled.clips))
        .filter(|(a, b)| a != b)
        .map(|(a, _)| a.id)
        .collect();
    assert_eq!(differ, [11]);
    let same = |(a, b): (&Clip, &Clip)| a.notes.same(&b.notes) && a.raw.same(&b.raw);
    assert!(work.clips.iter().zip(&settled.clips).all(same));
}
