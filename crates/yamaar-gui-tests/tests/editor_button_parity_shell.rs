//! Editor button, View menu, dashboard, clip double-click and Beat Lab lower-strip parity with the original JUCE app
//! (`MainComponent::showEditorTab`, `setEditorHidden`, `ArrangementView` clip double-click and menu, `LowerZone` drag).
//! Each rule here was checked against the original source; headless, real mouse path where the layout allows it.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Clip, ClipKind, Project, Track, TrackKind};
use yamaar_ui::dashboard::DashAction;
use yamaar_ui::studio;

/// A project with one MIDI clip on the "Keys" track, like the control audit's.
fn shell(name: &str) -> StudioShell {
    studio::set_side_width(325.0);
    studio::set_panel_state(studio::PanelState {
        hidden: false,
        full: false,
        floating: false,
        anim: None,
    });
    let dir = std::env::temp_dir().join(format!("yamaar-editorbtn-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let mut p = Project::new("editorbtn", "Editor button");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Keys", TrackKind::Midi),
        Track::new(3, "Master", TrackKind::Master),
    ];
    let mut c = Clip::new_audio(1, 2, "", 0.0, 8.0);
    c.kind = ClipKind::Midi;
    p.clips.push(c);
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.use_config_dir(None);
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    let _ = std::fs::remove_dir_all(&dir);
    sh
}

/// The clip-bar EDITOR button, where the 1480 px layout puts it (as the control audit clicks it).
const EDITOR_BUTTON: (f32, f32) = (1175.0, 103.0);

fn click(sh: &mut StudioShell, at: (f32, f32)) {
    assert!(sh.app.mouse_down(at.0, at.1));
    sh.app.mouse_up_at(Some(at));
}

/// A point on the MIDI clip in the arrangement (the control audit's clip point).
fn on_clip(sh: &StudioShell) -> (f32, f32) {
    let g = studio::nav_geometry();
    (g.hbar.x + 2.0 * sh.app.studio.view.ppb as f32, 238.0)
}

#[test]
fn the_clip_bar_editor_button_toggles_the_panel_and_keeps_the_open_tab_and_clip() {
    let mut sh = shell("toggle");
    sh.app.studio.open_page = 2;
    sh.app.studio.clips[0].selected = false;
    click(&mut sh, EDITOR_BUTTON);
    assert!(sh.app.studio.panel.hidden, "EDITOR hides the open panel");
    assert_eq!(sh.app.studio.open_page, 2, "the open tab is kept");
    assert!(
        !sh.app.studio.clips[0].selected,
        "no clip is opened or selected"
    );
    click(&mut sh, EDITOR_BUTTON);
    assert!(!sh.app.studio.panel.hidden, "EDITOR shows the panel again");
    assert_eq!(sh.app.studio.open_page, 2);
}

#[test]
fn the_view_menu_shows_a_hidden_panel_and_opens_its_tab() {
    use yamaar_ui::appmenu::cmd;
    let mut sh = shell("viewmenu");
    click(&mut sh, EDITOR_BUTTON);
    assert!(sh.app.studio.panel.hidden);
    sh.app.menu_command(cmd::VIEW_MIDI_EDITOR);
    assert!(
        !sh.app.studio.panel.hidden,
        "showEditorTab shows the hidden panel"
    );
    assert_eq!(sh.app.studio.open_page, 2, "the MIDI Editor tab");
}

#[test]
fn dashboard_create_beat_shows_the_panel_on_the_beat_station() {
    let mut sh = shell("beat");
    click(&mut sh, EDITOR_BUTTON);
    sh.app.dashboard_action(DashAction::CreateBeat);
    assert!(!sh.app.studio.panel.hidden);
    assert_eq!(sh.app.studio.open_page, 5, "the Beat Station");
    assert!(sh.app.studio.status_message.starts_with("Beat Station:"));
}

#[test]
fn dashboard_create_midi_and_start_mixing_open_their_tabs_with_the_panel_shown() {
    let mut sh = shell("mixmidi");
    click(&mut sh, EDITOR_BUTTON);
    sh.app.dashboard_action(DashAction::StartMixing);
    assert!(!sh.app.studio.panel.hidden);
    assert_eq!(sh.app.studio.open_page, 0, "Mixer");
    click(&mut sh, EDITOR_BUTTON);
    sh.app.dashboard_action(DashAction::CreateMidi);
    assert!(!sh.app.studio.panel.hidden);
    assert_eq!(sh.app.studio.open_page, 2, "MIDI Editor");
}

#[test]
fn dashboard_start_mastering_opens_the_plugins_tab_not_the_mixer() {
    let mut sh = shell("master");
    sh.app.dashboard_action(DashAction::StartMastering);
    assert_eq!(
        sh.app.studio.open_page, 3,
        "JUCE opens the Plugins tab for mastering"
    );
}

