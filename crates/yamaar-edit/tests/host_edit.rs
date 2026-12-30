//! `edit_checked` (a finished recording, a freeze, a bounce) records its own undo step: earlier steps must stay as they are
//! (no history-wide conversion), and undo / redo must restore every state exactly.

use yamaar_edit::manager::{ProjectCommand, ProjectManager};
use yamaar_edit::Command;
use yamaar_model::ids::{InsertNo, TrackId};
use yamaar_model::inserts::InsertSettings;
use yamaar_model::{Clip, Effect, EffectKind, Project, Track, TrackKind};

fn project() -> Project {
    let mut p = Project::new("h", "HostEdit");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(9, "Master", TrackKind::Master),
    ];
    for i in 0..20 {
        p.clips
            .push(Clip::new_audio(i + 1, 1, "", i as f64 * 4.0, 4.0));
    }
    p
}

fn text(m: &ProjectManager) -> String {
    format!("{:?}", m.project().to_value())
}

/// A clip move recorded the way a gesture is.
fn gesture(m: &mut ProjectManager, id: i64) {
    let mut c = m
        .project()
        .clips
        .iter()
        .find(|c| c.id == id)
        .unwrap()
        .clone();
    c.start += 0.5;
    m.begin_step();
    m.apply_in_gesture(ProjectCommand::SetClips { clips: vec![c] })
        .unwrap();
    assert!(m.end_step());
}

/// What a finished take, a freeze or a bounce does: clips change, some go, one arrives.
fn host_edit(m: &mut ProjectManager, n: i64) {
    let (_, changed) = m
        .edit_checked(|p| {
            let id = p.clips.iter().map(|c| c.id).max().unwrap_or(0) + 1;
            let at = n as usize % p.clips.len();
            p.clips.remove(at);
            p.clips[0].length = 2.0 + n as f64;
            p.clips
                .push(Clip::new_audio(id, 1, "", 200.0 + n as f64, 1.0));
        })
        .unwrap();
    assert!(changed);
}

#[test]
fn a_host_edit_after_gestures_keeps_the_history_as_it_is() {
    let mut m = ProjectManager::new(project());
    let mut states = vec![text(&m)];
    for round in 0..8 {
        gesture(&mut m, 15 + round % 5);
        states.push(text(&m));
        host_edit(&mut m, round);
        states.push(text(&m));
        assert_eq!(m.history_form(), (0, 0), "round {round}");
    }
    for want in states.iter().rev().skip(1) {
        assert!(m.undo());
        assert_eq!(&text(&m), want, "undo");
    }
    for want in states.iter().skip(1) {
        assert!(m.redo());
        assert_eq!(&text(&m), want, "redo");
    }
    // and the next gesture still keeps only what it touches
    gesture(&mut m, 18);
    assert_eq!(m.history_form(), (0, 0));
}

#[test]
fn a_refused_or_empty_host_edit_leaves_no_step_open() {
    let mut m = ProjectManager::new(project());
    gesture(&mut m, 3);
    let before = text(&m);
    assert!(m.edit_checked(|p| p.clips[1].length = -1.0).is_err());
    assert!(!m.step_open());
    let (_, changed) = m.edit_checked(|_| ()).unwrap();
    assert!(!changed && !m.step_open());
    assert_eq!(text(&m), before);
    assert_eq!((m.depth(), m.history_form()), (1, (0, 0)));
}

#[test]
fn a_change_no_step_records_still_converts_the_history() {
    let mut m = ProjectManager::new(project());
    // what undo must arrive at: the start, with the change no step records
    let mut kept = ProjectManager::new(project());
    kept.maintain(|p| p.clips[5].length = 1.0).unwrap();
    gesture(&mut m, 3);
    m.maintain(|p| p.clips[5].length = 1.0).unwrap();
    assert_eq!(m.history_form(), (1, 1), "conservative fallback kept");
    host_edit(&mut m, 1);
    assert_eq!(m.history_form(), (2, 1));
    assert!(m.undo() && m.undo());
    assert_eq!(text(&m), text(&kept));
}

/// What a fader, a pan, an Insert strip and an effect knob send while they are dragged: values changed in place, many
/// times in one gesture.
#[test]
fn strip_insert_and_effect_drags_are_one_sparse_step_each() {
    let mut p = project();
    let mut fx = Effect::new(1, EffectKind::Equalizer, vec![0.5; 4]);
    fx.name = "EQ".into();
    p.tracks[0].effects.push(fx);
    let mut m = ProjectManager::new(p);
    gesture(&mut m, 3);
    let drags: [fn(f64) -> ProjectCommand; 4] = [
        |v| ProjectCommand::Track(Command::SetVolume { track: 1, value: v }),
        |v| ProjectCommand::Track(Command::SetPan { track: 1, value: v }),
        |v| ProjectCommand::SetInsertSettings {
            insert: InsertNo::new(3).unwrap(),
            settings: InsertSettings {
                volume: v,
                ..InsertSettings::default()
            },
        },
        |v| ProjectCommand::SetEffect {
            channel: TrackId::new(1).into(),
            effect: 1,
            enabled: true,
            bypassed: false,
            params: Some(vec![v; 4]),
        },
    ];
    for drag in drags {
        let (before, depth) = (text(&m), m.depth());
        m.begin_step();
        for i in 1..=20 {
            m.apply_in_gesture(drag(f64::from(i) * 0.02)).unwrap();
        }
        assert!(m.end_step());
        let after = text(&m);
        assert_ne!(before, after);
        assert_eq!((m.depth(), m.history_form()), (depth + 1, (0, 0)));
        assert!(m.undo());
        assert_eq!(text(&m), before, "undo");
        assert!(m.redo());
        assert_eq!(text(&m), after, "redo");
    }
    // a refused value leaves the project as it was and no step behind
    let (before, depth) = (text(&m), m.depth());
    // (an Insert strip clamps a bad number instead of refusing it, so it is not in this list)
    for drag in [drags[0], drags[1], drags[3]] {
        m.begin_step();
        let c = drag(f64::NAN);
        let what = format!("{c:?}");
        assert!(m.apply_in_gesture(c).is_err(), "accepted: {what}");
        assert!(!m.end_step());
        assert_eq!((text(&m), m.depth()), (before.clone(), depth));
    }
    assert_eq!(m.history_form(), (0, 0));
}
