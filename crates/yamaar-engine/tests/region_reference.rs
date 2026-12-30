//! Region editing (copy / remove / insert / crop / reverse / sanitize) against the ORIGINAL JUCE v12 Engine/AudioEdit.cpp:
//! `tests/fixtures/region/region_out.txt` is the state after each step of that sequence, produced at development time from the
//! original code (the generator is not kept in this repository).
use yamaar_engine::clip_edit::ClipEdit;
use yamaar_engine::clip_edit_region::{make_clip_edit, Segment};

fn nums(s: &str) -> Vec<f64> {
    let t: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_digit() || "-+.e".contains(c) {
                c
            } else {
                ' '
            }
        })
        .collect();
    t.split_whitespace()
        .filter_map(|w| w.parse().ok())
        .collect()
}

/// state line -> [rev, bpm, downbeat, nsegs, segs.., nmarkers, markers..]
fn state(e: &ClipEdit) -> Vec<f64> {
    let mut v = vec![
        e.reverse as u8 as f64,
        e.source_bpm,
        e.downbeat_seconds,
        e.segments.len() as f64,
    ];
    for s in &e.segments {
        v.push(s.0);
        v.push(s.1);
    }
    v.push(e.warp_markers.len() as f64);
    for m in &e.warp_markers {
        v.push(m.0);
        v.push(m.1);
    }
    v
}

fn segs(v: &[Segment]) -> Vec<f64> {
    let mut o = vec![v.len() as f64];
    for s in v {
        o.push(s.0);
        o.push(s.1);
    }
    o
}

fn base() -> ClipEdit {
    let mut e = make_clip_edit(1.0, 8.0, 20.0);
    e.source_bpm = 100.0;
    e.tempo_sync = true;
    e.downbeat_seconds = 0.5;
    e.warp_markers = vec![(1.0, 1.7), (3.0, 5.0), (6.5, 9.0), (8.0, 11.0)];
    e.sanitize(20.0);
    e
}

#[test]
fn region_edits_match_the_juce_code() {
    let text = std::fs::read_to_string(format!(
        "{}/tests/fixtures/region/region_out.txt",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    // expected value lists, after the label
    let mut want: Vec<(String, Vec<f64>)> = Vec::new();
    for l in text.lines() {
        let at = ["rev=", " n=", "changed=", "fileAt"]
            .iter()
            .filter_map(|k| l.find(k))
            .min()
            .unwrap();
        let (label, rest) = if let Some(r) = l.strip_prefix("fileAt") {
            ("fileAt".to_string(), r.to_string())
        } else {
            (l[..at].trim().to_string(), l[at..].to_string())
        };
        want.push((label, nums(&rest)));
    }
    let mut got: Vec<(String, Vec<f64>)> = Vec::new();
    let mut put = |l: &str, v: Vec<f64>| got.push((l.to_string(), v));
    let e = base();
    put("base", state(&e));
    put("copy 2..5", segs(&e.copy_range(2.0, 5.0)));
    {
        let mut x = e.clone();
        x.set_reverse(true);
        put("rev", state(&x));
        put("copy rev 2..5", segs(&x.copy_range(2.0, 5.0)));
        x.set_reverse(false);
        put("unrev", state(&x));
    }
    {
        let mut x = e.clone();
        x.remove_range(2.0, 4.0);
        put("remove 2..4", state(&x));
    }
    {
        let mut x = e.clone();
        x.set_reverse(true);
        x.remove_range(1.0, 3.5);
        put("rev remove 1..3.5", state(&x));
    }
    {
        let mut x = e.clone();
        let c = e.copy_range(2.0, 5.0);
        x.insert_segments(6.0, &c);
        put("insert at 6", state(&x));
    }
    {
        let mut x = e.clone();
        x.set_reverse(true);
        let c = e.copy_range(0.5, 2.0);
        x.insert_segments(3.0, &c);
        put("rev insert at 3", state(&x));
    }
    {
        let mut x = e.clone();
        x.crop_to(2.0, 7.0);
        put("crop 2..7", state(&x));
    }
    {
        let mut x = e.clone();
        x.set_reverse(true);
        x.crop_to(1.0, 6.0);
        put("rev crop 1..6", state(&x));
    }
    {
        let mut x = e.clone();
        x.segments = vec![(0.0, 3.0), (5.0, 9.0), (12.0, 15.0)];
        x.warp_markers.clear();
        x.downbeat_seconds = 4.0;
        x.remove_range(2.0, 5.0);
        put("multi remove", state(&x));
        x.insert_segments(1.0, &[(20.0, 21.5), (30.0, 31.0)]);
        put("multi insert", state(&x));
    }
    {
        let mut x = make_clip_edit(0.0, 0.0, 0.0);
        x.segments = vec![(-1.0, 4.0), (3.0, 1.0), (5.0, 99.0)];
        x.source_bpm = 1000.0;
        x.pitch_semitones = 99.0;
        x.gain_db = -100.0;
        x.fade_in_curve = 5.0;
        x.downbeat_seconds = 50.0;
        let ch = x.sanitize(10.0);
        put("sanitize", vec![ch as u8 as f64]);
        put("sanitized", state(&x));
        let ch = x.sanitize(10.0);
        put("again", vec![ch as u8 as f64]);
    }
    for r in [0.0, 0.7, 3.3, 7.99, 8.0, 9.0] {
        let mut x = e.clone();
        x.set_reverse(true);
        put(
            "fileAt",
            vec![r, e.file_at_assembled(r), x.file_at_assembled(r)],
        );
    }
    assert_eq!(got.len(), want.len());
    for ((gl, g), (wl, w)) in got.iter().zip(&want) {
        assert_eq!(
            gl.split_whitespace().next(),
            wl.split_whitespace().next(),
            "order"
        );
        assert_eq!(g.len(), w.len(), "{gl}: {g:?} vs {w:?}");
        for (a, b) in g.iter().zip(w) {
            assert!(
                (a - b).abs() < 1e-12,
                "{gl}: {a} vs {b}\n got {g:?}\nwant {w:?}"
            );
        }
    }
}
