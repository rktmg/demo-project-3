//! The application starts on a real, empty, unsaved project (never the built-in demo state), and a New Project replaces it
//! with another real project. Headless shell, no audio device.

use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::TrackKind;

#[test]
fn empty_project_is_a_real_project_not_the_demo() {
    let Some(mut sh) = StudioShell::headless(1480, 900) else {
        panic!("no system font: this environment cannot run the shell tests");
    };
    sh.new_project_from_template("Empty Project", false);
    let p = sh.project().expect("a project model is open");
    assert!(p.tracks.iter().any(|t| t.kind == TrackKind::Master));
    assert!(p.clips.is_empty(), "an empty project has no clips");
    assert!(sh.app.studio.project_backed);
    let names: Vec<String> = sh
        .app
        .studio
        .tracks
        .iter()
        .map(|t| t.header.name.clone())
        .collect();
    for demo in ["Drums", "Kick", "Snare & Hats", "Bass"] {
        assert!(
            !names.iter().any(|n| n == demo),
            "demo track {demo} must not appear: {names:?}"
        );
    }
}

#[test]
fn save_on_a_new_project_asks_for_a_file_name_instead_of_failing() {
    let Some(mut sh) = StudioShell::headless(1480, 900) else {
        panic!("no system font");
    };
    sh.new_project_from_template("Empty Project", false);
    sh.app.save_requested = true;
    sh.pump_project_requests();
    // never the "no project to save" dead end of the demo state
    assert!(!sh
        .app
        .studio
        .status_message
        .contains("There is no project to save"));
}

#[test]
fn new_project_replaces_the_open_one() {
    let Some(mut sh) = StudioShell::headless(1480, 900) else {
        panic!("no system font");
    };
    sh.new_project_from_template("Beat Making", false);
    let n_beat = sh.project().unwrap().tracks.len();
    sh.new_project_from_template("Empty Project", false);
    let n_empty = sh.project().unwrap().tracks.len();
    assert!(n_empty < n_beat, "{n_empty} vs {n_beat}");
}

/// Showing all Mixer Inserts and hiding them again must not bring the built-in demo tracks back into a real project.
#[test]
fn showing_all_inserts_on_a_real_project_never_shows_demo_tracks() {
    let Some(mut sh) = StudioShell::headless(1480, 900) else {
        panic!("no system font");
    };
    sh.new_project_from_template("Empty Project", false);
    let demo = ["Drums", "Kick", "Snare & Hats", "Bass"];
    for on in [true, false, true, false] {
        sh.app
            .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
        assert_eq!(sh.app.studio.all_inserts, on);
        sh.pump_project_requests();
        sh.pump_render();
        let names: Vec<String> = sh
            .app
            .studio
            .tracks
            .iter()
            .map(|t| t.header.name.clone())
            .collect();
        assert!(
            sh.app.studio.project_backed,
            "all inserts {on}: the state is no longer backed by the project"
        );
        for d in demo {
            assert!(
                !names.iter().any(|n| n == d),
                "all inserts {on}: demo track {d} came back: {names:?}"
            );
        }
        assert!(
            sh.app.studio.clips.is_empty(),
            "all inserts {on}: demo clips came back"
        );
    }
}

/// The Render page's default file name and the Dashboard's project card name the project that is open, never the demo's.
#[test]
fn render_page_and_dashboard_name_the_open_project_not_the_demo() {
    let Some(mut sh) = StudioShell::headless(1480, 900) else {
        panic!("no system font");
    };
    sh.new_project_from_template("Empty Project", false);
    sh.render();
    assert_eq!(sh.app.studio.render.filename.text(), "Empty Project - mix");
    assert_eq!(sh.app.dashboard.project_name, "Empty Project");
    for s in [
        sh.app.studio.render.filename.text().to_string(),
        sh.app.dashboard.project_name.clone(),
    ] {
        assert!(!s.contains("Neon Skyline"), "{s}");
    }
    // a name the user typed is kept when another project opens
    sh.app.studio.render.filename.set("my master");
    sh.new_project_from_template("Empty Project", false);
    sh.render();
    assert_eq!(sh.app.studio.render.filename.text(), "my master");
}
