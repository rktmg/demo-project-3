//! Controller events of MIDI clips (CP08bq): the project file keeps them, and a recording adds them like the original.
use yamaar_core::Obj;
use yamaar_model::{
    add_recorded_midi, control_kind, Clip, ClipKind, ControlEvent, MidiTake, Project,
    RecordedControl, RecordedNote, Track, TrackKind,
};

fn project_with_midi_clip(controls: Vec<ControlEvent>) -> Project {
    let mut p = Project::new("p", "P");
    p.tracks.push(Track::new(1, "Keys", TrackKind::Midi));
    let mut c = Clip::new_audio(7, 1, "", 0.0, 4.0);
    c.kind = ClipKind::Midi;
    c.controls = controls.into();
    p.clips.push(c);
    p
}

fn event(id: i64, kind: i64, number: i64, beat: f64, value: i64) -> ControlEvent {
    ControlEvent {
        id,
        kind,
        number,
        beat,
        value,
        raw: Obj::new(),
    }
}

#[test]
fn controller_events_survive_a_save_and_load() {
    let p = project_with_midi_clip(vec![
        event(3, control_kind::CC, 64, 0.5, 127),
        event(4, control_kind::PITCH_BEND, 0, 1.0, -8192),
    ]);
    let text = yamaar_project::write_project_string(&p);
    assert!(text.contains("\"controls\""), "{text}");
    let back = yamaar_project::read_project_str(&text).unwrap();
    // (the loaded events also carry the file's own keys in `raw`, so compare what they mean)
    let meaning = |c: &[ControlEvent]| -> Vec<_> {
        c.iter()
            .map(|e| (e.id, e.kind, e.number, e.beat, e.value))
            .collect()
    };
    assert_eq!(
        meaning(&back.clips[0].controls),
        meaning(&p.clips[0].controls)
    );
}

#[test]
fn a_clip_without_controllers_writes_no_controls_key() {
    let p = project_with_midi_clip(Vec::new());
    assert!(!yamaar_project::write_project_string(&p).contains("controls"));
}

#[test]
fn a_file_from_the_original_with_controllers_loads_and_keeps_unknown_keys() {
    let p = project_with_midi_clip(vec![event(3, control_kind::CC, 1, 0.25, 90)]);
    let text = yamaar_project::write_project_string(&p)
        .replace("\"number\"", "\"futureKey\": 5, \"number\"");
    let back = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(back.clips[0].controls.len(), 1);
    assert_eq!(back.clips[0].controls[0].value, 90);
    let again = yamaar_project::write_project_string(&back);
    assert!(again.contains("futureKey"), "an unknown key is kept");
}

fn take(controls: Vec<RecordedControl>) -> Vec<MidiTake> {
    vec![MidiTake {
        track_id: 1,
        notes: Vec::new(),
        controls,
    }]
}

fn control(kind: i64, number: i64, beat: f64, value: i64) -> RecordedControl {
    RecordedControl {
        kind,
        number,
        beat,
        value,
    }
}

#[test]
fn a_recording_of_only_controllers_goes_into_the_clip_and_is_clamped_and_sorted() {
    let mut p = project_with_midi_clip(vec![event(5, control_kind::CC, 1, 0.0, 1)]);
    let t = take(vec![
        control(control_kind::CC, 1, 2.0, 300),
        control(control_kind::PITCH_BEND, 0, 1.0, -9000),
    ]);
    assert_eq!(
        add_recorded_midi(&mut p, &t, 0.0, 4.0),
        0,
        "no notes were added"
    );
    let c = &p.clips[0].controls;
    let beats: Vec<_> = c.iter().map(|e| e.beat).collect();
    assert_eq!(beats, vec![0.0, 1.0, 2.0], "sorted by beat");
    assert_eq!(c[1].value, -8192, "pitch bend is clamped to its range");
    assert_eq!(c[2].value, 127, "a CC is clamped to 127");
    let ids: Vec<_> = c.iter().map(|e| e.id).collect();
    assert!(
        ids.iter().all(|&i| i >= 5),
        "new ids start after the existing: {ids:?}"
    );
    let mut sorted = ids.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), ids.len(), "ids are unique");
}

#[test]
fn replace_clears_the_controllers_of_the_recorded_range_only() {
    let mut p = project_with_midi_clip(vec![
        event(1, control_kind::CC, 1, 0.5, 10), // before the range
        event(2, control_kind::CC, 1, 2.0, 20), // inside
        event(3, control_kind::CC, 1, 3.0, 30), // the range end: stays
    ]);
    p.settings.midi_replace = true;
    let t = vec![MidiTake {
        track_id: 1,
        notes: vec![RecordedNote {
            pitch: 60,
            start: 1.0,
            length: 1.0,
            velocity: 100,
        }],
        controls: vec![control(control_kind::CC, 1, 1.5, 55)],
    }];
    add_recorded_midi(&mut p, &t, 1.0, 3.0);
    let values: Vec<_> = p.clips[0].controls.iter().map(|e| e.value).collect();
    assert_eq!(values, vec![10, 55, 30]);
}
