//! Freeze / Bounce in place through the real shell: the track menu's requests, the worker-thread render, the project it
//! leaves, undo / redo, the save file and the edit block on a frozen track. AUTOMATED headless tests.

use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_media::{wav, AudioBuffer, SampleFormat};
use yamaar_model::{Asset, Clip, Effect, EffectKind, Project, Track, TrackKind};
use yamaar_ui::app::{AppKey, TrackRenderRequest as R};

fn shell(name: &str) -> StudioShell {
    let dir = std::env::temp_dir().join(format!("yamaar-freeze-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut b = AudioBuffer::new(48000, 2, 96000);
    for i in 0..96000 {
        let v = 0.4 * (i as f32 * 0.0292).sin();
        b.channels[0][i] = v;
        b.channels[1][i] = v;
    }
    let wavp = dir.join("tone.wav");
    std::fs::write(&wavp, wav::write(&b, SampleFormat::Float32, None).unwrap()).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let mut p = Project::new("freeze", "Freeze");
    p.settings.bpm = 120.0;
    p.assets.push(Asset {
        id: "a".into(),
        storage: "absolute".into(),
        path: wavp.display().to_string(),
        relative_path: String::new(),
        sample_rate: 48000.0,
        duration_seconds: 2.0,
        channels: 2,
        raw: Default::default(),
    });
    let mut t = Track::new(1, "Vox", TrackKind::Audio);
    t.volume = 0.8;
    t.effects
        .push(Effect::new(5, EffectKind::Equalizer, vec![]));
    p.tracks = vec![t, Track::new(2, "Master", TrackKind::Master)];
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 4.0));
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh
}

