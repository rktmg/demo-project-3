use yamaar_app::project_view::{apply_ui_to_project, studio_from_project};
use yamaar_engine::{render_project, MemorySources, RenderSettings};

fn beat_project() -> yamaar_model::Project {
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    p.settings.bpm = 120.0;
    p.clips
        .retain(|c| c.kind == yamaar_model::ClipKind::Pattern); // only the pattern clip (16 beats)
    p
}

fn render(p: &yamaar_model::Project) -> (Vec<f32>, Vec<String>) {
    let r = render_project(
        p,
        &MemorySources::new(),
        &RenderSettings {
            sample_rate: 48000,
            tail_seconds: 0.0,
            ..Default::default()
        },
    );
    (r.audio.channels[0].clone(), r.warnings)
}

fn rms(v: &[f32]) -> f64 {
    (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}

#[test]
fn the_beat_template_is_audible_and_repeats_every_pattern() {
    let p = beat_project();
    let (l, warnings) = render(&p);
    assert!(warnings.iter().all(|w| !w.contains("rack")), "{warnings:?}");
    assert_eq!(l.len(), 16 * 24000, "4 bars at 120 bpm");
    assert!(rms(&l) > 0.01, "{}", rms(&l));
    // the 16-step pattern is 4 beats = 96000 frames; it repeats
    let bar = 96000;
    let (a, b) = (rms(&l[bar..2 * bar]), rms(&l[2 * bar..3 * bar]));
    assert!(
        (a - b).abs() < a * 0.05,
        "the drum bus effects settle: {a} vs {b}"
    );
    // the first kick hits at frame 0 (the attack ramps up immediately)
    assert!(l[200..400].iter().any(|v| v.abs() > 0.01));
    // a quiet gap: 16th step 13 (beat 3.25) has nothing playing except tails of earlier hits
    let hit = (0.25 * 24000.0 * 4.0) as usize; // step 4 = snare
    assert!(rms(&l[hit..hit + 2000]) > rms(&l[bar - 400..bar]));
}

#[test]
fn mute_solo_route_and_volume_change_the_render() {
    let p = beat_project();
    let full = rms(&render(&p).0);
    let apply = |f: &dyn Fn(&mut yamaar_ui::studio::StudioState)| {
        let mut q = p.clone();
        let mut st = studio_from_project(&q);
        f(&mut st);
        assert!(apply_ui_to_project(&st, &mut q));
        rms(&render(&q).0)
    };
    assert!(
        apply(&|st| st.rack.channels.iter_mut().for_each(|c| c.mute = true)) < 1e-9,
        "all muted"
    );
    let kick_only = apply(&|st| st.rack.channels[0].solo = true);
    assert!(kick_only > 1e-4 && kick_only < full);
    assert!(
        apply(&|st| st.rack.channels.iter_mut().for_each(|c| c.volume = 0.5)) < full * 0.8,
        "the drum bus compressor evens out part of the change"
    );
    // routed into a muted track: silent; routed to the master: not
    let bus = p.tracks.iter().position(|t| t.name == "Drum Bus").unwrap();
    let mut q = p.clone();
    q.tracks[bus].mute = true;
    assert!(rms(&render(&q).0) < 1e-9);
    assert!(apply(&|st| st.rack.channels.iter_mut().for_each(|c| c.route_track = -1)) > 1e-3);
    // an edited step is audible: a new pattern with only the kick on step 0 is quieter than the full kit
    let one = apply(&|st| {
        st.rack
            .channels
            .iter()
            .map(|c| c.id)
            .collect::<Vec<_>>()
            .iter()
            .for_each(|id| {
                (0..16).for_each(|k| {
                    st.rack.set_step(*id, k, false, None);
                })
            });
        st.rack.set_step(1, 0, true, None);
    });
    assert!(one > 1e-4 && one < kick_only);
}

#[test]
fn unplayable_channels_are_reported_not_faked() {
    // a source of a later version is silent and named; a synth channel is an instrument (ADR-0021) and sounds
    for (source, plays) in [("theremin", false), ("synth", true)] {
        let mut p = beat_project();
        let mut st = studio_from_project(&p);
        st.rack.add_channel(source);
        st.rack.set_step(6, 0, true, None);
        let without = render(&p).0;
        assert!(apply_ui_to_project(&st, &mut p));
        let (sound, warnings) = render(&p);
        assert_eq!(
            warnings.iter().any(|w| w.contains("rack channel 6")),
            !plays,
            "{source}: {warnings:?}"
        );
        assert_eq!(sound != without, plays, "{source}");
    }
}
