//! The sample-rate converters against the original's `Engine/Resampler.cpp` compiled unchanged
//! (reference output in `tests/fixtures/resample`, produced at development time; the generator is not kept in this repository):
//! Catmull-Rom (`resample`) and the Kaiser-sinc one (`resampleHq`).
use yamaar_dsp::resample::{resample_cubic, resample_hq, resampled_length};

fn floats(name: &str) -> Vec<f32> {
    std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/resample")
            .join(name),
    )
    .unwrap()
    .as_chunks()
    .0
    .iter()
    .map(|b| f32::from_le_bytes(*b))
    .collect()
}

#[test]
fn both_converters_match_the_original() {
    let input = floats("input.f32");
    let all = floats("out.f32");
    let meta = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/resample/meta.txt"),
    )
    .unwrap();
    let mut at = 0usize;
    let mut worst_cubic = 0.0f32;
    let mut worst_hq = 0.0f32;
    let mut cases = 0;
    for line in meta.lines() {
        let t: Vec<&str> = line.split(' ').collect();
        let (src, dst): (f64, f64) = (t[0].parse().unwrap(), t[1].parse().unwrap());
        let hq = t[2] == "1";
        let n: usize = t[3].parse().unwrap();
        let len: usize = t[4].parse().unwrap();
        assert_eq!(resampled_length(input.len(), src, dst), len, "{line}");
        let want = &all[at..at + n];
        at += n;
        let got = if hq {
            resample_hq(&input, src, dst)
        } else {
            resample_cubic(&input, src, dst)
        };
        assert_eq!(got.len(), want.len(), "{line}");
        let mut worst = 0.0f32;
        for (i, (g, w)) in got.iter().zip(want).enumerate() {
            let d = (g - w).abs();
            worst = worst.max(d);
            assert!(d < 1e-5, "{line}: sample {i}: {g} vs {w}");
        }
        if hq {
            worst_hq = worst_hq.max(worst);
        } else {
            worst_cubic = worst_cubic.max(worst);
        }
        cases += 1;
    }
    assert_eq!(cases, 14);
    assert_eq!(at, all.len());
    eprintln!("resampler worst: cubic {worst_cubic:e}, hq {worst_hq:e}");
}
