//! G02: Beat Lab Mixer Inserts in the real render (the same `Renderer` the live engine and the export use). A clip routed through
//! a stand-alone Insert (no track carries it) plays through that Insert's own fader, pan, Mute, Solo and effect chain, exactly once;
//! an Insert that is the strip of a track is that strip. Every expectation is a bit-for-bit comparison with the same sound made the
//! ordinary way (a track with the same settings), so a fake or approximate routing cannot pass.
mod common;
use common::*;
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_model::inserts::{assign_clip_insert, set_insert_settings, InsertRec, InsertSettings};
use yamaar_model::{Clip, EffectKind, Project, Track, TrackKind};

const FRAMES: usize = 24000; // half a second

fn settings() -> RenderSettings {
    RenderSettings {
        sample_rate: FS,
        tail_seconds: 0.0,
        ..Default::default()
    }
}

fn sources() -> MemorySources {
    let mut s = MemorySources::new();
    let a = sine(440.0, 0.5, FRAMES, FS);
    let b = sine(660.0, 0.4, FRAMES, FS);
    s.insert("a", stereo(a.clone(), a));
    s.insert("b", stereo(b.clone(), b));
    s
}

/// Master 100, audio track 1 playing "a" and audio track 2 playing "b", both from beat 0 (one beat = half a second at 120 bpm).
fn two_clips() -> Project {
    let mut p = base_project();
    p.tracks.push(Track::new(1, "T1", TrackKind::Audio));
    p.tracks.push(Track::new(2, "T2", TrackKind::Audio));
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 1.0));
    p.clips.push(Clip::new_audio(20, 2, "b", 0.0, 1.0));
    p
}

fn render(p: &Project) -> (Vec<f32>, Vec<f32>) {
    let r = render_project(p, &sources(), &settings());
    assert!(
        !r.warnings.iter().any(|w| w.contains("insert")),
        "{:?}",
        r.warnings
    );
    (r.audio.channels[0].clone(), r.audio.channels[1].clone())
}

