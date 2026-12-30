//! The built-in note renderer against the original's `Engine/Synth.h` compiled unchanged (reference output in
//! `tests/fixtures/synth`, produced at development time; the generator is not kept in this repository):
//! note conversion rules and the rendered samples (several rates, chunk starts in the middle of a note, hard stops).
use yamaar_engine::legacy_synth::{make_playback_note, render_note, PlaybackNote};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/synth")
            .join(name),
    )
    .unwrap()
}

#[test]
fn note_conversion_matches_the_original() {
    let mut n_checked = 0;
    for line in fixture("notes.txt").lines() {
        let (inp, out) = line.split_once(" -> ").unwrap();
        let v: Vec<f64> = inp.split(' ').map(|x| x.parse().unwrap()).collect();
        let o: Vec<f64> = out.split(' ').map(|x| x.parse().unwrap()).collect();
        let got = make_playback_note(v[0], v[1], v[2], v[3], v[4] as i64, v[5], v[6], v[7]);
        if o[0] == 0.0 {
            assert!(got.is_none(), "{line}: expected a silent note, got {got:?}");
        } else {
            let g = got.unwrap_or_else(|| panic!("{line}: expected a note"));
            assert_eq!(g.start_frame as f64, o[1], "{line}");
            assert_eq!(g.end_frame as f64, o[2], "{line}");
            assert_eq!(g.pitch as f64, o[3], "{line}");
            assert!((f64::from(g.velocity) - o[4]).abs() < 1e-7, "{line}");
        }
        n_checked += 1;
    }
    assert_eq!(n_checked, 14);
}

#[test]
fn rendered_samples_match_the_original() {
    let bytes = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/synth/render.f32"),
    )
    .unwrap();
    let mut all = bytes.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b));
    let mut worst = 0.0f32;
    let mut cases = 0;
    let mut peak = 0.0f32;
    for line in fixture("render.txt").lines() {
        let t: Vec<&str> = line.split(' ').collect();
        let rate: f64 = t[0].parse().unwrap();
        let note = PlaybackNote {
            start_frame: t[1].parse().unwrap(),
            end_frame: t[2].parse().unwrap(),
            pitch: t[3].parse().unwrap(),
            velocity: t[4].parse().unwrap(),
        };
        let chunk: i64 = t[5].parse().unwrap();
        let frames: usize = t[6].parse().unwrap();
        let hard: i64 = t[7].parse().unwrap();
        let (mut l, mut r) = (vec![0.0f32; frames], vec![0.0f32; frames]);
        render_note(&note, rate, chunk, frames, hard, &mut l, &mut r);
        assert_eq!(l, r);
        let mut loud = 0.0f32;
        for (i, g) in l.iter().enumerate() {
            let w = all.next().expect("fixture long enough");
            let d = (g - w).abs();
            worst = worst.max(d);
            loud = loud.max(w.abs());
            assert!(d < 2e-6, "case {line}: frame {i}: {g} vs {w}");
        }
        cases += 1;
        peak = peak.max(loud);
    }
    assert_eq!(cases, 14);
    assert!(peak > 0.1, "the fixture has real audio: peak {peak}");
    assert!(all.next().is_none(), "no trailing data");
    eprintln!("legacy synth worst abs difference {worst:e}");
}
