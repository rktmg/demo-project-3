//! Compares the Rust effects with the output of the ORIGINAL JUCE v12 `Effect` classes (Engine/Effects.cpp). The reference files in
//! tests/fixtures/fx were produced at development time by a g++ build of those classes on x86 Linux; the generator program itself
//! is not kept in this repository (see `git log`). Same input, same parameters, same block sizes. Prints the measured difference per
//! case; DIFF_REPORT=1 shows it with --nocapture.
use yamaar_dsp::{make_effect, ProcessContext};

const N: usize = 16384;

fn floats(name: &str) -> Vec<f32> {
    let p = format!(
        "{}/tests/fixtures/fx/{name}.f32",
        env!("CARGO_MANIFEST_DIR")
    );
    let b = std::fs::read(&p).unwrap_or_else(|e| panic!("{p}: {e}"));
    b.as_chunks()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect()
}

pub struct Case {
    name: String,
    tag: &'static str,
    bpm: f64,
    block: usize,
    params: Vec<f32>,
}

fn cases() -> Vec<Case> {
    let t = std::fs::read_to_string(format!(
        "{}/tests/fixtures/fx/cases.txt",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let mut v = vec![];
    for l in t.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let w: Vec<&str> = l.split_whitespace().collect();
        let kind: u8 = w[1].parse().unwrap();
        let tag = ["", "eq", "compressor", "reverb", "delay"][kind as usize];
        let params = w[4..]
            .iter()
            .take_while(|s| **s != "d")
            .map(|s| s.parse::<f32>().unwrap())
            .collect();
        v.push(Case {
            name: w[0].into(),
            tag,
            bpm: w[2].parse().unwrap(),
            block: w[3].parse().unwrap(),
            params,
        });
    }
    v
}

fn defaults(tag: &str) -> Vec<f32> {
    use yamaar_dsp::params::*;
    match tag {
        "eq" => (0..EQ_PARAMS).map(eq_default).collect(),
        "compressor" => (0..COMP_PARAMS).map(comp_default).collect(),
        "reverb" => (0..REVERB_PARAMS).map(reverb_default).collect(),
        _ => (0..DELAY_PARAMS).map(delay_default).collect(),
    }
}

/// Max abs difference and the RMS of the reference, for one case.
fn run(c: &Case) -> (f64, f64, usize) {
    let inp = floats("input");
    let want = floats(&c.name);
    let mut l = inp[..N].to_vec();
    let mut r = inp[N..].to_vec();
    let mut fx = make_effect(c.tag).unwrap();
    fx.prepare(48000.0);
    let mut p = defaults(c.tag);
    for (i, v) in c.params.iter().enumerate() {
        p[i] = *v;
    }
    let ctx = ProcessContext { bpm: c.bpm };
    let mut pos = 0;
    while pos < N {
        let m = c.block.min(N - pos);
        fx.process(&mut l[pos..pos + m], &mut r[pos..pos + m], &p, &ctx, None);
        pos += m;
    }
    let moved = (0..N).any(|i| (l[i] - inp[i]).abs() > 1e-3);
    assert!(
        moved || c.name.ends_with("default"),
        "{} left the input untouched",
        c.name
    );
    let mut worst = 0.0f64;
    let mut at = 0;
    let mut e = 0.0;
    for i in 0..N {
        for (got, w) in [(l[i], want[i]), (r[i], want[N + i])] {
            let d = (got as f64 - w as f64).abs();
            assert!(got.is_finite() && w.is_finite(), "non-finite sample");
            if d > worst {
                worst = d;
                at = i;
            }
            e += (w as f64) * (w as f64);
        }
    }
    (worst, (e / (2 * N) as f64).sqrt(), at)
}

/// Measured on x86 Linux: every case is bit-identical (max diff 0). The bound is loose enough for other libm builds (exp/pow/sin may
/// differ in the last bit) and tight enough to catch any algorithmic deviation.
#[test]
fn rust_effects_match_the_juce_effects() {
    for c in cases() {
        let (d, rms, at) = run(&c);
        println!(
            "{:<20} max|diff| {d:.3e}  (ref rms {rms:.4}) at frame {at}",
            c.name
        );
        assert!(d < 1e-5, "{} differs from JUCE by {d:e}", c.name);
    }
}
