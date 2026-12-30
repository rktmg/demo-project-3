//! CP09d phase I: graph-aware plug-in delay compensation, measured with impulses through the real Latency fixture
//! (64 frames by default, 0..128 by its Delay parameter). Every case must put every impulse back on its own frame.
mod common;
use common::*;
use yamaar_engine::render_project_with;
use yamaar_model::{Project, Send};
use yamaar_plugin_engine::{OfflineState, PluginRegistry};

const AT: usize = 2000;
const LEN: usize = 48000;

fn srcs() -> yamaar_engine::MemorySources {
    sources("i", impulse(AT, 0.25, LEN))
}

fn render(reg: &std::sync::Arc<PluginRegistry>, p: &Project) -> (Vec<f32>, Vec<String>) {
    let off = reg.offline_provider(OfflineState::FromProject);
    let r = render_project_with(p, &srcs(), &settings(0.0), Some(&off));
    (r.audio.channels[0].clone(), r.warnings)
}

fn only_at(l: &[f32], frame: usize, why: &str) {
    let p = peaks(l, 1e-6);
    assert_eq!(
        p,
        vec![frame],
        "{why}: impulses at {p:?}, wanted only {frame}"
    );
}

fn two_beats(p: &mut Project, id: i64) {
    audio_track(p, id, "i", 2.0);
}

#[test]
fn a_single_strip_with_latency_is_aligned() {
    let (reg, _c) = registry("pdc1");
    let mut p = base_project();
    two_beats(&mut p, 1);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &latency_uid()));
    let (l, w) = render(&reg, &p);
    assert!(w.is_empty(), "{w:?}");
    only_at(&l, AT, "serial");
    assert!((l[AT] - 0.25).abs() < 1e-6);
}

#[test]
fn parallel_strips_with_and_without_latency_line_up() {
    let (reg, _c) = registry("pdc2");
    let mut p = base_project();
    two_beats(&mut p, 1);
    two_beats(&mut p, 2);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &latency_uid()));
    let (l, _) = render(&reg, &p);
    only_at(&l, AT, "parallel");
    assert!(
        (l[AT] - 0.5).abs() < 1e-6,
        "both impulses must add at one frame"
    );
}

#[test]
fn a_send_to_a_return_with_latency_lines_up_with_the_dry_path() {
    let (reg, _c) = registry("pdc3");
    let mut p = base_project();
    return_track(&mut p, 50);
    two_beats(&mut p, 1);
    track_mut(&mut p, 1)
        .sends
        .push(Send::new(1, 50, 1.0, false));
    track_mut(&mut p, 50)
        .effects
        .push(new_fx(&reg, 1, &latency_uid()));
    let (l, w) = render(&reg, &p);
    assert!(w.is_empty(), "{w:?}");
    only_at(&l, AT, "send/return");
    assert!(l[AT] > 0.3, "dry + returned signal");
}

#[test]
fn a_pre_fader_send_is_compensated_too() {
    let (reg, _c) = registry("pdc3b");
    let mut p = base_project();
    return_track(&mut p, 50);
    two_beats(&mut p, 1);
    track_mut(&mut p, 1).sends.push(Send::new(1, 50, 1.0, true));
    track_mut(&mut p, 50)
        .effects
        .push(new_fx(&reg, 1, &latency_uid()));
    let (l, _) = render(&reg, &p);
    only_at(&l, AT, "pre-fader send");
}

#[test]
fn folders_and_nested_latency_add_up() {
    let (reg, _c) = registry("pdc4");
    let mut p = base_project();
    p.tracks.push(yamaar_model::Track::new(
        40,
        "F",
        yamaar_model::TrackKind::Folder,
    ));
    track_mut(&mut p, 40)
        .effects
        .push(new_fx(&reg, 9, &latency_uid()));
    two_beats(&mut p, 1);
    two_beats(&mut p, 2);
    track_mut(&mut p, 1).parent_id = 40;
    track_mut(&mut p, 2).parent_id = 40;
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &latency_uid()));
    let (l, w) = render(&reg, &p);
    assert!(w.is_empty(), "{w:?}");
    only_at(&l, AT, "bus with member latency and bus latency");
}