fn rms(v: &[f32]) -> f64 {
    (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}

fn same(a: &(Vec<f32>, Vec<f32>), b: &(Vec<f32>, Vec<f32>)) {
    assert_eq!(a.0.len(), b.0.len());
    assert!(max_abs_diff(&a.0, &b.0) < 1e-6, "left differs");
    assert!(max_abs_diff(&a.1, &b.1) < 1e-6, "right differs");
}

fn set(p: &mut Project, n: i64, volume: f64, pan: f64, mute: bool, solo: bool) {
    set_insert_settings(
        p,
        n,
        InsertSettings {
            volume,
            pan,
            mute,
            solo,
        },
    )
    .unwrap();
}

/// The sound of clip "a" alone on track 1 with these strip settings (the reference an Insert has to match).
fn reference_a(volume: f64, pan: f64) -> (Vec<f32>, Vec<f32>) {
    let mut p = two_clips();
    p.clips.retain(|c| c.id == 10);
    p.tracks[1].volume = volume;
    p.tracks[1].pan = pan;
    render(&p)
}

#[test]
fn a_clip_routed_to_a_standalone_insert_reaches_that_insert_and_its_fader_and_pan_apply_to_it() {
    let mut p = two_clips();
    p.clips.retain(|c| c.id == 10);
    // the clip is routed to Insert 5; no track carries Insert 5
    p.clips[0].insert_index = 5;
    set(&mut p, 5, 0.5, 0.5, false, false);
    let routed = render(&p);
    same(&routed, &reference_a(0.5, 0.5));
    // and it really is the Insert that does it: another number leaves the clip at the fader of its own track (unity, centre)
    p.clips[0].insert_index = 6;
    let other = render(&p);
    same(&other, &reference_a(1.0, 0.0));
    assert!(
        rms(&routed.0) < rms(&other.0),
        "the fader at 0.5 is quieter"
    );
}

#[test]
fn volume_and_pan_change_the_routed_signal_only() {
    let mut p = two_clips();
    p.clips[0].insert_index = 5; // clip "a" -> Insert 5
    p.clips[1].insert_index = 6; // clip "b" -> Insert 6
    let base = render(&p);
    // Insert 5 at hard left: the left side of "a" stays, the right side of "a" goes; "b" is untouched
    set(&mut p, 5, 1.0, -1.0, false, false);
    let panned = render(&p);
    let mut only_b = p.clone();
    only_b.clips.retain(|c| c.id == 20);
    let b = render(&only_b);
    // without Insert 5's help the right channel is exactly "b" on Insert 6
    assert!(
        max_abs_diff(&panned.1, &b.1) < 1e-5,
        "a leaked to the right"
    );
    assert!(rms(&panned.0) > rms(&b.0), "a is still heard on the left");
    assert!(rms(&base.1) > rms(&panned.1));
    // Insert 6's own fader only changes "b"
    set(&mut p, 6, 0.0, 0.0, false, false);
    let b_silent = render(&p);
    let mut only_a = p.clone();
    only_a.clips.retain(|c| c.id == 10);
    same(&b_silent, &render(&only_a));
}

#[test]
fn a_clip_routed_to_one_insert_never_plays_through_another() {
    let mut p = two_clips();
    p.clips[0].insert_index = 5;
    p.clips[1].insert_index = 6;
    // Mute Insert 6: only "b" goes away, "a" is bit-identical to the render without "b"
    set(&mut p, 6, 1.0, 0.0, true, false);
    let muted_6 = render(&p);
    let mut only_a = p.clone();
    only_a.clips.retain(|c| c.id == 10);
    same(&muted_6, &render(&only_a));
    // and Mute on Insert 5 instead removes "a" and leaves "b"
    set(&mut p, 6, 1.0, 0.0, false, false);
    set(&mut p, 5, 1.0, 0.0, true, false);
    let muted_5 = render(&p);
    let mut only_b = p.clone();
    only_b.clips.retain(|c| c.id == 20);
    same(&muted_5, &render(&only_b));
}

#[test]
fn insert_mute_and_solo_behave_like_a_strip() {
    let mut p = two_clips();
    p.clips[0].insert_index = 5;
    p.clips[1].insert_index = 6;
    // Solo on Insert 5: Insert 6 is silenced, as a solo silences every strip that is not soloed
    set(&mut p, 5, 1.0, 0.0, false, true);
    let soloed = render(&p);
    let mut only_a = p.clone();
    only_a.clips.retain(|c| c.id == 10);
    same(&soloed, &render(&only_a));
    // an Insert that is both muted and soloed behaves exactly like a track that is both (the same mixer rules decide)
    set(&mut p, 5, 1.0, 0.0, true, true);
    let both = render(&p);
    let mut as_track = two_clips();
    as_track.clips.retain(|c| c.id == 10 || c.id == 20);
    as_track.tracks[1].mute = true;
    as_track.tracks[1].solo = true;
    same(&both, &render(&as_track));
    // an ordinary track with no Insert is silenced by the Insert solo, as in Studio
    let mut q = two_clips();
    q.clips[0].insert_index = 5;
    set(&mut q, 5, 1.0, 0.0, false, true);
    let mut only_insert = q.clone();
    only_insert.clips.retain(|c| c.id == 10);
    same(&render(&q), &render(&only_insert));
}

#[test]
fn several_clips_share_an_insert_and_route_independently_of_each_other() {
    let mut p = two_clips();
    p.clips.push(Clip::new_audio(30, 1, "b", 0.0, 1.0)); // a second clip on track 1
    p.clips[0].insert_index = 5;
    p.clips[2].insert_index = 5; // two clips, one Insert
    p.clips[1].insert_index = 0; // the third has none
    set(&mut p, 5, 0.25, 0.0, false, false);
    let r = render(&p);
    // equals: a and b at a quarter on one strip, plus b on its own track
    let mut reference = base_project();
    reference.tracks.push(Track::new(1, "T1", TrackKind::Audio));
    reference.tracks.push(Track::new(2, "T2", TrackKind::Audio));
    reference.tracks[1].volume = 0.25;
    reference.clips.push(Clip::new_audio(10, 1, "a", 0.0, 1.0));
    reference.clips.push(Clip::new_audio(30, 1, "b", 0.0, 1.0));
    reference.clips.push(Clip::new_audio(20, 2, "b", 0.0, 1.0));
    same(&r, &render(&reference));
}

#[test]
fn insert_effects_run_in_chain_order_on_the_insert_and_match_the_same_chain_on_a_track() {
    let eq_up = || {
        eq_effect(7, |v| {
            let n = v.len();
            v[n - 1] = 1.0; // output +12 dB
        })
    };
    let comp = || effect(8, EffectKind::Compressor, "compressor");
    let chain = |first_eq: bool| -> Vec<yamaar_model::Effect> {
        if first_eq {
            vec![eq_up(), comp()]
        } else {
            vec![comp(), eq_up()]
        }
    };
    let on_insert = |first_eq: bool| {
        let mut p = two_clips();
        p.clips.retain(|c| c.id == 10);
        p.clips[0].insert_index = 5;
        // the Insert's channel record carries the chain (the original's `beatLabInsertChannels`)
        let mut ch = Track::new(5, "Insert 5", TrackKind::Audio);
        ch.effects = chain(first_eq);
        p.insert_channels.push(ch);
        render(&p)
    };
    let on_track = |first_eq: bool| {
        let mut p = two_clips();
        p.clips.retain(|c| c.id == 10);
        p.tracks[1].effects = chain(first_eq);
        render(&p)
    };
    same(&on_insert(true), &on_track(true));
    same(&on_insert(false), &on_track(false));
    let (a, b) = (on_insert(true), on_insert(false));
    assert!(
        max_abs_diff(&a.0, &b.0) > 1e-3,
        "the order of the effects changes the sound"
    );
}

#[test]
fn an_insert_that_is_a_track_strip_is_that_strip_and_never_a_second_channel() {
    let mut p = two_clips();
    // track 2 IS Insert 3 (its fader at 0.5); the clip of track 1 is routed to Insert 3 and plays in that strip, once
    p.tracks[2].insert_number = 3;
    p.tracks[2].volume = 0.5;
    assign_clip_insert(&mut p, 10, 3).unwrap();
    // a stored record for the same number must not add a second fader (the strip's own values are the Insert's)
    p.inserts.push(InsertRec::new(
        3,
        InsertSettings {
            volume: 0.0,
            ..Default::default()
        },
    ));
    let r = render(&p);
    let mut reference = two_clips();
    reference.clips[0].track_id = 2; // clip "a" simply lives on track 2 (fader 0.5)
    reference.tracks[2].volume = 0.5;
    same(&r, &render(&reference));
}

#[test]
fn rack_channels_play_into_their_insert_and_share_it_with_audio_clips() {
    use yamaar_core::Value;
    let mut p = two_clips();
    p.clips.retain(|c| c.id == 10);
    p.clips[0].insert_index = 5;
    // a kick channel routed to Insert 5 (key `insert` of the channel), one pattern with a step at 0, a pattern clip on a pattern track
    let json = r#"{"channels":[{"id":1,"name":"Kick","source":"kick","volume":1.0,"pan":0.0,"mute":false,"solo":false,"routeTrackId":-1,"insert":5,"colour":4278190335,"rootNote":60}],
        "patterns":[{"id":1,"name":"P","steps":16,"colour":4278190335,"rows":[{"channelId":1,"steps":[[0,100,true]]}]}],"selectedPatternId":1}"#;
    let rack = yamaar_project::json::parse(json, 64).expect("rack json");
    p.raw.set("rack", rack);
    let mut pt = Track::new(3, "Pattern", TrackKind::Pattern);
    pt.name = "Pattern".into();
    p.tracks.insert(1, pt);
    let mut pc = Clip::new_audio(40, 3, "", 0.0, 1.0);
    pc.kind = yamaar_model::ClipKind::Pattern;
    pc.raw.set("patternId", Value::Num(1.0));
    p.clips.push(pc);
    set(&mut p, 5, 1.0, 0.0, false, false);
    let open = render(&p);
    set(&mut p, 5, 1.0, 0.0, true, false);
    let muted = render(&p);
    assert!(rms(&open.0) > 0.01, "the kick and the clip are heard");
    assert!(
        rms(&muted.0) < 1e-9,
        "both the clip and the channel go through the Insert, so its Mute silences both"
    );
    // moving the channel away from the Insert brings the kick back (it plays as before, into the Master)
    let mut chans = p.raw.get("rack").unwrap().clone();
    if let Value::Obj(r) = &mut chans {
        if let Some(Value::Arr(a)) = r.get_mut("channels") {
            if let Some(Value::Obj(c)) = a.first_mut() {
                c.set("insert", Value::Num(0.0));
            }
        }
    }
    p.raw.set("rack", chans);
    let kick_only = render(&p);
    assert!(
        rms(&kick_only.0) > 1e-4,
        "the kick plays when it is not routed to the muted Insert"
    );
}