#[test]
fn dashboard_record_arms_the_new_track_and_opens_no_tab() {
    let mut sh = shell("record");
    sh.app.studio.open_page = 2;
    sh.app.dashboard_action(DashAction::RecordAudio);
    assert_eq!(
        sh.app.studio.open_page, 2,
        "JUCE's record opens no editor tab"
    );
    assert!(
        sh.app
            .studio
            .status_message
            .ends_with("is armed. Press Record to start recording."),
        "status: {}",
        sh.app.studio.status_message
    );
}

#[test]
fn double_click_on_a_midi_clip_opens_the_midi_editor_without_changing_the_selection() {
    let mut sh = shell("dblmidi");
    sh.app.studio.open_page = 0;
    sh.app.studio.clips[0].selected = false;
    assert!(sh.app.double_click(on_clip(&sh).0, on_clip(&sh).1));
    assert_eq!(
        sh.app.studio.open_page, 2,
        "the MIDI Editor, not the Device tab"
    );
    assert!(
        !sh.app.studio.clips[0].selected,
        "JUCE does not change the selection"
    );
    assert_eq!(
        sh.app.studio.status_message,
        "Opened clip in the MIDI editor."
    );
}

#[test]
fn double_click_on_an_audio_clip_opens_the_audio_editor() {
    let mut sh = shell("dblaudio");
    sh.app
        .edit_project(|p| p.clips.push(Clip::new_audio(2, 1, "", 0.0, 8.0)));
    sh.pump(Some(Duration::ZERO));
    let i = sh.app.studio.clips.iter().position(|c| c.id == 2).unwrap();
    let r = sh
        .app
        .clip_window_rect(i)
        .expect("the clip is on its track");
    sh.app.studio.open_page = 0;
    assert!(sh.app.double_click(r.x + r.w * 0.5, r.y + r.h * 0.5));
    assert_eq!(sh.app.studio.open_page, 4, "the Audio Editor");
    assert_eq!(
        sh.app.studio.status_message,
        "Opened \"Clip\" in the Audio Editor."
    );
}

#[test]
fn double_click_on_a_pattern_clip_opens_the_beat_station_on_that_pattern() {
    let mut sh = shell("pattern");
    let id = sh.app.studio.rack.add_pattern();
    sh.app.studio.clips[0].pattern = id;
    sh.app.studio.open_page = 0;
    assert!(sh.app.double_click(on_clip(&sh).0, on_clip(&sh).1));
    assert_eq!(sh.app.studio.open_page, 5, "the Beat Station");
    assert_eq!(sh.app.studio.rack.selected_pattern, id);
    assert!(sh.app.studio.status_message.starts_with("Editing \""));
}

#[test]
fn the_pattern_clip_menu_offers_open_in_beat_station_first_and_opens_it() {
    let mut sh = shell("patmenu");
    let id = sh.app.studio.rack.add_pattern();
    sh.app.studio.clips[0].pattern = id;
    sh.app.studio.open_page = 0;
    assert!(sh.app.context_click(on_clip(&sh).0, on_clip(&sh).1));
    let entries = sh.app.menu_entries();
    let first = entries.first().expect("a menu");
    assert_eq!(first.0, "Open in Beat Station");
    assert!(first.1, "enabled while the pattern exists");
    let at = (first.2.x + 10.0, first.2.y + 8.0);
    click(&mut sh, at);
    assert_eq!(sh.app.studio.open_page, 5);
}

#[test]
fn studio_lower_strip_keeps_its_fixed_order_and_opens_on_press() {
    let mut sh = shell("lowerstudio");
    let tab_y = studio::tab_y();
    let xs = sh.app.studio.lower_xs();
    sh.app.studio.open_page = 4; // a press on the Mixer tab must visibly change it to 0
    let press = (370.0, tab_y + 15.0);
    assert!(sh.app.mouse_down(press.0, press.1));
    sh.app.mouse_drag(press.0 + 400.0, press.1);
    sh.app.mouse_up_at(Some((press.0 + 400.0, press.1)));
    assert_eq!(sh.app.studio.lower_xs(), xs, "the tabs cannot be dragged");
    assert_eq!(sh.app.studio.open_page, 0, "Studio opens the tab on press");
}

#[test]
fn hiding_the_panel_says_where_it_went_docked_and_floating() {
    // JUCE `MainComponent::setEditorHidden`: docked (animated) "The Editor Bar stays", floating "... in the toolbar"
    const DOCKED: &str = "Editor panel hidden. The Editor Bar stays: Show or any editor button brings the panel back.";
    const FLOATING: &str =
        "Editor panel hidden. Mixer, MIDI Editor, Plugins or Audio Editor in the toolbar shows it again.";
    let mut sh = shell("hidestatus");
    click(&mut sh, EDITOR_BUTTON);
    assert_eq!(sh.app.studio.status_message, DOCKED);
    click(&mut sh, EDITOR_BUTTON);
    assert_eq!(sh.app.studio.status_message, "Editor panel shown.");
    sh.app.studio.panel.floating = true;
    click(&mut sh, EDITOR_BUTTON);
    assert_eq!(sh.app.studio.status_message, FLOATING);
}