#[test]
fn master_latency_is_compensated_for_every_source() {
    let (reg, _c) = registry("pdc5");
    let mut p = base_project();
    two_beats(&mut p, 1);
    two_beats(&mut p, 2);
    track_mut(&mut p, 100)
        .effects
        .push(new_fx(&reg, 9, &latency_uid()));
    let (l, _) = render(&reg, &p);
    only_at(&l, AT, "master insert");
}

#[test]
fn a_bypassed_latency_plugin_keeps_its_delay_so_nothing_shifts() {
    let (reg, _c) = registry("pdc6");
    let mut p = base_project();
    two_beats(&mut p, 1);
    two_beats(&mut p, 2);
    let mut fx = new_fx(&reg, 1, &latency_uid());
    fx.bypassed = true;
    track_mut(&mut p, 1).effects.push(fx);
    let (l, _) = render(&reg, &p);
    only_at(&l, AT, "bypass");
    assert!((l[AT] - 0.5).abs() < 1e-6);
}

#[test]
fn an_instrument_with_a_latency_insert_starts_its_notes_on_time() {
    let (reg, _c) = registry("pdc7");
    let render_with = |lat: bool| {
        let mut p = base_project();
        midi_track(&mut p, 1, &[(60, 1.0, 1.0)]);
        track_mut(&mut p, 1)
            .effects
            .push(new_fx(&reg, 1, &synth_uid()));
        if lat {
            track_mut(&mut p, 1)
                .effects
                .push(new_fx(&reg, 2, &latency_uid()));
        }
        let off = reg.offline_provider(OfflineState::FromProject);
        render_project_with(
            &p,
            &yamaar_engine::MemorySources::new(),
            &settings(0.0),
            Some(&off),
        )
        .audio
        .channels[0]
            .clone()
    };
    let plain = render_with(false);
    let delayed = render_with(true);
    assert_eq!(
        peaks(&plain, 1e-5)[0],
        peaks(&delayed, 1e-5)[0],
        "the compensated instrument must start where the plain one does"
    );
    for k in 24000..30000 {
        assert!((plain[k] - delayed[k]).abs() < 1e-4, "frame {k}");
    }
}

#[test]
fn a_changed_latency_is_noticed_and_the_rebuilt_renderer_is_realigned() {
    let (reg, _c) = registry("pdc8");
    let mut p = base_project();
    two_beats(&mut p, 1);
    two_beats(&mut p, 2);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &latency_uid()));
    let s = srcs();
    let mut r = reg.live_renderer(&p, &s, &settings(0.0));
    assert_eq!(reg.latency((1, 1)), Some(64));
    // the user moves the Delay parameter to 32 frames; the plug-in announces its new latency
    reg.set_parameter((1, 1), P_DELAY, 32.0 / MAX_DELAY)
        .unwrap();
    let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    r.render_chunk(0, 1024, &mut l, &mut rr); // the audio thread applies it
    let rep = reg.service();
    assert!(
        rep.rebuild_needed,
        "a latency change must ask for a renderer rebuild"
    );
    assert_eq!(reg.latency((1, 1)), Some(32));
    // rebuild (as the application does after service()) and render the whole clip live
    let mut r2 = reg.live_renderer(&p, &s, &settings(0.0));
    let mut out = Vec::new();
    for c in 0..(LEN / 1024) {
        r2.render_chunk(r2.start_frame + (c * 1024) as i64, 1024, &mut l, &mut rr);
        out.extend_from_slice(&l);
    }
    only_at(&out, AT, "after a latency change");
    drop(r);
}

#[test]
fn live_and_offline_agree_sample_for_sample() {
    let (reg, _c) = registry("pdc9");
    let mut p = base_project();
    return_track(&mut p, 50);
    two_beats(&mut p, 1);
    two_beats(&mut p, 2);
    track_mut(&mut p, 1)
        .sends
        .push(Send::new(1, 50, 0.5, false));
    track_mut(&mut p, 50)
        .effects
        .push(new_fx(&reg, 1, &latency_uid()));
    track_mut(&mut p, 2)
        .effects
        .push(new_fx(&reg, 2, &latency_uid()));
    let (off, _) = render(&reg, &p);
    let s = srcs();
    let mut r = reg.live_renderer(&p, &s, &settings(0.0));
    let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    let mut live = Vec::new();
    for c in 0..(LEN / 1024) {
        r.render_chunk((c * 1024) as i64, 1024, &mut l, &mut rr);
        live.extend_from_slice(&l);
    }
    live.extend(std::iter::repeat_n(
        0.0,
        off.len().saturating_sub(live.len()),
    ));
    for k in 0..off.len().min(live.len()) {
        assert!((off[k] - live[k]).abs() < 1e-6, "frame {k}");
    }
}