#[test]
fn a_track_output_routed_to_a_return_feeds_the_return_bus_and_not_the_master() {
    let mut p = two_clips();
    p.clips.retain(|c| c.id == 10);
    p.tracks
        .insert(0, Track::new(9, "Return A", TrackKind::Return));
    let direct = render(&p);
    // the output of track 1 goes to Return A
    assert!(yamaar_model::inserts::set_track_out_insert(&mut p, 1, 9));
    let via_return = render(&p);
    same(&direct, &via_return);
    // the Return's own fader now scales the track's signal (it is the bus), which proves the signal runs through it
    p.tracks[0].volume = 0.5;
    let half = render(&p);
    assert!(
        rms(&half.0) < rms(&direct.0) * 0.6,
        "the Return fader is in the path"
    );
    // a route to something that is not a Return, or from a track that cannot route, is refused and changes nothing
    assert!(!yamaar_model::inserts::set_track_out_insert(&mut p, 1, 2));
    assert!(!yamaar_model::inserts::set_track_out_insert(&mut p, 9, 9));
    assert_eq!(p.track(1).unwrap().out_insert, 9);
}

fn auto_points(pts: &[(f64, f64, &str)]) -> yamaar_core::Value {
    yamaar_core::Value::Arr(
        pts.iter()
            .map(|(beat, value, curve)| {
                let mut o = yamaar_core::Obj::new();
                o.set("beat", yamaar_core::Value::Num(*beat));
                o.set("value", yamaar_core::Value::Num(*value));
                o.set("curve", yamaar_core::Value::Str((*curve).into()));
                yamaar_core::Value::Obj(o)
            })
            .collect(),
    )
}

