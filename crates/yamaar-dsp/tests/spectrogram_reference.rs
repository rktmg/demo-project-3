//! Spectrogram compared with the JUCE v12 `Spectrogram.cpp` (reference output in tests/fixtures/spec, produced at development time
//! from the compiled pure C++; the generator is not kept in this repository).
use yamaar_dsp::spectrogram::{choose_hop, compute, fft, FLOOR_DB};

fn f32s(name: &str) -> Vec<f32> {
    let p = format!("{}/tests/fixtures/spec/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(p)
        .unwrap()
        .as_chunks()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect()
}

#[test]
fn matches_juce_cpp() {
    let input = f32s("input.f32");
    let meta = std::fs::read_to_string(format!(
        "{}/tests/fixtures/spec/meta.txt",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let lines: Vec<Vec<i64>> = meta
        .lines()
        .map(|l| l.split_whitespace().map(|v| v.parse().unwrap()).collect())
        .collect();
    for (i, l) in lines.iter().take(4).enumerate() {
        let s = compute(&input, 44100.0, l[0] as i32, l[1] as i32, None).unwrap();
        assert_eq!(
            (i64::from(s.hop), i64::from(s.columns), i64::from(s.bins)),
            (l[2], l[3], l[4]),
            "case {i}"
        );
        let want = f32s(&format!("spec{i}.f32"));
        assert_eq!(want.len(), s.db.len());
        let worst = want
            .iter()
            .zip(&s.db)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(worst < 1.0e-3, "case {i}: worst dB difference {worst}");
    }
    let h = &lines[4];
    assert_eq!(
        (
            i64::from(choose_hop(1_000_000, 2048, 6000)),
            i64::from(choose_hop(100, 2048, 6000)),
            i64::from(choose_hop(100, 2048, 0))
        ),
        (h[0], h[1], h[2])
    );
}

#[test]
fn tone_floor_and_bad_input() {
    let n = 44100;
    let tone: Vec<f32> = (0..n)
        .map(|i| (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 44100.0).sin() as f32)
        .collect();
    let s = compute(&tone, 44100.0, 2048, 6000, None).unwrap();
    let c = s.columns / 2;
    let best = (0..s.bins)
        .max_by(|&a, &b| s.at(c, a).total_cmp(&s.at(c, b)))
        .unwrap();
    assert!((s.bin_frequency(best) - 1000.0).abs() < 25.0);
    assert!(s.at(c, best) > -3.0 && s.at(c, best) < 1.0);
    let z = compute(&vec![0.0; 4096], 44100.0, 1024, 6000, None).unwrap();
    assert!(z.db.iter().all(|&d| d == FLOOR_DB));
    assert!(compute(&[], 44100.0, 1024, 6000, None).is_none());
    assert!(compute(&tone, 44100.0, 1000, 6000, None).is_none());
    assert!(!fft(&mut [(0.0, 0.0); 48]));
    let stop = std::sync::atomic::AtomicBool::new(true);
    assert!(compute(&tone, 44100.0, 1024, 6000, Some(&stop)).is_none());
}

#[test]
fn image_puts_a_tone_on_its_log_frequency_row() {
    use yamaar_dsp::spectrogram::{image_levels, IMAGE_ROWS};
    let n = 44100;
    let tone: Vec<f32> = (0..n)
        .map(|i| (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 44100.0).sin() as f32)
        .collect();
    let s = compute(&tone, 44100.0, 2048, 6000, None).unwrap();
    let img = image_levels(&s, IMAGE_ROWS);
    assert_eq!(img.len(), s.columns as usize * IMAGE_ROWS);
    let c = s.columns as usize / 2;
    let col = &img[c * IMAGE_ROWS..(c + 1) * IMAGE_ROWS];
    let best = (0..IMAGE_ROWS).max_by_key(|&r| col[r]).unwrap();
    // row r covers [f(r+1), f(r)]; f(row01) = 30 * (nyq/30)^(1-row01)
    let nyq = 22050.0f64;
    let f_row = 30.0 * (nyq / 30.0).powf(1.0 - (best as f64 + 0.5) / IMAGE_ROWS as f64);
    assert!(
        (f_row / 1000.0).ln().abs() < 0.08,
        "loudest row is at {f_row} Hz"
    );
    assert!(col[best] > 240);
    // silence is the darkest index
    let z = compute(&vec![0.0; 4096], 44100.0, 1024, 6000, None).unwrap();
    assert!(image_levels(&z, IMAGE_ROWS).iter().all(|&v| v == 0));
}
