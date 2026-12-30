//! The metronome and the count-in settings: the click is mixed in live playback only (after the master, not while only
//! the live input is rendered, never in an export), and the settings are saved with the project like the original does.
mod common;
use common::*;
use yamaar_engine::metronome::{metronome_sample, METRONOME_LEVEL};
use yamaar_engine::{render_project, MemorySources, RenderSettings, Renderer};

const N: usize = 1024;

fn project(metronome: bool) -> (yamaar_model::Project, MemorySources) {
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 1.0);
    p.settings.metronome_on = metronome;
    p.settings.bpm = 120.0;
    let src = sine(220.0, 0.25, 4800, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(src.clone(), src));
    (p, srcs)
}

fn renderer(p: &yamaar_model::Project, srcs: &MemorySources) -> Renderer<'static> {
    let mut r = Renderer::new_shared(
        p,
        srcs,
        &RenderSettings {
            sample_rate: FS,
            tail_seconds: 1.0,
            ..Default::default()
        },
    );
    r.enable_metronome(p);
    r
}

#[test]
fn the_click_is_added_to_the_master_output_while_playing() {
    let (p, srcs) = project(true);
    let (mut with, mut without) = (renderer(&p, &srcs), {
        let (q, _) = project(false);
        renderer(&q, &srcs)
    });
    let (mut a, mut b, mut c, mut d) = (vec![0.0; N], vec![0.0; N], vec![0.0; N], vec![0.0; N]);
    with.render_chunk(0, N, &mut a, &mut b);
    without.render_chunk(0, N, &mut c, &mut d);
    for k in 0..N {
        let click = metronome_sample(k as i64, FS as f64 * 60.0 / 120.0, 4, FS as f64);
        assert!((a[k] - c[k] - click).abs() < 1e-6, "left at {k}");
        assert!((b[k] - d[k] - click).abs() < 1e-6, "right at {k}");
    }
    assert!(
        a.iter().zip(&c).any(|(x, y)| (x - y).abs() > 0.01),
        "a click was heard"
    );
    assert!(a
        .iter()
        .zip(&c)
        .all(|(x, y)| (x - y).abs() <= METRONOME_LEVEL + 1e-6));
}

#[test]
fn no_click_while_only_the_live_input_is_rendered() {
    let (p, srcs) = project(true);
    let mut r = renderer(&p, &srcs);
    let (mut l, mut rr) = (vec![1.0; N], vec![1.0; N]);
    r.render_live(0, N, &[], false, &mut l, &mut rr);
    assert!(l.iter().chain(&rr).all(|x| *x == 0.0));
}

#[test]
fn an_export_never_has_the_click() {
    let (p, srcs) = project(true);
    let (q, _) = project(false);
    let s = RenderSettings {
        sample_rate: FS,
        ..Default::default()
    };
    assert_eq!(
        render_project(&p, &srcs, &s).audio.channels,
        render_project(&q, &srcs, &s).audio.channels
    );
}

#[test]
fn metronome_and_count_in_bars_are_saved_and_clamped() {
    let (mut p, _) = project(true);
    p.settings.count_in_bars = 2;
    let back = yamaar_project::read_project_str(&yamaar_project::write_project_string(&p)).unwrap();
    assert!(back.settings.metronome_on);
    assert_eq!(back.settings.count_in_bars, 2);
    // an older file has neither field: no metronome, one bar of count-in (the original's defaults)
    let text = yamaar_project::write_project_string(&p)
        .replace("metronomeOn", "xMetronomeOn")
        .replace("countInBars", "xCountInBars");
    let old = yamaar_project::read_project_str(&text).unwrap();
    assert!(!old.settings.metronome_on);
    assert_eq!(old.settings.count_in_bars, 1);
    // 7 bars in a file is out of range: clamped to 2
    let wild =
        yamaar_project::write_project_string(&p).replace("\"countInBars\":2", "\"countInBars\":7");
    let l = yamaar_project::read_project_str(&wild).unwrap();
    assert_eq!(l.settings.count_in_bars, 2);
}

#[test]
fn while_recording_the_transport_runs_past_the_end_of_the_project_and_otherwise_stops() {
    use yamaar_audio_io::{transport::Command, AudioCallback, LiveEngine, TransportState};
    // an empty project is only its tail long (2 s here): without free run the transport stops at the end
    for free_run in [false, true] {
        let (p, srcs) = project(false);
        let mut p = p;
        p.clips.clear();
        let r = Renderer::new_shared(
            &p,
            &srcs,
            &RenderSettings {
                sample_rate: FS,
                tail_seconds: 0.5,
                ..Default::default()
            },
        );
        let (mut eng, ctl) = LiveEngine::new(Some(r), FS);
        if free_run {
            ctl.transport.send(Command::FreeRun(true));
        }
        ctl.transport.play();
        let mut out = vec![0.0f32; 1024];
        for _ in 0..(FS as usize / 512) * 2 {
            eng.process(&mut out, 2); // 2 s: well past the 0.5 s end
        }
        let state = ctl.transport.state();
        assert_eq!(
            state == TransportState::Playing,
            free_run,
            "free_run={free_run}: {state:?}"
        );
        if free_run {
            assert!(
                ctl.transport.audible_position() > FS as i64,
                "it ran on past the end"
            );
        }
    }
}