fn run(sh: &mut StudioShell, r: R) {
    sh.app.track_render_requests.push(r);
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        sh.pump_track_render();
        sh.pump(Some(Duration::ZERO));
        if !sh.app.studio.status_message.starts_with("Rendering")
            && sh.app.track_render_requests.is_empty()
        {
            break;
        }
        assert!(Instant::now() < end, "the render never finished");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn track(sh: &StudioShell, id: i64) -> Track {
    sh.project()
        .unwrap()
        .tracks
        .iter()
        .find(|t| t.id == id)
        .unwrap()
        .clone()
}

fn clips_of(sh: &StudioShell, id: i64) -> Vec<Clip> {
    sh.project()
        .unwrap()
        .clips
        .iter()
        .filter(|c| c.track_id == id)
        .cloned()
        .collect()
}

#[test]
fn freezing_renders_the_track_swaps_in_one_rendered_clip_and_keeps_the_own_clips() {
    let mut sh = shell("freeze");
    let text = |sh: &StudioShell| yamaar_project::write_project_string(sh.project().unwrap());
    let before_freeze = text(&sh);
    run(&mut sh, R::Freeze(1));
    assert!(
        track(&sh, 1).is_frozen(),
        "{}",
        sh.app.studio.status_message
    );
    // Campaign 8 (ADR-0012): the freeze is ONE step named by typed commands (never an untyped host edit)
    {
        let m = sh.app.manager.as_ref().unwrap();
        assert_eq!(m.depth(), 1, "one undo step");
        assert_eq!(m.unnamed_steps(), 0);
        assert!(!matches!(
            m.last_command(),
            Some(yamaar_edit::manager::ProjectCommand::Edit)
        ));
    }
    let frozen_text = text(&sh);
    let c = clips_of(&sh, 1);
    assert_eq!(c.len(), 1);
    assert_eq!(Some(c[0].id), track(&sh, 1).freeze_clip_id());
    assert_eq!(track(&sh, 1).freeze_clips().len(), 1);
    assert_eq!(
        track(&sh, 1).effects.len(),
        1,
        "the insert stays for Unfreeze"
    );
    // the rendered file is real audio and has a tail
    let asset = sh
        .project()
        .unwrap()
        .assets
        .iter()
        .find(|a| a.id == c[0].asset_id)
        .unwrap()
        .clone();
    let b = wav::read(&std::fs::read(&asset.path).unwrap()).unwrap();
    assert!(b.channels[0].len() >= 96000 && b.channels[0].iter().any(|v| v.abs() > 0.1));
    // undo brings the unfrozen track back, redo freezes again
    assert!(sh.app.undo());
    sh.pump(Some(Duration::ZERO));
    assert!(!track(&sh, 1).is_frozen());
    assert_eq!(
        clips_of(&sh, 1).iter().map(|c| c.id).collect::<Vec<_>>(),
        [10]
    );
    assert_eq!(text(&sh), before_freeze, "undo restores the exact project");
    assert!(sh.app.redo());
    sh.pump(Some(Duration::ZERO));
    assert!(track(&sh, 1).is_frozen());
    assert_eq!(
        text(&sh),
        frozen_text,
        "redo restores the exact frozen project, with its audio asset"
    );
    assert_eq!(clips_of(&sh, 1).len(), 1);
    // the save file keeps it
    let back = yamaar_project::read_project_str(&yamaar_project::write_project_string(
        sh.project().unwrap(),
    ))
    .unwrap();
    let bt = back.tracks.iter().find(|t| t.id == 1).unwrap();
    assert!(bt.is_frozen() && bt.freeze_clips().len() == 1);
}

#[test]
fn a_frozen_track_refuses_clip_edits_and_a_duplicate_then_unfreeze_gives_everything_back() {
    let mut sh = shell("block");
    run(&mut sh, R::Freeze(1));
    for c in &mut sh.app.studio.clips {
        c.selected = true;
    }
    sh.app.key(AppKey::Delete);
    sh.pump(Some(Duration::ZERO));
    assert_eq!(clips_of(&sh, 1).len(), 1, "the delete was undone");
    assert!(
        sh.app.studio.status_message.contains("is frozen"),
        "{}",
        sh.app.studio.status_message
    );
    run(&mut sh, R::Unfreeze(1));
    assert!(!track(&sh, 1).is_frozen());
    let c = clips_of(&sh, 1);
    assert_eq!((c.len(), c[0].id, c[0].length), (1, 10, 4.0));
}

#[test]
fn bounce_to_a_new_track_mutes_the_source_and_replace_turns_the_inserts_off() {
    let mut sh = shell("bounce");
    run(
        &mut sh,
        R::Bounce {
            track: 1,
            replace: false,
        },
    );
    let names: Vec<String> = sh
        .project()
        .unwrap()
        .tracks
        .iter()
        .map(|t| t.name.clone())
        .collect();
    assert_eq!(names, ["Vox", "Vox (bounced)", "Master"]);
    assert!(track(&sh, 1).mute && !track(&sh, 1).is_frozen());
    assert_eq!(clips_of(&sh, 1).len(), 1, "the source keeps its clips");
    assert_eq!(clips_of(&sh, track_id(&sh, "Vox (bounced)")).len(), 1);
    assert!((track(&sh, track_id(&sh, "Vox (bounced)")).volume - 0.8).abs() < 1e-9);
    assert!(sh.app.undo());
    sh.pump(Some(Duration::ZERO));
    assert_eq!(sh.project().unwrap().tracks.len(), 2);
    let mut sh = shell("replace");
    run(
        &mut sh,
        R::Bounce {
            track: 1,
            replace: true,
        },
    );
    let c = clips_of(&sh, 1);
    assert_eq!(c.len(), 1);
    assert_ne!(c[0].id, 10);
    assert!(track(&sh, 1).effects.iter().all(|e| e.bypassed));
    assert!(!track(&sh, 1).is_frozen());
    assert!(sh.app.undo());
    sh.pump(Some(Duration::ZERO));
    assert_eq!(
        clips_of(&sh, 1).iter().map(|c| c.id).collect::<Vec<_>>(),
        [10]
    );
    assert!(track(&sh, 1).effects.iter().all(|e| !e.bypassed));
}

fn track_id(sh: &StudioShell, name: &str) -> i64 {
    sh.project()
        .unwrap()
        .tracks
        .iter()
        .find(|t| t.name == name)
        .unwrap()
        .id
}

#[test]
fn an_armed_track_and_an_empty_track_are_refused_with_a_reason() {
    let mut sh = shell("refuse");
    sh.app.studio.tracks[0].header.armed = true;
    run(&mut sh, R::Freeze(1));
    assert!(!track(&sh, 1).is_frozen());
    assert!(
        sh.app.studio.status_message.contains("Disarm"),
        "{}",
        sh.app.studio.status_message
    );
    run(&mut sh, R::Freeze(2));
    assert!(sh.app.studio.status_message.contains("Only audio and MIDI"));
}

#[test]
fn a_frozen_track_cannot_be_armed_and_its_takes_are_skipped() {
    // ME-3: arming is refused with the frozen message (disarming stays possible); a take for a frozen track is dropped
    let mut sh = shell("arm");
    run(&mut sh, R::Freeze(1));
    assert!(track(&sh, 1).is_frozen());
    let mut refused = false;
    'scan: for y in (160..215).step_by(3) {
        for x in (0..560).step_by(3) {
            sh.app.studio.status_message.clear();
            sh.app.mouse_down(x as f32, y as f32);
            sh.app.mouse_up_at(Some((x as f32, y as f32)));
            assert!(!sh.app.studio.tracks[0].header.armed, "armed at {x},{y}");
            if sh.app.studio.status_message.contains("is frozen") {
                refused = true;
                break 'scan;
            }
        }
    }
    assert!(refused, "the arm button answered with the frozen message");
    // the model side: no clip is added to a frozen track
    let mut p = sh.project().unwrap().clone();
    let before = p.clips.len();
    let take = yamaar_model::recorded::RecordedTake {
        track_id: 1,
        start_beats: 8.0,
        length_beats: 2.0,
        path: "/nonexistent/take.wav".into(),
        channels: 2,
        sample_rate: 48000.0,
        duration_seconds: 1.0,
        offset_seconds: 0.0,
    };
    let added = yamaar_model::recorded::add_recorded_takes(&mut p, &[take]);
    assert!(added.is_empty());
    assert_eq!(p.clips.len(), before);
}
