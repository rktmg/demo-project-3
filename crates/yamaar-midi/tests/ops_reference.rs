//! Note operations, scales, chords, note names and the arpeggiator compared with the output of the ORIGINAL JUCE v12 code
//! (`tests/fixtures/ops_out.txt`, produced at development time from the JUCE sources `Midi/*.cpp`; the generator program is not
//! kept in this repository, see `git log` for it). AUTOMATED. Random operations use libstdc++'s
//! mt19937 / distributions (see `rng.rs`), which is what the reference was built with.

use yamaar_midi::chords::*;
use yamaar_midi::names::*;
use yamaar_midi::ops::*;
use yamaar_midi::scales::*;
use yamaar_midi::types::Note;

fn golden() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/ops_out.txt"
    ))
    .unwrap()
}

fn base(overlaps: bool) -> Vec<Note> {
    let mut v = Vec::new();
    for i in 0..20 {
        v.push(Note {
            id: i + 1,
            pitch: 48 + (i * 7) % 25,
            start: i as f64 * 0.37,
            length: 0.2 + (i % 5) as f64 * 0.3,
            velocity: 40 + (i * 13) % 80,
            selected: i % 3 == 0,
        });
    }
    if overlaps {
        let mut a = v[2].clone();
        a.id = 100;
        a.start = v[2].start + 0.1;
        a.length = 0.8;
        v.push(a);
        let mut b = v[5].clone();
        b.id = 101;
        b.start = v[5].start + 0.0001;
        v.push(b);
    }
    v
}
fn all(v: &[Note]) -> Vec<usize> {
    (0..v.len()).collect()
}

struct Section {
    head: String,
    notes: Vec<Note>,
}
fn sections() -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    for line in golden().lines() {
        if let Some(h) = line.strip_prefix("OP ") {
            out.push(Section {
                head: h.to_string(),
                notes: Vec::new(),
            });
        } else if let Some(n) = line.strip_prefix("N ") {
            let f: Vec<&str> = n.split(' ').collect();
            out.last_mut().unwrap().notes.push(Note {
                id: f[0].parse().unwrap(),
                pitch: f[1].parse().unwrap(),
                start: f[2].parse().unwrap(),
                length: f[3].parse().unwrap(),
                velocity: f[4].parse().unwrap(),
                selected: f[5] == "1",
            });
        }
    }
    out
}

fn check(name: &str, ret: i64, notes: &[Note]) {
    let secs = sections();
    let s = secs
        .iter()
        .find(|s| s.head.starts_with(&format!("{name} ")))
        .unwrap_or_else(|| panic!("no reference for {name}"));
    let want_ret: i64 = s
        .head
        .split("ret=")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(ret, want_ret, "{name}: return value");
    assert_eq!(notes.len(), s.notes.len(), "{name}: note count");
    for (k, (a, b)) in notes.iter().zip(&s.notes).enumerate() {
        assert_eq!(a, b, "{name}: note {k} differs from the original");
    }
}

