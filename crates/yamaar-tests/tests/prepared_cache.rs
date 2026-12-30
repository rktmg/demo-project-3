//! P3 (ME-5, part): an edit elsewhere rebuilds the renderer; the converted copy of a 44.1 kHz clip is not converted again,
//! and the sound is identical either way.
mod common;
use common::*;
use yamaar_engine::{prepared_cache_entries, MemorySources, RenderSettings, Renderer};

#[test]
fn a_rebuild_reuses_the_converted_clip_audio() {
    let mut srcs = MemorySources::new();
    let n = 44100;
    let tone: Vec<f32> = (0..n).map(|i| (i as f32 * 0.05).sin() * 0.4).collect();
    let mut buf = stereo(tone.clone(), tone);
    buf.sample_rate = 44100;
    srcs.insert("a", buf);
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 2.0);
    let rs = RenderSettings {
        sample_rate: FS,
        tail_seconds: 0.0,
        ..Default::default()
    };
    let render = |p: &yamaar_model::Project| {
        let mut r = Renderer::new_shared(p, &srcs, &rs);
        let (mut l, mut rr) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        r.render_live(4000, 4096, &[], true, &mut l, &mut rr);
        l
    };
    let first = render(&p);
    let after_first = prepared_cache_entries();
    assert!(after_first >= 1, "the converted copy is kept");
    let second = render(&p); // a rebuild of the same project (an edit elsewhere)
    assert_eq!(
        prepared_cache_entries(),
        after_first,
        "nothing new was converted"
    );
    assert_eq!(first, second, "the same sound");
    assert!(first.iter().any(|x| x.abs() > 0.1));
    // a different volume is still the same prepared audio
    p.tracks[1].volume = 0.5;
    render(&p);
    assert_eq!(prepared_cache_entries(), after_first);
}
