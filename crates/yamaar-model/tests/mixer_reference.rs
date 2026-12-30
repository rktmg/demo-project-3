//! The mixer rules against the original's `Engine/MixerMath.h` (reference output in `tests/fixtures/mixer/mixer.txt`, produced at
//! development time from that header compiled unchanged; the generator is not kept in this repository):
//! 600 random mixes (folders, returns, masters, solo / mute, NaN / infinite / out-of-range faders and pans, parents that are not folders).
use yamaar_model::mixer::{compute_mixer_gains, MixerTrack};

fn num(s: &str) -> f32 {
    match s {
        "nan" | "-nan" => f32::NAN,
        "inf" => f32::INFINITY,
        "-inf" => f32::NEG_INFINITY,
        _ => s.parse().unwrap(),
    }
}

#[test]
fn gains_match_the_original_on_600_random_mixes() {
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mixer/mixer.txt"),
    )
    .unwrap();
    let mut lines = text.lines();
    let cases: usize = lines.next().unwrap().parse().unwrap();
    let mut worst = 0.0f32;
    let mut audible = 0;
    for c in 0..cases {
        let n: usize = lines.next().unwrap().parse().unwrap();
        let mut tracks = Vec::new();
        for _ in 0..n {
            let t: Vec<&str> = lines.next().unwrap().split(' ').collect();
            tracks.push(MixerTrack {
                id: t[0].parse().unwrap(),
                parent_id: t[1].parse().unwrap(),
                is_folder: t[2] == "1",
                is_master: t[3] == "1",
                is_return: t[4] == "1",
                mute: t[5] == "1",
                solo: t[6] == "1",
                volume: num(t[7]),
                pan: num(t[8]),
            });
        }
        let got = compute_mixer_gains(&tracks);
        assert_eq!(got.len(), n);
        for (i, g) in got.iter().enumerate() {
            let w: Vec<f32> = lines.next().unwrap().split(' ').map(num).collect();
            for (a, b, what) in [
                (g.left, w[0], "left"),
                (g.right, w[1], "right"),
                (g.send, w[2], "send"),
            ] {
                let d = (a - b).abs();
                worst = worst.max(d);
                assert!(
                    d < 1e-6,
                    "case {c} track {i} {what}: {a} vs {b} ({tracks:?})"
                );
            }
            if w[0] > 0.0 {
                audible += 1;
            }
        }
    }
    assert!(lines.next().is_none());
    assert!(
        audible > 500,
        "the random mixes are not all silent ({audible})"
    );
    eprintln!("mixer worst abs difference {worst:e}");
}