#[test]
fn the_offline_render_is_extended_by_the_plugin_tail() {
    // the Latency fixture reports a tail of 4800 frames; the render must be that much longer than the same project
    // without it, and the audio inside the old range must be unchanged
    let (reg, _c) = registry("tail1");
    let mut plain = base_project();
    two_beats(&mut plain, 1);
    let (l0, _) = render(&reg, &plain);
    let mut p = plain.clone();
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &latency_uid()));
    let (l1, w) = render(&reg, &p);
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(l1.len(), l0.len() + 4800, "tail frames added");
    only_at(&l1, AT, "tail render keeps the impulse in place");
}

// ---- CP09m: live input, the live keyboard and sidechain keys ----

const IN_AT: usize = 100;

/// Armed, monitored track 1 (a Latency plug-in, 64 frames) with a send to a return that has a Latency plug-in too: the
/// send makes the dry route 64 frames "too short", so the graph holds the main route back by 64.
fn live_input_project(reg: &PluginRegistry) -> Project {
    let mut p = base_project();
    return_track(&mut p, 50);
    p.tracks.push(yamaar_model::Track::new(
        1,
        "A1",
        yamaar_model::TrackKind::Audio,
    ));
    {
        let t = track_mut(&mut p, 1);
        t.armed = true;
        t.monitor_input = true;
        t.input_channel = 0;
        t.sends.push(Send::new(1, 50, 1.0, false));
        t.effects.push(new_fx(reg, 1, &latency_uid()));
    }
    track_mut(&mut p, 50)
        .effects
        .push(new_fx(reg, 1, &latency_uid()));
    p
}

fn live_input_peaks(r: &mut yamaar_engine::Renderer) -> Vec<usize> {
    let mut input = vec![0.0f32; 512];
    input[IN_AT] = 0.25;
    let (mut l, mut rr) = (vec![0.0f32; 512], vec![0.0f32; 512]);
    r.render_live(0, 512, &[&input], false, &mut l, &mut rr);
    peaks(&l, 1e-6)
}

#[test]
fn live_input_is_not_held_back_by_the_compensation_of_other_routes() {
    let (reg, _c) = registry("pdc_live_in");
    let p = live_input_project(&reg);
    let s = yamaar_engine::MemorySources::new();
    // control: the graph itself holds the dry route back by the send's 64 frames (64 + 64) until the live rule is applied
    let c = reg.live_renderer(&p, &s, &settings(0.0));
    // with it, only the strip's own plug-in delays the live signal
    let mut r = reg.live_renderer(&p, &s, &settings(0.0));
    r.enable_monitoring(&p, 1);
    // the dry signal after its own plug-in, then the send's copy through the return's plug-in
    assert_eq!(live_input_peaks(&mut r), vec![IN_AT + 64, IN_AT + 128]);
    assert_eq!(r.live_latency_frames(1), Some(64));
    assert_eq!(c.live_latency_frames(1), Some(128));
    assert_eq!(r.live_latency_frames(99), None);
}

#[test]
fn the_live_keyboards_instrument_is_not_held_back_by_the_compensation_of_other_routes() {
    use yamaar_engine::LiveNote;
    let first_sound = |with_send: bool, live_rule: bool, name: &str| -> usize {
        let (reg, _c) = registry(name);
        let mut p = base_project();
        midi_track(&mut p, 1, &[]);
        track_mut(&mut p, 1).armed = true;
        track_mut(&mut p, 1)
            .effects
            .push(new_fx(&reg, 1, &synth_uid()));
        if with_send {
            return_track(&mut p, 50);
            track_mut(&mut p, 1)
                .sends
                .push(Send::new(1, 50, 1.0, false));
            track_mut(&mut p, 50)
                .effects
                .push(new_fx(&reg, 1, &latency_uid()));
        }
        let mut r = reg.live_renderer(&p, &yamaar_engine::MemorySources::new(), &settings(0.0));
        if live_rule {
            r.enable_monitoring(&p, 0);
        }
        assert!(r.live_event(LiveNote {
            on: true,
            pitch: 69,
            velocity: 1.0
        }));
        let (mut l, mut rr) = (vec![0.0f32; 512], vec![0.0f32; 512]);
        for b in 0..4 {
            r.render_live(0, 512, &[], false, &mut l, &mut rr);
            if let Some(i) = l.iter().position(|x| x.abs() > 1e-4) {
                return b * 512 + i;
            }
        }
        panic!("no sound");
    };
    let alone = first_sound(false, true, "pdc_kb_a");
    let with_send_and_rule = first_sound(true, true, "pdc_kb_b");
    let with_send_no_rule = first_sound(true, false, "pdc_kb_c");
    assert_eq!(
        with_send_and_rule, alone,
        "the send's compensation must not delay the keyboard"
    );
    assert_eq!(
        with_send_no_rule,
        alone + 64,
        "control: without the rule the keyboard waits for the longest route"
    );
}

