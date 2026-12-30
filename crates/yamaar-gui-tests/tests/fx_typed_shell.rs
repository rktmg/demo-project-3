//! Insert effects through the real shell are typed project commands (ADR-0008, family 5): one command and one exact undo step
//! per action, and the project (not the view) holds the result. AUTOMATED headless tests.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Project, Track, TrackKind};

fn shell() -> StudioShell {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-fxt-{}-{}",
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let mut p = Project::new("fx", "Fx");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.mouse_down(yamaar_ui::studio::side_w() + 30.0, 150.0);
    sh.app
        .mouse_up_at(Some((yamaar_ui::studio::side_w() + 30.0, 150.0)));
    sh.app.clear_history();
    sh
}

fn typed(sh: &StudioShell) -> u64 {
    sh.app.manager.as_ref().unwrap().typed_count()
}
fn project(sh: &mut StudioShell) -> Project {
    sh.pump(Some(Duration::ZERO));
    sh.project().unwrap().clone()
}

#[test]
fn add_menu_move_bypass_power_and_remove_are_typed_with_exact_undo() {
    let mut sh = shell();
    let start = project(&mut sh);
    let t0 = typed(&sh);
    sh.app.add_builtin_insert(0, "eq").unwrap();
    sh.app.add_builtin_insert(0, "reverb").unwrap();
    assert_eq!(typed(&sh), t0 + 2, "each add is one typed command");
    let two = project(&mut sh);
    let tags: Vec<_> = two.tracks[0]
        .effects
        .iter()
        .map(|e| e.kind.tag().to_string())
        .collect();
    assert_eq!(tags, ["eq", "reverb"]);
    for (id, what) in [(3u32, "up"), (4, "down"), (1, "bypass"), (5, "power")] {
        let before = project(&mut sh);
        let n0 = typed(&sh);
        // "up" on slot 1, "down" on slot 0 (after the up they swap back); bypass / power on slot 0
        let slot = if id == 3 { 1 } else { 0 };
        sh.app.choose_insert_menu(0, slot, id);
        assert_eq!(typed(&sh), n0 + 1, "{what} is one typed command");
        let after = project(&mut sh);
        assert_ne!(after, before, "{what} changed the project");
        assert!(sh.app.undo());
        assert_eq!(
            project(&mut sh),
            before,
            "{what}: undo returns the exact project"
        );
        assert!(sh.app.redo());
        assert_eq!(project(&mut sh), after, "{what}: redo returns it");
        assert!(sh.app.undo());
    }
    let n0 = typed(&sh);
    sh.app.choose_insert_menu(0, 0, 2);
    assert_eq!(typed(&sh), n0 + 1);
    assert_eq!(project(&mut sh).tracks[0].effects.len(), 1);
    assert!(sh.app.undo());
    assert!(sh.app.undo());
    assert!(sh.app.undo());
    assert_eq!(project(&mut sh), start, "all undone: the exact start");
}

#[test]
fn a_knob_move_is_a_typed_set_effect_with_one_exact_undo_step_and_bad_values_are_clamped_by_the_view_never_stored(
) {
    let mut sh = shell();
    sh.app.add_builtin_insert(0, "compressor").unwrap();
    let before = project(&mut sh);
    let t0 = typed(&sh);
    assert!(sh.app.set_insert_param(0, 0, 1, 0.8));
    assert_eq!(typed(&sh), t0 + 1);
    let after = project(&mut sh);
    assert!(
        (after.tracks[0].effects[0].params[1] - 0.8).abs() < 1e-6,
        "the project holds the value"
    );
    assert_ne!(after, before);
    assert!(sh.app.undo());
    assert_eq!(project(&mut sh), before, "undo returns the exact project");
    assert!(sh.app.redo());
    assert_eq!(project(&mut sh), after);
    // an out-of-range value never reaches the file: the view clamps it to 0..1 before the command
    assert!(sh.app.set_insert_param(0, 0, 1, 7.0));
    let p = project(&mut sh);
    assert!(p.tracks[0].effects[0]
        .params
        .iter()
        .all(|v| (0.0..=1.0).contains(v)));
}

