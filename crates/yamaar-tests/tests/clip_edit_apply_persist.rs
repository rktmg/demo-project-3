//! A region edit made through `apply_region_op` is saved with the project, read back, and renders the edited audio.
mod common;
use common::*;
use yamaar_core as _;
use yamaar_engine::clip_edit_apply::{apply_region_op, RegionOp};
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_media::AudioBuffer;

#[test]
fn an_edited_clip_round_trips_and_renders_shorter() {
    let src = sine(1000.0, 0.5, FS as usize * 2, FS); // 2 s
    let mut srcs = MemorySources::new();
    srcs.insert(
        "a",
        AudioBuffer {
            sample_rate: FS,
            channels: vec![src.clone(), src],
        },
    );
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 4.0); // 2 s at 120 bpm
    assert!(apply_region_op(
        &mut p.clips[0],
        2.0,
        120.0,
        &RegionOp::Delete(0.5, 1.0)
    ));
    assert!((p.clips[0].length - 3.0).abs() < 1e-9);
    let back = yamaar_project::read_project_str(&yamaar_project::write_project_string(&p)).unwrap();
    assert_eq!(
        back.clips[0].raw.get("audioEdit"),
        p.clips[0].raw.get("audioEdit")
    );
    assert!((back.clips[0].length - 3.0).abs() < 1e-9);
    let st = RenderSettings {
        sample_rate: FS,
        ..Default::default()
    };
    let loud = |p: &yamaar_model::Project| {
        let r = render_project(p, &srcs, &st);
        r.audio.channels[0]
            .iter()
            .filter(|x| x.abs() > 1e-3)
            .count()
    };
    let edited = loud(&back);
    let mut whole = back.clone();
    whole.clips[0].raw = yamaar_core::Obj::new();
    whole.clips[0].length = 4.0;
    let plain = loud(&whole);
    assert!(edited < plain, "edited {edited} vs plain {plain}");
    // the sine at 1 kHz crosses 1e-3 almost everywhere: 1.5 s of 2 s
    assert!(
        (edited as f64 / plain as f64 - 0.75).abs() < 0.05,
        "{edited} / {plain}"
    );
}