/// A pad (DC 0.2) on track 1 with a compressor listening to track 2, a muted key (silent, then 0.9 from `KEY_AT`). `shape`
/// puts plug-ins where they change the alignment: `Folder` = the key track sits in a folder with a 64-frame plug-in (its
/// post-insert signal is 64 frames ahead of the pad's); `After` = a 64-frame plug-in follows the compressor (the pad's input
/// is 64 frames ahead of the key's).
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Plain,
    Folder,
    After,
}
const KEY_AT: usize = 9600;

fn key_project(reg: &PluginRegistry, shape: Shape) -> (Project, yamaar_engine::MemorySources) {
    let n = 24000;
    let mut srcs = yamaar_engine::MemorySources::new();
    srcs.insert("pad", stereo(vec![0.2; n], vec![0.2; n]));
    let mut key = vec![0.0f32; n];
    for v in key.iter_mut().skip(KEY_AT) {
        *v = 0.9;
    }
    srcs.insert("key", stereo(key.clone(), key));
    let mut p = base_project();
    audio_track(&mut p, 1, "pad", 1.0);
    audio_track(&mut p, 2, "key", 1.0);
    track_mut(&mut p, 2).mute = true;
    let mut comp = yamaar_model::Effect::new(
        5,
        yamaar_model::EffectKind::Compressor,
        vec![0.85, 1.0, 0.0, 0.3, 0.0, 0.0],
    );
    let mut o = yamaar_core::Obj::new();
    o.set("track", yamaar_core::Value::Num(2.0));
    o.set("enabled", yamaar_core::Value::Bool(true));
    comp.raw.set("sidechain", yamaar_core::Value::Obj(o));
    track_mut(&mut p, 1).effects.push(comp);
    match shape {
        Shape::Plain => {}
        Shape::Folder => {
            p.tracks.push(yamaar_model::Track::new(
                10,
                "F",
                yamaar_model::TrackKind::Folder,
            ));
            track_mut(&mut p, 2).parent_id = 10;
            track_mut(&mut p, 10)
                .effects
                .push(new_fx(reg, 1, &latency_uid()));
        }
        Shape::After => track_mut(&mut p, 1)
            .effects
            .push(new_fx(reg, 2, &latency_uid())),
    }
    (p, srcs)
}

/// The first frame at which the (compressed) pad drops clearly below its level.
fn duck_onset(reg: &std::sync::Arc<PluginRegistry>, shape: Shape) -> usize {
    let (p, srcs) = key_project(reg, shape);
    let off = reg.offline_provider(OfflineState::FromProject);
    let r = render_project_with(&p, &srcs, &settings(0.0), Some(&off));
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let l = &r.audio.channels[0];
    let before = l[KEY_AT - 2000];
    assert!(before > 0.15, "the pad plays before the key: {before}");
    l.iter()
        .enumerate()
        .skip(KEY_AT - 1500)
        .find(|(_, x)| **x < before * 0.9)
        .map(|(i, _)| i)
        .expect("the key ducks the pad")
}

#[test]
fn a_sidechain_key_lines_up_with_the_listeners_input_whatever_plugins_sit_around_it() {
    let (reg, _c) = registry("pdc_key");
    let plain = duck_onset(&reg, Shape::Plain);
    assert!(
        (KEY_AT..KEY_AT + 400).contains(&plain),
        "the pad ducks when the key starts: {plain}"
    );
    assert_eq!(
        duck_onset(&reg, Shape::Folder),
        plain,
        "key further ahead: delayed"
    );
    assert_eq!(
        duck_onset(&reg, Shape::After),
        plain,
        "key behind: its source starts earlier"
    );
}