#[test]
fn every_note_operation_gives_the_originals_result() {
    let mut next;
    macro_rules! op {
        ($name:expr, $v:ident, $body:expr) => {{
            let mut $v = base($name == "fixOverlaps");
            let r = $body;
            check($name, r as i64, &$v);
        }};
    }
    next = 0;
    let _ = next;
    op!("transpose", v, {
        let t = selected_or_all(&v);
        transpose(&mut v, &t, 5)
    });
    op!("transposeScale", v, {
        let t = all(&v);
        transpose_scale(
            &mut v,
            &t,
            &Key {
                root: 2,
                scale: ScaleType::Dorian,
            },
            2,
        )
    });
    op!("snapScale", v, {
        let t = all(&v);
        snap_pitches_to_scale(
            &mut v,
            &t,
            &Key {
                root: 0,
                scale: ScaleType::Major,
            },
        )
    });
    op!("quantize_default", v, {
        let t = all(&v);
        quantize(&mut v, &t, &QuantizeSettings::default())
    });
    op!("quantize_swing", v, {
        let t = all(&v);
        let s = QuantizeSettings {
            grid: 0.25,
            strength: 0.7,
            ends: true,
            swing: 0.5,
            window: 0.8,
            ..Default::default()
        };
        quantize(&mut v, &t, &s)
    });
    op!("quantize_groove", v, {
        let t = all(&v);
        let s = QuantizeSettings {
            grid: 0.5,
            groove: grooves()[5].offsets.clone(),
            keep_length: false,
            ..Default::default()
        };
        quantize(&mut v, &t, &s)
    });
    op!("shift", v, {
        let t = all(&v);
        shift_time(&mut v, &t, 0.3)
    });
    op!("shift_refused", v, {
        let t = all(&v);
        shift_time(&mut v, &t, -0.5)
    });
    op!("legato", v, {
        let t = all(&v);
        legato(&mut v, &t)
    });
    op!("fixOverlaps", v, { fix_overlaps(&mut v) });
    op!("setLength", v, {
        let t = all(&v);
        set_length(&mut v, &t, 0.5)
    });
    op!("scaleLength", v, {
        let t = all(&v);
        scale_length(&mut v, &t, 1.7)
    });
    op!("humanizeTiming", v, {
        let t = all(&v);
        humanize_timing(&mut v, &t, 0.05, 7)
    });
    next = 1000;
    op!("duplicate", v, {
        let t = selected_or_all(&v);
        duplicate(
            &mut v,
            &t,
            &mut || {
                next += 1;
                next - 1
            },
            1.0,
        )
    });
    next = 1000;
    op!("repeat", v, {
        let t = selected_or_all(&v);
        repeat(&mut v, &t, 3, 0.5, &mut || {
            next += 1;
            next - 1
        })
    });
    next = 1000;
    op!("slice", v, {
        let at = v[3].start + 0.2;
        slice(&mut v, 3, at, &mut || {
            next += 1;
            next - 1
        })
    });
    op!("setVelocity", v, {
        let t = all(&v);
        set_velocity(&mut v, &t, 90)
    });
    op!("addVelocity", v, {
        let t = all(&v);
        add_velocity(&mut v, &t, -30)
    });
    op!("scaleVelocity", v, {
        let t = all(&v);
        scale_velocity(&mut v, &t, 1.3)
    });
    op!("rampVelocity", v, {
        let t = all(&v);
        ramp_velocity(&mut v, &t, 20, 120)
    });
    op!("compressVelocity", v, {
        let t = all(&v);
        compress_velocity(&mut v, &t, 0.5)
    });
    op!("randomVelocity", v, {
        let t = all(&v);
        random_velocity(&mut v, &t, 30, 100, 5)
    });
    op!("humanizeVelocity", v, {
        let t = all(&v);
        humanize_velocity(&mut v, &t, 15, 11)
    });
    op!("applyPattern", v, {
        let t = all(&v);
        apply_velocity_pattern(&mut v, &t, &[30, 60, 90])
    });
    op!("selectRange", v, {
        select_range(&mut v, 1.0, 4.0, 50, 62, false)
    });
}

