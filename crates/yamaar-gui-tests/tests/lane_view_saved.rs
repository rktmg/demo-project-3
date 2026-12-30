//! Which automation lane a track shows is saved with the project (checkpoint 08ci): `showAutomation`, `automationLane`,
//! `automationSendId`, `automationEffectId / Param`, read back on load and dropped to volume when the send / effect is gone.
//! AUTOMATED round trips through `project_view` (no window).

use yamaar_app::project_view::{apply_ui_to_project, studio_from_project};
use yamaar_model::{EffectKind, Project};
use yamaar_ui::studio::AutoParam;

/// A template project with a track that has a send and one that has an insert (found, not assumed).
fn project() -> (Project, usize, usize) {
    for name in yamaar_app::templates::NAMES {
        let p = yamaar_app::templates::build(name, 120.0, 4);
        let send = p.tracks.iter().position(|t| !t.sends.is_empty());
        let fx = p
            .tracks
            .iter()
            .position(|t| t.effects.iter().any(|e| e.kind != EffectKind::Synth));
        if let (Some(s), Some(f)) = (send, fx) {
            return (p, s, f);
        }
    }
    panic!("no template has a send and an insert");
}

/// Show `param` under track `idx` (index in the model's track list = the UI row), save, reload.
fn round_trip(p: &mut Project, idx: usize, param: AutoParam) -> AutoParam {
    let mut st = studio_from_project(p);
    st.tracks[idx].lane.show_automation = true;
    st.tracks[idx].lane.param = param;
    assert!(
        apply_ui_to_project(&st, p),
        "the change reaches the project"
    );
    let back = studio_from_project(p);
    assert!(back.tracks[idx].lane.show_automation);
    back.tracks[idx].lane.param
}

#[test]
fn pan_send_and_effect_lanes_survive_a_save() {
    let (mut p, s, f) = project();
    assert_eq!(round_trip(&mut p, s, AutoParam::Pan), AutoParam::Pan);
    let id = p.tracks[s].sends[0].id;
    assert_eq!(
        round_trip(&mut p, s, AutoParam::Send(id)),
        AutoParam::Send(id)
    );
    let want = AutoParam::Effect { slot: 0, param: 1 };
    assert_eq!(round_trip(&mut p, f, want), want);
}

#[test]
fn the_keys_are_the_originals() {
    let (mut p, s, _) = project();
    round_trip(&mut p, s, AutoParam::Pan);
    let raw = &p.tracks[s].raw;
    assert_eq!(
        raw.get("showAutomation").and_then(|v| v.as_bool()),
        Some(true)
    );
    assert_eq!(
        raw.get("automationLane").and_then(|v| v.as_str()),
        Some("pan")
    );
}

#[test]
fn a_lane_of_a_missing_send_or_effect_shows_volume() {
    let (mut p, s, f) = project();
    let id = p.tracks[s].sends[0].id;
    round_trip(&mut p, s, AutoParam::Send(id));
    round_trip(&mut p, f, AutoParam::Effect { slot: 0, param: 1 });
    // the send and the inserts are removed behind the lane's back
    p.tracks[s].sends.clear();
    p.tracks[f].effects.retain(|e| e.kind == EffectKind::Synth);
    let st = studio_from_project(&p);
    assert_eq!(st.tracks[s].lane.param, AutoParam::Volume);
    assert_eq!(st.tracks[f].lane.param, AutoParam::Volume);
}

#[test]
fn an_untouched_project_gets_no_new_keys() {
    let (mut p, s, _) = project();
    let st = studio_from_project(&p);
    apply_ui_to_project(&st, &mut p);
    assert!(p.tracks[s].raw.get("showAutomation").is_none());
    assert!(p.tracks[s].raw.get("automationLane").is_none());
}
