//! Notes of a Beat Station pattern per channel (G03): read with the original's repair rules, written back, and played by the
//! engine instead of the channel's steps. AUTOMATED: file and engine-plan tests, no sound card.

use yamaar_core::{Obj, Value};
use yamaar_engine::rack::plan;
use yamaar_model::{ClipKind, Project};
use yamaar_ui::arrangement::MidiNote;
use yamaar_ui::rack::{RackNoteSet, RackState};

fn num(v: f64) -> Value {
    Value::Num(v)
}

fn note(pitch: f64, vel: f64, start: f64, len: f64) -> Value {
    Value::Arr(vec![num(pitch), num(vel), num(start), num(len)])
}

/// A rack with channels 1 and 2 and one pattern (16 steps, one kick row with steps 0, 7, 10).
fn raw_rack(notes: Value) -> Obj {
    let chan = |id: f64| {
        let mut c = Obj::new();
        c.set("id", num(id));
        c.set("name", Value::Str(format!("Ch {id}")));
        c.set("source", Value::Str("kick".into()));
        c.set("volume", num(1.0));
        c.set("pan", num(0.0));
        c.set("routeTrackId", num(-1.0));
        Value::Obj(c)
    };
    let mut row = Obj::new();
    row.set("channelId", num(1.0));
    row.set(
        "steps",
        Value::Arr(vec![
            Value::Arr(vec![num(0.0), num(100.0), Value::Bool(true)]),
            Value::Arr(vec![num(7.0), num(90.0), Value::Bool(true)]),
            Value::Arr(vec![num(10.0), num(100.0), Value::Bool(true)]),
        ]),
    );
    let mut pat = Obj::new();
    pat.set("id", num(1.0));
    pat.set("name", Value::Str("P".into()));
    pat.set("steps", num(16.0));
    pat.set("rows", Value::Arr(vec![Value::Obj(row)]));
    if !matches!(notes, Value::Null) {
        pat.set("notes", notes);
    }
    let mut rack = Obj::new();
    rack.set("channels", Value::Arr(vec![chan(1.0), chan(2.0)]));
    rack.set("patterns", Value::Arr(vec![Value::Obj(pat)]));
    rack.set("selectedPatternId", num(1.0));
    let mut raw = Obj::new();
    raw.set("rack", Value::Obj(rack));
    raw
}

fn read(raw: &Obj) -> RackState {
    yamaar_app::rack_io::read_rack(raw)
}

#[test]
fn a_file_with_bad_notes_is_repaired_the_way_the_original_repairs_them() {
    let notes = Value::Arr(vec![
        Value::Obj({
            let mut s = Obj::new();
            s.set("channelId", num(1.0));
            s.set(
                "notes",
                Value::Arr(vec![
                    note(60.0, 100.0, 0.5, 0.25), // kept as it is
                    note(200.0, 0.0, 1.0, 1.0),   // pitch 127, velocity 1
                    note(62.0, 90.0, 4.0, 1.0),   // starts at the pattern end: dropped
                    note(64.0, 90.0, 3.5, 2.0),   // length cut to the pattern end: 0.5
                    note(65.0, 90.0, -1.0, 1.0),  // before the start: dropped
                ]),
            );
            s
        }),
        Value::Obj({
            let mut s = Obj::new();
            s.set("channelId", num(9.0)); // no such channel: dropped
            s.set("notes", Value::Arr(vec![note(60.0, 100.0, 0.0, 1.0)]));
            s
        }),
    ]);
    let st = read(&raw_rack(notes));
    let set = st.patterns[0].notes_of(1).expect("channel 1 has notes");
    assert_eq!(set.notes.len(), 3);
    assert_eq!(set.notes[0].pitch, 60);
    assert_eq!(set.notes[1].pitch, 127);
    assert!((set.notes[1].velocity - 1.0 / 127.0).abs() < 1e-6);
    assert!((set.notes[2].length - 0.5).abs() < 1e-9);
    assert!(st.patterns[0].notes_of(9).is_none());
}

#[test]
fn a_second_set_for_the_same_channel_is_dropped() {
    let notes = Value::Arr(vec![
        Value::Obj({
            let mut s = Obj::new();
            s.set("channelId", num(1.0));
            s.set("notes", Value::Arr(vec![note(60.0, 100.0, 0.0, 1.0)]));
            s
        }),
        Value::Obj({
            let mut s = Obj::new();
            s.set("channelId", num(1.0));
            s.set("notes", Value::Arr(vec![note(70.0, 100.0, 1.0, 1.0)]));
            s
        }),
    ]);
    let st = read(&raw_rack(notes));
    let set = st.patterns[0].notes_of(1).unwrap();
    assert_eq!(set.notes.len(), 1);
    assert_eq!(set.notes[0].pitch, 60);
}

