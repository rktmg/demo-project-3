//! Program changes inside MIDI clips (CP09q): the project file keeps them under their own key, an old file without the key
//! loads unchanged, and unknown keys on a program event are kept.
use yamaar_core::Obj;
use yamaar_model::{Clip, ClipKind, ProgramEvent, Project, Track, TrackKind};

fn project(programs: Vec<ProgramEvent>) -> Project {
    let mut p = Project::new("p", "P");
    p.tracks.push(Track::new(1, "Keys", TrackKind::Midi));
    let mut c = Clip::new_audio(7, 1, "", 0.0, 4.0);
    c.kind = ClipKind::Midi;
    c.programs = programs.into();
    p.clips.push(c);
    p
}

fn ev(id: i64, beat: f64, program: i64, channel: i64) -> ProgramEvent {
    ProgramEvent {
        id,
        beat,
        program,
        channel,
        raw: Obj::new(),
    }
}

#[test]
fn program_changes_survive_a_save_and_load_with_position_program_and_channel() {
    let p = project(vec![ev(1, 0.5, 12, 0), ev(2, 3.25, 127, 16)]);
    let text = yamaar_project::write_project_string(&p);
    assert!(text.contains("\"programChanges\""), "{text}");
    // the controller key and its `kind` numbers are untouched
    assert!(!text.contains("\"controls\""), "{text}");
    let back = yamaar_project::read_project_str(&text).unwrap();
    let meaning = |c: &[ProgramEvent]| -> Vec<_> {
        c.iter()
            .map(|e| (e.id, e.beat, e.program, e.channel))
            .collect()
    };
    assert_eq!(
        meaning(&back.clips[0].programs),
        vec![(1, 0.5, 12, 0), (2, 3.25, 127, 16)]
    );
}

#[test]
fn a_clip_without_program_changes_writes_no_key_and_an_old_file_loads() {
    let p = project(Vec::new());
    let text = yamaar_project::write_project_string(&p);
    assert!(!text.contains("programChanges"), "{text}");
    let back = yamaar_project::read_project_str(&text).unwrap();
    assert!(back.clips[0].programs.is_empty());
}

#[test]
fn out_of_range_values_in_a_file_are_clamped_and_unknown_keys_are_kept() {
    let p = project(vec![ev(1, 1.0, 5, 0)]);
    let text = yamaar_project::write_project_string(&p)
        .replace("\"program\"", "\"futureKey\": 9, \"program\"")
        .replace("\"program\": 5", "\"program\": 900")
        .replace("\"channel\": 0", "\"channel\": 77");
    let back = yamaar_project::read_project_str(&text).unwrap();
    let e = &back.clips[0].programs[0];
    assert_eq!((e.program, e.channel), (127, 16), "clamped to MIDI's range");
    assert!(yamaar_project::write_project_string(&back).contains("futureKey"));
}