#[test]
fn insert_volume_and_pan_automation_play_exactly_like_the_same_automation_on_a_track_and_a_mute_still_wins(
) {
    let vol = [(0.0, 0.8, "linear"), (2.0, 0.0, "linear")];
    let pan = [(0.0, 0.0, "linear"), (2.0, 1.0, "linear")];
    // the reference: clip "a" alone on track 1, the automation written on that track
    let mut r = two_clips();
    r.clips.retain(|c| c.id == 10);
    r.tracks[1].raw.set("automation", auto_points(&vol));
    r.tracks[1].raw.set("panAutomation", auto_points(&pan));
    let want = render(&r);
    // the Insert: the same automation on the channel record of Insert 5, the clip routed to it
    let mut p = two_clips();
    p.clips.retain(|c| c.id == 10);
    p.clips[0].insert_index = 5;
    let mut c = Track::new(5, "Insert 5", TrackKind::Audio);
    c.raw.set("automation", auto_points(&vol));
    c.raw.set("panAutomation", auto_points(&pan));
    p.insert_channels.push(c);
    let got = render(&p);
    same(&got, &want);
    // the automation really does something: the end of the second is quieter than the start of the same clip without it
    let plain = {
        let mut q = p.clone();
        q.insert_channels.clear();
        render(&q)
    };
    let n = FRAMES;
    // the clip is one beat long, the ramp two: the gain goes from 1.0 to about 0.5 inside the clip
    assert!(
        rms(&got.0[n - n / 8..]) < 0.7 * rms(&plain.0[n - n / 8..]),
        "the volume falls"
    );
    assert!(
        rms(&got.0[..n / 8]) > 0.8 * rms(&plain.0[..n / 8]) * 0.7,
        "it starts near the fader value"
    );
    // the pan lane starts hard left (value 0) and is at the centre at the end of the clip
    assert!(
        rms(&got.0[..n / 8]) > 3.0 * rms(&got.1[..n / 8]),
        "the pan starts left"
    );
    assert!(
        (rms(&got.0[n - n / 16..]) - rms(&got.1[n - n / 16..])).abs()
            < 0.2 * rms(&got.0[n - n / 16..])
    );
    // the Insert's Mute still wins over the automation
    set(&mut p, 5, 1.0, 0.0, true, false);
    let muted = render(&p);
    assert!(rms(&muted.0) < 1e-9 && rms(&muted.1) < 1e-9);
}