#[test]
fn chords_names_scales_and_note_parsing_match() {
    let g = golden();
    for line in g.lines() {
        if let Some(r) = line.strip_prefix("CHORD ") {
            let (head, rest) = r.split_once(':').unwrap();
            let h: Vec<i32> = head.split(' ').map(|x| x.parse().unwrap()).collect();
            let (pitches, name) = rest.split_once('|').unwrap();
            let want: Vec<i32> = pitches
                .split_whitespace()
                .map(|x| x.parse().unwrap())
                .collect();
            let got = build_chord(60, h[0], h[1]);
            assert_eq!(got, want, "chord {head}");
            assert_eq!(chord_name(got, false), name.trim(), "chord name {head}");
        } else if let Some(r) = line.strip_prefix("KEY ") {
            let (head, rest) = r.split_once(':').unwrap();
            let st: usize = head.split(' ').next().unwrap().parse().unwrap();
            let k = Key {
                root: (st as i32 * 5) % 12,
                scale: ALL_SCALES[st],
            };
            let flats = key_uses_flats(&k);
            assert_eq!(
                head,
                format!("{st} flats={} name={}", flats as i32, key_name(&k, flats))
            );
            let mut p = 0;
            for cell in rest.split_whitespace() {
                let v: Vec<i32> = cell.split('/').map(|x| x.parse().unwrap()).collect();
                assert_eq!(
                    v,
                    [
                        snap_to_scale(&k, p),
                        transpose_in_scale(&k, p, 3),
                        transpose_in_scale(&k, p, -4)
                    ],
                    "{head} pitch {p}"
                );
                p += 7;
            }
        } else if let Some(r) = line.strip_prefix("DIA ") {
            let (p, rest) = r.split_once(':').unwrap();
            let p: i32 = p.parse().unwrap();
            let (a, b) = rest.split_once('|').unwrap();
            let k = Key {
                root: 3,
                scale: ScaleType::Major,
            };
            let w3: Vec<i32> = a.split_whitespace().map(|x| x.parse().unwrap()).collect();
            let w4: Vec<i32> = b.split_whitespace().map(|x| x.parse().unwrap()).collect();
            assert_eq!(diatonic_chord(&k, p, 3), w3, "triad on {p}");
            assert_eq!(diatonic_chord(&k, p, 4), w4, "seventh on {p}");
        } else if let Some(r) = line.strip_prefix("PARSE ") {
            let (s, v) = r.rsplit_once(" -> ").unwrap();
            assert_eq!(parse_note_name(s), v.parse::<i32>().unwrap(), "parse {s:?}");
        } else if let Some(r) = line.strip_prefix("NAME ") {
            let f: Vec<&str> = r.split(' ').collect();
            let p: i32 = f[0].parse().unwrap();
            assert_eq!([note_name(p, false), note_name(p, true)], [f[1], f[2]]);
        }
    }
}

#[test]
fn the_arpeggiator_matches_in_every_pattern() {
    let mut ch = Vec::new();
    for p in [60, 64, 67] {
        ch.push(Note {
            pitch: p,
            start: 0.0,
            length: 2.0,
            velocity: 80 + p % 7,
            ..Default::default()
        });
    }
    for p in [62, 65, 69, 72] {
        ch.push(Note {
            pitch: p,
            start: 2.0,
            length: 1.5,
            velocity: 70,
            ..Default::default()
        });
    }
    let g = golden();
    let mut lines = g.lines();
    while let Some(l) = lines.next() {
        let Some(r) = l.strip_prefix("ARP ") else {
            continue;
        };
        let pat = r.split(' ').next().unwrap().parse::<usize>().unwrap();
        let n: usize = r.split("n=").nth(1).unwrap().parse().unwrap();
        let s = ArpSettings {
            pattern: [
                ArpPattern::Up,
                ArpPattern::Down,
                ArpPattern::UpDown,
                ArpPattern::Random,
            ][pat],
            rate: 0.25,
            gate: 0.8,
            octaves: 2,
            seed: 9,
        };
        let out = arpeggiate(&ch, &s);
        assert_eq!(out.len(), n, "pattern {pat}");
        for note in &out {
            let f: Vec<&str> = lines
                .next()
                .unwrap()
                .strip_prefix("A ")
                .unwrap()
                .split(' ')
                .collect();
            assert_eq!(note.pitch, f[0].parse::<i32>().unwrap(), "pattern {pat}");
            assert_eq!(note.start, f[1].parse::<f64>().unwrap(), "pattern {pat}");
            assert_eq!(note.length, f[2].parse::<f64>().unwrap(), "pattern {pat}");
            assert_eq!(note.velocity, f[3].parse::<i32>().unwrap(), "pattern {pat}");
        }
    }
}