#[test]
fn note_sets_survive_a_write_and_a_read_and_an_empty_set_is_not_written() {
    let mut st = read(&raw_rack(Value::Null));
    st.patterns[0].note_sets = vec![RackNoteSet {
        channel: 1,
        notes: vec![
            MidiNote {
                pitch: 48,
                velocity: 100.0 / 127.0,
                start: 0.25,
                length: 0.5,
            },
            MidiNote {
                pitch: 36,
                velocity: 1.0,
                start: 2.0,
                length: 1.0,
            },
        ],
    }];
    let mut raw = raw_rack(Value::Null);
    assert!(yamaar_app::rack_io::write_rack(&mut raw, &st));
    let back = read(&raw);
    assert_eq!(back.patterns[0].note_sets, st.patterns[0].note_sets);
    // the stored shape is the original's: [pitch, velocity, start, length] inside {channelId, notes}
    let pat = raw
        .get("rack")
        .and_then(|v| v.as_obj())
        .and_then(|r| r.get("patterns"))
        .and_then(|v| v.as_arr())
        .and_then(|a| a[0].as_obj())
        .expect("a pattern");
    let set = pat.get("notes").and_then(|v| v.as_arr()).expect("notes")[0]
        .as_obj()
        .expect("a set");
    assert_eq!(set.get("channelId").and_then(|v| v.as_f64()), Some(1.0));
    let first: Vec<f64> = set.get("notes").and_then(|v| v.as_arr()).unwrap()[0]
        .as_arr()
        .unwrap()
        .iter()
        .map(|v| v.f64_or(-1.0))
        .collect();
    assert_eq!(first, vec![48.0, 100.0, 0.25, 0.5]);
    // a set that is cleared is no longer written
    let mut cleared = back.clone();
    cleared.patterns[0].note_sets.clear();
    assert!(yamaar_app::rack_io::write_rack(&mut raw, &cleared));
    assert!(raw
        .get("rack")
        .unwrap()
        .as_obj()
        .unwrap()
        .get("patterns")
        .unwrap()
        .as_arr()
        .unwrap()[0]
        .as_obj()
        .unwrap()
        .get("notes")
        .is_none());
}

/// Beat Making template with only its pattern clip: 8 beats of pattern 1 at 120 bpm, and only channel 1 in the rack.
fn song(notes_of_channel_1: Option<Vec<(f64, f64)>>) -> Project {
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    p.settings.bpm = 120.0;
    p.clips.retain(|c| c.kind == ClipKind::Pattern);
    p.clips[0].start = 0.0;
    p.clips[0].length = 8.0;
    let mut st = read(&p.raw);
    st.patterns[0].rows.retain(|r| r.channel == 1);
    st.channels.retain(|c| c.id == 1);
    st.patterns[0].note_sets = match notes_of_channel_1 {
        Some(list) => vec![RackNoteSet {
            channel: 1,
            notes: list
                .into_iter()
                .map(|(s, l)| MidiNote {
                    pitch: 36,
                    velocity: 1.0,
                    start: s,
                    length: l,
                })
                .collect(),
        }],
        None => Vec::new(),
    };
    yamaar_app::rack_io::write_rack(&mut p.raw, &st);
    p
}

fn kick_frames(p: &Project) -> Vec<i64> {
    let mut f: Vec<i64> = plan(p, 120.0, 48000.0)
        .hits
        .iter()
        .map(|(_, h)| h.frame)
        .collect();
    f.sort_unstable();
    f
}

#[test]
fn a_channel_with_notes_plays_its_notes_and_repeats_them_with_the_pattern() {
    // notes at beats 0.5 and 3.0 of the 4-beat pattern; the clip is 8 beats: two repeats
    let p = song(Some(vec![(0.5, 0.25), (3.0, 1.0)]));
    // 120 bpm: one beat is 24000 frames at 48 kHz
    assert_eq!(
        kick_frames(&p),
        vec![12000, 72000, 108000, 168000],
        "the steps (0, 7, 10) do not play"
    );
}

#[test]
fn a_channel_without_notes_plays_its_steps() {
    let p = song(None);
    // steps at 0, 1.75 and 2.5 beats, repeated every 4 beats within 8 beats
    let want: Vec<i64> = [0.0, 1.75, 2.5, 4.0, 5.75, 6.5]
        .iter()
        .map(|b| (b * 24000.0) as i64)
        .collect();
    assert_eq!(kick_frames(&p), want);
}

#[test]
fn notes_outside_the_pattern_do_not_play() {
    // a note at beat 4.0 is outside the 4-beat pattern: only the beat 1.0 note plays
    let p = song(Some(vec![(1.0, 0.25), (4.0, 0.25)]));
    let want: Vec<i64> = [1.0, 5.0].iter().map(|b| (b * 24000.0) as i64).collect();
    assert_eq!(kick_frames(&p), want);
}
