//! Mixer and effect drags through the real shell: faders, pans, send levels, effect knobs, EQ nodes, plug-in sliders, the
//! Insert selector and the track height edge. While one is held, Undo / Redo / Delete / Cut / Paste / Duplicate / Split
//! change nothing; a finished drag is one undo step with exact undo and redo; an interrupted one keeps what it did as one
//! step; and no drag makes the history fall back to whole-project deltas. Studio Mode and Beat Lab Mode. AUTOMATED
//! headless tests.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_model::{Clip, Effect, EffectKind, Project, Track, TrackKind};
use yamaar_ui::app::AppKey;
use yamaar_ui::appmenu::cmd;

use yamaar_ui::mixer::{strip_geometry, StripGeometry, SCROLL_H, STRIP_W};
use yamaar_ui::studio;

type At = (f32, f32);

const KEYS: [AppKey; 8] = [
    AppKey::Undo,
    AppKey::Redo,
    AppKey::Delete,
    AppKey::Backspace,
    AppKey::Cut,
    AppKey::Paste,
    AppKey::Duplicate,
    AppKey::Split,
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Control {
    Fader,
    Pan,
    Send,
    Knob,
    EqNode,
    Height,
    InsertFader,
    InsertPan,
    ClipInsert,
    RackInsert,
}
use Control as C;

const STUDIO: [Control; 6] = [C::Fader, C::Pan, C::Send, C::Knob, C::EqNode, C::Height];
/// (the effect editor, with its knobs and EQ nodes, is a Studio Mode page only)
const ALL_INSERTS: [Control; 4] = [C::InsertFader, C::InsertPan, C::ClipInsert, C::RackInsert];

fn pump(sh: &mut StudioShell) {
    sh.pump(Some(Duration::ZERO));
}

fn project(rack: bool) -> Project {
    if rack {
        return yamaar_app::templates::build("Beat Making", 120.0, 4);
    }
    let mut p = Project::new("md", "MixerDrag");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    let mut t = Track::new(1, "Vox", TrackKind::Audio);
    t.effects
        .push(Effect::new(5, EffectKind::Compressor, vec![0.5; 8]));
    t.effects
        .push(Effect::new(6, EffectKind::Equalizer, vec![0.5; 9]));
    p.tracks = vec![
        t,
        Track::new(3, "Return A", TrackKind::Return),
        Track::new(2, "Master", TrackKind::Master),
    ];
    p.clips.push(Clip::new_audio(30, 1, "", 0.0, 8.0));
    p.clips.push(Clip::new_audio(31, 1, "", 9.0, 4.0));
    p
}

fn open(name: &str, control: Control, all_inserts: bool) -> StudioShell {
    studio::set_side_width(325.0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-mixdrag-{name}-{control:?}-{all_inserts}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("song.json");
    let p = project(control == C::RackInsert);
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    pump(&mut sh);
    sh.app.clear_history();
    if all_inserts {
        sh.app
            .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
        pump(&mut sh);
    }
    let _ = std::fs::remove_dir_all(&dir);
    sh
}

/// The saved text without the lines the writer adds once Beat Lab lane data exists (they are not part of an edit).
fn text(sh: &StudioShell) -> String {
    yamaar_project::write_project_string(sh.project().unwrap())
        .lines()
        .filter(|l| {
            let l = l.trim_start();
            !l.starts_with("\"version\"") && !l.starts_with("\"lane\"")
        })
        .map(|l| l.trim_end_matches(','))
        .collect::<Vec<_>>()
        .join("\n")
}

fn depth(sh: &StudioShell) -> usize {
    sh.app.manager.as_ref().unwrap().depth()
}

fn form(sh: &StudioShell) -> (usize, u64) {
    sh.app.manager.as_ref().unwrap().history_form()
}

fn centre(r: Rect) -> At {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn click(sh: &mut StudioShell, at: At) {
    sh.app.mouse_down(at.0, at.1);
    sh.app.mouse_up_at(Some(at));
    pump(sh);
}

fn strip(sh: &StudioShell, pick: impl Fn(&StripGeometry) -> Rect) -> Rect {
    let a = studio::lower_zone_rect();
    let (s, h) = if sh.app.studio.all_inserts {
        (
            studio::insert_strip(&sh.app.studio, 1),
            studio::vh() - 24.0 - studio::mixer_y() - SCROLL_H,
        )
    } else {
        (
            studio::mixer_strips(&sh.app.studio).0[0].clone(),
            studio::vh() - 24.0 - studio::mixer_y(),
        )
    };
    let r = pick(&strip_geometry(STRIP_W, h, &s));
    Rect::new(a.x + r.x, studio::mixer_y() + r.y, r.w, r.h)
}

fn sends_row() -> At {
    (
        studio::side_w() + 40.0,
        studio::mixer_y() + yamaar_ui::mixer::EFFECTS_BOTTOM + 8.0,
    )
}

/// Opens the effect editor of the first track's insert `slot`: the zone and the editor's rectangle in it.
fn editor(sh: &mut StudioShell, slot: usize) -> (Rect, Rect) {
    if !sh.app.studio.all_inserts {
        click(sh, (studio::side_w() + 30.0, 150.0));
    }
    for (k, t) in sh.app.studio.tracks.iter_mut().enumerate() {
        t.header.selected = k == 0;
    }
    sh.app.studio.open_page = 3;
    sh.app.studio.plugin_sel = slot;
    pump(sh);
    let z = studio::lower_zone_rect();
    (z, yamaar_ui::plugins::editor_rect(z.w, z.h))
}

/// Whatever has to happen once before the control can be dragged.
fn prepare(sh: &mut StudioShell, control: Control) {
    match control {
        C::Send => {
            click(sh, sends_row());
            let (l, _) = sh.app.sends_panel_view().expect("the editor is open");
            click(sh, centre(l.add.unwrap()));
            let entry = sh
                .app
                .menu_entries()
                .into_iter()
                .find(|e| e.0 == "Send to Return A")
                .expect("the return is offered");
            click(sh, centre(entry.2));
        }
        C::ClipInsert => {
            for c in sh.app.studio.clips.iter_mut() {
                c.selected = c.id == 30;
            }
            sh.app.studio.open_page = 4;
            pump(sh);
        }
        C::RackInsert => {
            sh.app.studio.open_page = 5;
            pump(sh);
        }
        _ => {}
    }
    sh.app.clear_history();
}

/// Where to press the control as it is now, and a movement that changes it (`back` moves the other way).
fn grip(sh: &mut StudioShell, control: Control, back: bool) -> (At, At) {
    let sign = if back { -1.0 } else { 1.0 };
    let z = studio::lower_zone_rect();
    match control {
        C::Fader | C::InsertFader => {
            let f = strip(sh, |g| g.fader);
            let y = if back { 0.3 } else { 0.7 };
            ((f.x + f.w / 2.0, f.y + f.h * y), (0.0, -sign * f.h * 0.3))
        }
        C::Pan | C::InsertPan => (centre(strip(sh, |g| g.pan)), (sign * 30.0, 0.0)),
        C::Send => {
            if sh.app.sends_panel_view().is_none() {
                click(sh, sends_row());
            }
            let l = sh.app.sends_panel_view().unwrap().0.rows[0].level;
            let x = if back { 0.3 } else { 0.8 };
            ((l.x + l.w * x, l.y + 12.0), (-sign * l.w * 0.4, 0.0))
        }
        C::Knob => {
            let (z, er) = editor(sh, 0);
            let k = yamaar_ui::fxeditor::editor_layout(er, "compressor", 0).knobs[0].1;
            (
                (z.x + k.x + k.w / 2.0, z.y + k.y + k.h / 2.0),
                (0.0, -sign * 40.0),
            )
        }
        C::EqNode => {
            let (z, er) = editor(sh, 1);
            let g = yamaar_ui::fxeditor::editor_layout(er, "eq", 0).graph;
            let graph = Rect::new(z.x + g.x, z.y + g.y, g.w, g.h);
            let params = sh.app.studio.tracks[0].lane.params_of(1);
            let n = yamaar_ui::fxeditor::eq_node(graph, &params, 0);
            ((n.x, n.y), (sign * 60.0, -sign * 30.0))
        }
        C::Height => {
            let h = sh.app.studio.tracks[0].height;
            (
                (studio::side_w() + 40.0, 144.0 + h - 2.0),
                (0.0, sign * 30.0),
            )
        }
        C::ClipInsert => {
            let r = studio::audio_editor_state(&sh.app.studio)
                .insert_rect()
                .expect("the selector is shown");
            (
                (z.x + r.x + r.w / 2.0, z.y + r.y + r.h / 2.0),
                (0.0, -sign * 24.0),
            )
        }
        C::RackInsert => {
            let r = yamaar_ui::beatstation::insert_selector(0);
            (
                (z.x + r.x + r.w / 2.0, z.y + r.y + r.h / 2.0),
                (0.0, -sign * 24.0),
            )
        }
    }
}

fn step_to(sh: &mut StudioShell, from: At, by: At, k: u32) {
    sh.app.mouse_drag(
        from.0 + by.0 * k as f32 / 6.0,
        from.1 + by.1 * k as f32 / 6.0,
    );
    pump(sh);
}

fn release(sh: &mut StudioShell, from: At, by: At) {
    sh.app.mouse_up_at(Some((from.0 + by.0, from.1 + by.1)));
    pump(sh);
}

fn drag(sh: &mut StudioShell, control: Control, back: bool) {
    let (from, by) = grip(sh, control, back);
    sh.app.mouse_down(from.0, from.1);
    pump(sh);
    for k in 1..=6 {
        step_to(sh, from, by, k);
    }
    release(sh, from, by);
}

/// Every editing shortcut and Edit menu command, which a held drag must refuse.
fn refused(sh: &mut StudioShell, label: &str) {
    let (before, n, clips) = (text(sh), depth(sh), sh.app.studio.clips.len());
    for key in KEYS {
        assert!(!sh.app.key(key), "{label}: {key:?} was taken");
        pump(sh);
    }
    for id in [
        cmd::EDIT_UNDO,
        cmd::EDIT_REDO,
        cmd::EDIT_DELETE,
        cmd::EDIT_DUPLICATE,
        cmd::EDIT_SPLIT,
    ] {
        sh.app.menu_command(id);
        pump(sh);
    }
    assert!(!sh.app.undo() && !sh.app.redo(), "{label}: undo / redo");
    assert_eq!(depth(sh), n, "{label}: history");
    assert_eq!(sh.app.studio.clips.len(), clips, "{label}: clips");
    assert!(text(sh) == before, "{label}: the project changed");
}

/// A rig with an earlier edit, so there is something a wrong Undo could take.
fn rig(name: &str, control: Control, all_inserts: bool) -> StudioShell {
    let mut sh = open(name, control, all_inserts);
    prepare(&mut sh, control);
    let _ = grip(&mut sh, control, false);
    sh.app.remember_for_undo();
    sh.app.studio.tracks[0].header.mute = true;
    pump(&mut sh);
    if let Some(c) = sh.app.studio.clips.first_mut() {
        c.selected = true;
    }
    sh
}

fn exact_round_trip(sh: &mut StudioShell, before: &str, after: &str, label: &str) {
    assert!(sh.app.undo(), "{label}: undo");
    pump(sh);
    assert!(text(sh) == before, "{label}: undo is exact");
    assert!(sh.app.redo(), "{label}: redo");
    pump(sh);
    assert!(text(sh) == after, "{label}: redo is exact");
}

fn each(all_inserts: bool, f: impl Fn(Control, bool)) {
    let controls: &[Control] = if all_inserts { &ALL_INSERTS } else { &STUDIO };
    for &control in controls {
        f(control, all_inserts);
    }
}

fn one_step_and_saved_flag(control: Control, all_inserts: bool) {
    let label = format!("{control:?} all_inserts={all_inserts}");
    let mut sh = rig("one", control, all_inserts);
    sh.app.mark_saved();
    let (before, n) = (text(&sh), depth(&sh));
    drag(&mut sh, control, false);
    let after = text(&sh);
    assert!(after != before, "{label}: the drag changed the project");
    assert_eq!(depth(&sh), n + 1, "{label}: one step");
    assert!(sh.app.has_unsaved_changes(), "{label}: unsaved");
    assert!(sh.app.undo());
    pump(&mut sh);
    assert!(text(&sh) == before, "{label}: undo is exact");
    assert!(!sh.app.has_unsaved_changes(), "{label}: back at the save");
    assert!(sh.app.redo());
    pump(&mut sh);
    assert!(text(&sh) == after, "{label}: redo is exact");
    assert!(sh.app.has_unsaved_changes(), "{label}: unsaved again");
    assert_eq!(form(&sh).1, 0, "{label}: no history conversion");
}

#[test]
fn studio_a_drag_is_one_exact_step() {
    each(false, one_step_and_saved_flag);
}

#[test]
fn all_inserts_a_drag_is_one_exact_step() {
    each(true, one_step_and_saved_flag);
}

fn keys_during(control: Control, all_inserts: bool) {
    let label = format!("{control:?} all_inserts={all_inserts}");
    // the same drag left alone, to compare with
    let mut plain = rig("plain", control, all_inserts);
    drag(&mut plain, control, false);
    let expected = text(&plain);

    let mut sh = rig("keys", control, all_inserts);
    let (before, n) = (text(&sh), depth(&sh));
    let (from, by) = grip(&mut sh, control, false);
    sh.app.mouse_down(from.0, from.1);
    pump(&mut sh);
    refused(&mut sh, &format!("{label}: at the press"));
    for k in 1..=6 {
        step_to(&mut sh, from, by, k);
        refused(&mut sh, &format!("{label}: movement {k}"));
    }
    release(&mut sh, from, by);
    let after = text(&sh);
    assert!(after == expected, "{label}: the keys changed the result");
    assert_eq!(depth(&sh), n + 1, "{label}: one step");
    exact_round_trip(&mut sh, &before, &after, &label);
    assert_eq!(form(&sh).1, 0, "{label}: no history conversion");
}

#[test]
fn studio_editing_shortcuts_wait_while_a_control_is_held() {
    each(false, keys_during);
}

#[test]
fn all_inserts_editing_shortcuts_wait_while_a_control_is_held() {
    each(true, keys_during);
}

/// The release never arrives: the next press ends the drag, which keeps what it did as one step.
fn interrupted(control: Control, all_inserts: bool) {
    let label = format!("{control:?} all_inserts={all_inserts}");
    let mut sh = rig("lost", control, all_inserts);
    let (before, n) = (text(&sh), depth(&sh));
    let (from, by) = grip(&mut sh, control, false);
    sh.app.mouse_down(from.0, from.1);
    pump(&mut sh);
    for k in 1..=3 {
        step_to(&mut sh, from, by, k);
    }
    let held = text(&sh);
    sh.app.release_abandoned_drag();
    pump(&mut sh);
    // a movement that arrives after it changes nothing
    step_to(&mut sh, from, by, 6);
    let after = text(&sh);
    assert!(after == held, "{label}: the drag had ended");
    assert!(after != before, "{label}: what it did is kept");
    assert_eq!(depth(&sh), n + 1, "{label}: one step");
    exact_round_trip(&mut sh, &before, &after, &label);
    // and the next drag is its own step
    drag(&mut sh, control, true);
    let second = text(&sh);
    assert_eq!(depth(&sh), n + 2, "{label}: a step of its own");
    exact_round_trip(&mut sh, &after, &second, &label);
}

#[test]
fn studio_an_interrupted_drag_is_one_step() {
    each(false, interrupted);
}

#[test]
fn all_inserts_an_interrupted_drag_is_one_step() {
    each(true, interrupted);
}

fn consecutive(control: Control, all_inserts: bool) {
    let label = format!("{control:?} all_inserts={all_inserts}");
    let mut sh = rig("two", control, all_inserts);
    let n = depth(&sh);
    let mut states = vec![text(&sh)];
    for back in [false, true, false] {
        drag(&mut sh, control, back);
        states.push(text(&sh));
    }
    assert_eq!(depth(&sh), n + 3, "{label}: three steps");
    for want in states.iter().rev().skip(1) {
        assert!(sh.app.undo());
        pump(&mut sh);
        assert!(text(&sh) == *want, "{label}: undo");
    }
    for want in states.iter().skip(1) {
        assert!(sh.app.redo());
        pump(&mut sh);
        assert!(text(&sh) == *want, "{label}: redo");
    }
    assert_eq!(form(&sh).1, 0, "{label}: no history conversion");
}

#[test]
fn studio_consecutive_drags_stay_apart() {
    each(false, consecutive);
}

#[test]
fn all_inserts_consecutive_drags_stay_apart() {
    each(true, consecutive);
}

/// Saving while the control is held: what the drag does afterwards is not in the save.
fn save_during(control: Control, all_inserts: bool) {
    let label = format!("{control:?} all_inserts={all_inserts}");
    let mut sh = rig("save", control, all_inserts);
    let (from, by) = grip(&mut sh, control, false);
    sh.app.mouse_down(from.0, from.1);
    pump(&mut sh);
    for k in 1..=3 {
        step_to(&mut sh, from, by, k);
    }
    sh.app.mark_saved();
    let saved = text(&sh);
    for k in 4..=6 {
        step_to(&mut sh, from, by, k);
    }
    release(&mut sh, from, by);
    if text(&sh) != saved {
        assert!(sh.app.has_unsaved_changes(), "{label}: changes are hidden");
    }
}

#[test]
fn studio_a_save_during_a_drag_leaves_the_rest_unsaved() {
    each(false, save_during);
}

#[test]
fn all_inserts_a_save_during_a_drag_leaves_the_rest_unsaved() {
    each(true, save_during);
}

/// Random drags with random movements and refused shortcuts between them, then all the way back and forward.
fn randomized(all_inserts: bool, controls: &[Control], seed: u64) {
    let mut state = seed;
    let mut rand = move |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % n
    };
    let mut sh = open(&format!("rand{seed}"), controls[0], all_inserts);
    for c in controls {
        prepare(&mut sh, *c);
    }
    sh.app.clear_history();
    let mut states = vec![text(&sh)];
    for round in 0..24 {
        let control = controls[rand(controls.len() as u64) as usize];
        if control == C::ClipInsert {
            prepare_keeping_history(&mut sh);
        }
        if matches!(
            control,
            C::Fader | C::Pan | C::Send | C::InsertFader | C::InsertPan
        ) {
            sh.app.studio.open_page = 0;
        }
        // a selector drag that ended where it began opened its menu: close it
        sh.app.key(AppKey::Escape);
        pump(&mut sh);
        let n = depth(&sh);
        let (from, by) = grip(&mut sh, control, rand(2) == 0);
        sh.app.mouse_down(from.0, from.1);
        pump(&mut sh);
        for _ in 0..1 + rand(8) {
            // anywhere on the way, past it, or back behind the start; sometimes several movements between two frames
            let t = (rand(161) as f32 - 40.0) / 100.0;
            sh.app.mouse_drag(from.0 + by.0 * t, from.1 + by.1 * t);
            if rand(3) != 0 {
                pump(&mut sh);
            }
            if rand(5) == 0 {
                let key = KEYS[rand(KEYS.len() as u64) as usize];
                assert!(
                    !sh.app.key(key),
                    "seed {seed} round {round} {control:?}: {key:?}"
                );
            }
        }
        release(&mut sh, from, by);
        let added = depth(&sh) - n;
        assert!(added <= 1, "seed {seed} round {round} {control:?}: {added}");
        if added == 1 {
            states.push(text(&sh));
        } else {
            assert!(
                text(&sh) == *states.last().unwrap(),
                "seed {seed} round {round} {control:?}: a change with no step"
            );
        }
    }
    assert!(states.len() > 8, "seed {seed}: {}", states.len());
    for (k, want) in states.iter().enumerate().rev().skip(1) {
        assert!(sh.app.undo());
        pump(&mut sh);
        assert!(text(&sh) == *want, "seed {seed}: undo to {k}");
    }
    for (k, want) in states.iter().enumerate().skip(1) {
        assert!(sh.app.redo());
        pump(&mut sh);
        assert!(text(&sh) == *want, "seed {seed}: redo to {k}");
    }
    assert_eq!(form(&sh).1, 0, "seed {seed}: no history conversion");
}

fn prepare_keeping_history(sh: &mut StudioShell) {
    for c in sh.app.studio.clips.iter_mut() {
        c.selected = c.id == 30;
    }
    sh.app.studio.open_page = 4;
    pump(sh);
}

#[test]
fn studio_random_control_drags_undo_and_redo_exactly() {
    for seed in 1..=4 {
        randomized(false, &[C::Fader, C::Pan, C::Knob, C::EqNode], seed * 7919);
    }
}

#[test]
fn all_inserts_random_control_drags_undo_and_redo_exactly() {
    for seed in 1..=4 {
        randomized(
            true,
            &[C::InsertFader, C::InsertPan, C::ClipInsert],
            seed * 104_729,
        );
    }
}

/// A plug-in's parameter lives in the plug-in, not in the undo history; its slider still holds off the shortcuts, so an
/// Undo cannot remove or replace the plug-in under the pointer.
#[test]
fn a_plugin_slider_holds_off_the_shortcuts() {
    let mut sh = open("hosted", C::Fader, false);
    let view = yamaar_ui::studio::HostedView {
        effect_id: 0,
        uid: "00112233445566778899AABBCCDDEEFF".into(),
        name: "Gain".into(),
        vendor: String::new(),
        instrument: false,
        format: "VST3".into(),
        problem: String::new(),
        latency_frames: None,
        latency_rate: 0,
        has_key: false,
        params: Vec::new(),
    };
    sh.app
        .add_hosted_insert_with(0, view, |id| {
            let mut e = Effect::new(id, EffectKind::Plugin, Vec::new());
            e.name = "Gain".into();
            let mut o = yamaar_core::Obj::new();
            o.set(
                "identifier",
                yamaar_core::Value::Str("VST3-Gain-00112233445566778899AABBCCDDEEFF".into()),
            );
            o.set("description", yamaar_core::Value::Str("Gain".into()));
            o.set("instrument", yamaar_core::Value::Bool(false));
            e.raw.set("plugin", yamaar_core::Value::Obj(o));
            Ok(e)
        })
        .unwrap();
    pump(&mut sh);
    let (z, er) = editor(&mut sh, 2);
    sh.app.studio.tracks[0].lane.hosted[0].params = vec![yamaar_ui::hostparams::HostedParam {
        id: 7,
        name: "Gain".into(),
        units: String::new(),
        value: 0.5,
        default: 0.5,
        steps: 0,
        program: false,
        text: String::new(),
        names: Vec::new(),
    }];
    pump(&mut sh);
    let row = yamaar_ui::hostparams::rows(er, 0, 1)[0];
    let from = (
        z.x + row.track.x + row.track.w * 0.2,
        z.y + row.track.y + 2.0,
    );
    let by = (row.track.w * 0.6, 0.0);
    sh.app.mouse_down(from.0, from.1);
    pump(&mut sh);
    for k in 1..=6 {
        step_to(&mut sh, from, by, k);
        refused(&mut sh, "plug-in slider");
    }
    release(&mut sh, from, by);
    let value = sh.app.studio.tracks[0].lane.hosted[0].params[0].value;
    assert!((value - 0.8).abs() < 0.02, "the slider followed: {value}");
    assert!(sh.app.undo(), "shortcuts work again after the release");
}
