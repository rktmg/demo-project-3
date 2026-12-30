//! Round 2 verification: how Track Mute / Solo and Beat Lab lane Mute / Solo interact with Unassigned clips (a clip with no
//! Studio track, `track_id = -1`) and with clips that keep an explicit Studio track, in the real offline renderer.
mod common;
use common::*;
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_model::lanes;
use yamaar_model::{Clip, Project, Track, TrackKind};

const FRAMES: usize = 4800;

fn render_rms(p: &Project) -> f64 {
    let mut s = MemorySources::new();
    let a = sine(440.0, 0.1, FRAMES, FS);
    s.insert("a", stereo(a.clone(), a));
    let r = render_project(
        p,
        &s,
        &RenderSettings {
            sample_rate: FS,
            tail_seconds: 0.0,
            ..Default::default()
        },
    );
    let v = &r.audio.channels[0];
    (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}

/// RMS of the first `FRAMES` frames of the offline render (the span the live test renders).
fn offline_head_rms(p: &Project) -> f64 {
    let mut s = MemorySources::new();
    let a = sine(440.0, 0.1, FRAMES, FS);
    s.insert("a", stereo(a.clone(), a));
    let r = render_project(
        p,
        &s,
        &RenderSettings {
            sample_rate: FS,
            tail_seconds: 0.0,
            ..Default::default()
        },
    );
    let v = &r.audio.channels[0][..FRAMES];
    (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / FRAMES as f64).sqrt()
}

/// Master, an Audio track "Other" (id 1, plays nothing by itself), an Unassigned clip (id 10) on lane 3 and a clip on
/// track 2 (id 11) on lane 5.
fn project() -> Project {
    let mut p = base_project();
    p.tracks.insert(0, Track::new(1, "Other", TrackKind::Audio));
    p.tracks.insert(1, Track::new(2, "Owned", TrackKind::Audio));
    let mut un = Clip::new_audio(10, -1, "a", 0.0, 1.0);
    un.beat_lab_lane = 3;
    p.clips.push(un);
    p
}

fn with_owned(mut p: Project) -> Project {
    let mut c = Clip::new_audio(11, 2, "a", 0.0, 1.0);
    c.beat_lab_lane = 5;
    p.clips.push(c);
    p
}

#[test]
fn another_tracks_mute_never_changes_an_unassigned_clip_and_only_the_master_mute_reaches_it() {
    let base = project();
    let open = render_rms(&base);
    assert!(open > 1e-3, "an Unassigned clip is audible: {open}");
    let mut muted = base.clone();
    muted.tracks[0].mute = true;
    assert!(
        (render_rms(&muted) - open).abs() < open * 1e-6,
        "muting another track does not silence it"
    );
    // the Master's own mute is the only Studio mute that reaches it
    let mut m = base.clone();
    let last = m.tracks.len() - 1;
    m.tracks[last].mute = true;
    assert!(render_rms(&m) < 1e-9, "the Master mute silences everything");
}

#[test]
fn a_studio_track_solo_isolates_that_track_and_so_hides_an_unassigned_clip_until_it_is_released() {
    // Recorded behaviour of the shipped renderer (documented in docs/BEAT_LAB_LANES.md, "Mute and Solo"): a Solo on a
    // Studio track is ordinary solo isolation, so content that no track carries is not heard while it is on.
    let mut p = with_owned(project());
    let both = render_rms(&p);
    p.tracks[1].solo = true; // solo the owned track
    let soloed = render_rms(&p);
    let mut only_owned = with_owned(base_project());
    only_owned
        .tracks
        .insert(0, Track::new(2, "Owned", TrackKind::Audio));
    only_owned.clips.retain(|c| c.id == 11);
    let owned_alone = render_rms(&only_owned);
    assert!(both > owned_alone * 1.2, "both clips are louder than one");
    assert!(
        (soloed - owned_alone).abs() < owned_alone * 1e-6,
        "a Studio track Solo isolates that track: the Unassigned clip (no track) is not heard (soloed={soloed}, \
         owned alone={owned_alone})"
    );
    // taking the Solo off brings it back
    p.tracks[1].solo = false;
    assert!((render_rms(&p) - both).abs() < both * 1e-6);
}

#[test]
fn lane_mute_and_solo_apply_to_unassigned_and_owned_clips_alike() {
    let p0 = with_owned(project());
    let both = render_rms(&p0);
    // lane 3 (the Unassigned clip) muted: only the owned clip is left
    let mut p = p0.clone();
    lanes::edit_header(&mut p, 3, |h| h.mute = true);
    let owned_only = render_rms(&p);
    assert!(
        owned_only > 1e-3 && owned_only < both * 0.9,
        "the Unassigned clip went silent"
    );
    // lane 5 (the owned clip) muted instead: the Unassigned clip is left, and it is the same level
    let mut q = p0.clone();
    lanes::edit_header(&mut q, 5, |h| h.mute = true);
    assert!((render_rms(&q) - owned_only).abs() < owned_only * 1e-6);
    // Solo on lane 5 silences the Unassigned clip on lane 3
    let mut s = p0.clone();
    lanes::edit_header(&mut s, 5, |h| h.solo = true);
    assert!((render_rms(&s) - owned_only).abs() < owned_only * 1e-6);
    // a lane's own Solo wins over its own Mute
    lanes::edit_header(&mut s, 5, |h| h.mute = true);
    assert!((render_rms(&s) - owned_only).abs() < owned_only * 1e-6);
    // both muted: silence
    let mut z = p0.clone();
    lanes::edit_header(&mut z, 3, |h| h.mute = true);
    lanes::edit_header(&mut z, 5, |h| h.mute = true);
    assert!(render_rms(&z) < 1e-9);
}

#[test]
fn an_owned_clip_follows_its_track_mute_and_its_lane_but_the_unassigned_one_has_no_track_to_mute() {
    let mut p = with_owned(project());
    let both = render_rms(&p);
    p.tracks[1].mute = true; // the owned clip's track
    let only_un = render_rms(&p);
    assert!(
        only_un > 1e-3 && only_un < both * 0.9,
        "track mute silenced the owned clip only"
    );
    // lane mute of the muted track's clip changes nothing more
    lanes::edit_header(&mut p, 5, |h| h.mute = true);
    assert!((render_rms(&p) - only_un).abs() < only_un * 1e-6);
}

#[test]
fn routing_an_unassigned_clip_to_an_insert_creates_no_track_and_adding_a_track_creates_no_insert() {
    use yamaar_model::inserts::{assign_clip_insert, set_insert_settings, InsertSettings};
    let mut p = project();
    let tracks: Vec<i64> = p.tracks.iter().map(|t| t.id).collect();
    let before = render_rms(&p);
    // Phase C: an Unassigned clip routes to an Insert that exists nowhere yet, with no Studio track made
    let mut fresh = p.clone();
    assign_clip_insert(&mut fresh, 10, 7).expect("routed to a previously unused Insert");
    assert_eq!(
        fresh.clips.iter().find(|c| c.id == 10).unwrap().track_id,
        -1
    );
    assert_eq!(
        fresh
            .clips
            .iter()
            .find(|c| c.id == 10)
            .unwrap()
            .insert_index,
        7
    );
    assert_eq!(
        fresh.tracks.iter().map(|t| t.id).collect::<Vec<_>>(),
        tracks
    );
    assert!(
        (render_rms(&fresh) - before).abs() < before * 1e-6,
        "a default (unity) Insert keeps the sound"
    );
    // a second Unassigned clip may share the same Insert
    let mut shared = fresh.clone();
    let mut second = Clip::new_audio(12, -1, "a", 0.0, 1.0);
    second.beat_lab_lane = 4;
    shared.clips.push(second);
    assign_clip_insert(&mut shared, 12, 7).expect("shared stand-alone Insert");
    assign_clip_insert(&mut shared, 10, 0).expect("one leaves");
    assert_eq!(
        shared
            .clips
            .iter()
            .find(|c| c.id == 12)
            .unwrap()
            .insert_index,
        7,
        "the other keeps it"
    );
    // out-of-range numbers are still refused
    assert!(assign_clip_insert(&mut p.clone(), 10, yamaar_model::inserts::MAX_INSERT + 1).is_err());
    // it survives a save and a load
    let text = yamaar_project::write_project_string(&fresh);
    let back = yamaar_project::read_project_str(&text).expect("reads back");
    assert_eq!(
        back.clips.iter().find(|c| c.id == 10).unwrap().insert_index,
        7
    );
    assert_eq!(back.clips.iter().find(|c| c.id == 10).unwrap().track_id, -1);
    // an Insert that already exists as a stand-alone channel does take it, with no track made
    set_insert_settings(
        &mut p,
        42,
        InsertSettings {
            volume: 0.5, // a non-default setting, so the Insert exists as a record of its own
            pan: 0.0,
            mute: false,
            solo: false,
        },
    )
    .expect("the stand-alone Insert record was made");
    assign_clip_insert(&mut p, 10, 42).expect("routed to the existing stand-alone Insert");
    let c = p.clips.iter().find(|c| c.id == 10).unwrap();
    assert_eq!(c.track_id, -1, "still Unassigned: no track took it");
    assert_eq!(c.insert_index, 42, "explicitly routed to Insert 42");
    assert_eq!(c.beat_lab_lane, 3, "its lane did not change");
    assert_eq!(
        p.tracks.iter().map(|t| t.id).collect::<Vec<_>>(),
        tracks,
        "no Studio track was made for the Insert"
    );
    let through = render_rms(&p);
    assert!(
        through > 1e-3 && through < before * 0.9,
        "the clip now goes through Insert 42's own fader (quieter, not silent): {through} vs {before}"
    );
    // adding a Studio track afterwards neither takes the Insert nor moves the clip
    p.tracks.insert(0, Track::new(77, "New", TrackKind::Audio));
    let c = p.clips.iter().find(|c| c.id == 10).unwrap();
    assert_eq!((c.track_id, c.insert_index), (-1, 42));
    assert_eq!(
        p.tracks.iter().find(|t| t.id == 77).unwrap().insert_number,
        0
    );
    // routing it back to "no Insert" restores the original sound exactly
    assign_clip_insert(&mut p, 10, 0).expect("unrouted");
    assert!((render_rms(&p) - before).abs() < before * 1e-6);
}

fn live_rms(p: &Project) -> f64 {
    let mut s = MemorySources::new();
    let a = sine(440.0, 0.1, FRAMES, FS);
    s.insert("a", stereo(a.clone(), a));
    let rs = RenderSettings {
        sample_rate: FS,
        tail_seconds: 0.0,
        ..Default::default()
    };
    let mut r = yamaar_engine::Renderer::new_shared(p, &s, &rs);
    let (mut sum, mut n) = (0.0f64, 0usize);
    let mut pos = 0i64;
    while (pos as usize) < FRAMES {
        let k = 480.min(FRAMES - pos as usize);
        let (mut l, mut rr) = (vec![0.0f32; k], vec![0.0f32; k]);
        r.render_live(pos, k, &[], true, &mut l, &mut rr);
        sum += l.iter().map(|x| (*x as f64).powi(2)).sum::<f64>();
        n += k;
        pos += k as i64;
    }
    (sum / n.max(1) as f64).sqrt()
}

#[test]
fn live_and_offline_apply_the_same_solo_and_mute_rules_to_unassigned_and_owned_clips() {
    // every combination of: Studio track Solo on the owned track / on the other track, lane Mute / Solo on either lane
    for solo in [None, Some(0usize), Some(1usize)] {
        for lane_mute in [None, Some(3i64), Some(5i64)] {
            for lane_solo in [None, Some(3i64), Some(5i64)] {
                let mut p = with_owned(project());
                if let Some(t) = solo {
                    p.tracks[t].solo = true;
                }
                if let Some(l) = lane_mute {
                    lanes::edit_header(&mut p, l, |h| h.mute = true);
                }
                if let Some(l) = lane_solo {
                    lanes::edit_header(&mut p, l, |h| h.solo = true);
                }
                let (off, live) = (offline_head_rms(&p), live_rms(&p));
                assert!(
                    (off - live).abs() <= off.max(live) * 1e-4 + 1e-9,
                    "live {live} != offline {off} for solo={solo:?} lane_mute={lane_mute:?} lane_solo={lane_solo:?}"
                );
            }
        }
    }
}