#[test]
fn automation_lane_edits_reach_the_project_only_as_checked_set_automation_commands() {
    use yamaar_ui::studio::AutoPoint;
    let mut sh = shell();
    sh.app.add_builtin_insert(0, "reverb").unwrap();
    // an existing point with a smooth curve
    sh.app.edit_project(|p| {
        let mut o = yamaar_core::Obj::new();
        o.set("beat", yamaar_core::Value::Num(2.0));
        o.set("value", yamaar_core::Value::Num(0.25));
        o.set("curve", yamaar_core::Value::Str("smooth".into()));
        p.tracks[0].raw.set(
            "automation",
            yamaar_core::Value::Arr(vec![yamaar_core::Value::Obj(o)]),
        );
    });
    let before = project(&mut sh);
    let t0 = typed(&sh);
    // an editing site leaves a lane that is not valid: out of range, negative beat, two points at one beat
    sh.app.remember_for_undo();
    sh.app.studio.tracks[0].lane.volume = vec![
        AutoPoint {
            beat: 4.0,
            value: 9.0,
        },
        AutoPoint {
            beat: 2.0,
            value: 0.5,
        },
        AutoPoint {
            beat: -3.0,
            value: 0.1,
        },
        AutoPoint {
            beat: 4.0,
            value: 0.75,
        },
    ];
    sh.app.sync_to_model();
    assert!(typed(&sh) > t0, "the change went through a typed command");
    let after = project(&mut sh);
    let lane = after.tracks[0]
        .raw
        .get("automation")
        .and_then(|v| v.as_arr())
        .unwrap();
    let beats: Vec<f64> = lane
        .iter()
        .map(|o| o.as_obj().unwrap().get("beat").unwrap().f64_or(-1.0))
        .collect();
    let vals: Vec<f64> = lane
        .iter()
        .map(|o| o.as_obj().unwrap().get("value").unwrap().f64_or(-1.0))
        .collect();
    assert_eq!(
        beats,
        [0.0, 2.0, 4.0],
        "negative beat clamped, sorted, one point per beat"
    );
    assert!(
        vals.iter().all(|v| (0.0..=1.0).contains(v)),
        "values 0..1: {vals:?}"
    );
    assert_eq!(
        lane[1]
            .as_obj()
            .unwrap()
            .get("curve")
            .and_then(|v| v.as_str()),
        Some("smooth"),
        "the point that kept its beat kept its curve"
    );
    assert_eq!(
        sh.app.studio.tracks[0].lane.volume.len(),
        3,
        "the lane shows what the project holds"
    );
    assert!(sh.app.undo());
    assert_eq!(project(&mut sh), before, "undo returns the exact project");
    assert!(sh.app.redo());
    assert_eq!(project(&mut sh), after);
}

fn plugin_effect(id: i64, name: &str, instrument: bool) -> yamaar_model::Effect {
    let mut e = yamaar_model::Effect::new(id, yamaar_model::EffectKind::Plugin, Vec::new());
    e.name = name.to_string();
    let mut o = yamaar_core::Obj::new();
    o.set(
        "identifier",
        yamaar_core::Value::Str(format!("VST3-{name}-00112233445566778899AABBCCDDEEFF")),
    );
    o.set("description", yamaar_core::Value::Str(name.to_string()));
    o.set("instrument", yamaar_core::Value::Bool(instrument));
    e.raw.set("plugin", yamaar_core::Value::Obj(o));
    e
}

fn view(name: &str, instrument: bool) -> yamaar_ui::studio::HostedView {
    yamaar_ui::studio::HostedView {
        effect_id: 0,
        uid: "00112233445566778899AABBCCDDEEFF".into(),
        name: name.into(),
        vendor: String::new(),
        instrument,
        format: "VST3".into(),
        problem: String::new(),
        latency_frames: None,
        latency_rate: 0,
        has_key: false,
        params: Vec::new(),
    }
}

#[test]
fn a_hosted_plugin_is_added_and_removed_as_typed_commands_with_exact_undo() {
    let mut sh = shell();
    let start = project(&mut sh);
    let t0 = typed(&sh);
    let id = sh
        .app
        .add_hosted_insert_with(0, view("Gain", false), |id| {
            Ok(plugin_effect(id, "Gain", false))
        })
        .unwrap();
    assert_eq!(
        typed(&sh),
        t0 + 1,
        "adding a hosted plug-in is ONE typed command"
    );
    let added = project(&mut sh);
    assert_eq!(added.tracks[0].effects.len(), 1);
    assert_eq!(added.tracks[0].effects[0].id, id);
    assert_eq!(sh.app.studio.tracks[0].lane.inserts.len(), 1);
    sh.app.choose_insert_menu(0, 0, 2); // Remove
    assert_eq!(typed(&sh), t0 + 2, "removing it is ONE typed command");
    assert!(project(&mut sh).tracks[0].effects.is_empty());
    assert!(sh.app.undo());
    assert_eq!(
        project(&mut sh),
        added,
        "undo of the removal restores the plug-in exactly"
    );
    assert!(sh.app.undo());
    assert_eq!(
        project(&mut sh),
        start,
        "undo of the add gives back the exact project"
    );
    assert!(sh.app.redo());
    assert_eq!(project(&mut sh), added);
}

#[test]
fn a_refused_hosted_add_changes_nothing_and_says_why() {
    let mut sh = shell();
    let start = project(&mut sh);
    // the gate (the scan list) refuses: nothing is added, no command is run
    let t0 = typed(&sh);
    let r = sh.app.add_hosted_insert_with(0, view("Gone", false), |_| {
        Err("not in the scan list".into())
    });
    assert_eq!(r, Err("not in the scan list".to_string()));
    // an instrument on an Audio track is refused by the project
    let r = sh.app.add_hosted_insert_with(0, view("Synth", true), |id| {
        Ok(plugin_effect(id, "Synth", true))
    });
    assert!(r.unwrap_err().contains("MIDI track"));
    assert_eq!(typed(&sh), t0);
    assert_eq!(project(&mut sh), start);
}
