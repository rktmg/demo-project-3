//! What the December 2026 Dashboard campaign repaired and added, through the real shell: questions and lists are visible on
//! the Dashboard, the workspace's splitters do not take its clicks, projects show what their files hold, a new project's key
//! and the templates' promised settings are real, and every control of every page answers.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_model::{Project, TrackKind};
use yamaar_ui::app::Screen;
use yamaar_ui::dashboard::{self as dash, DashAction as A};
use yamaar_ui::dashboard_pages::{SAMPLES_PAGE, SETTINGS_PAGE, TEMPLATES_PAGE};

static LOCK: Mutex<()> = Mutex::new(());

fn setup(tag: &str) -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("yamaar-redesign-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("YAMAAR_CONFIG_DIR", &dir);
    (guard, dir)
}

fn shell(dir: &Path) -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.to_path_buf()));
    sh.set_file_dialog_starter(|_, _| Err("no dialogs in a test".into()));
    sh.app.show_dashboard();
    sh.pump(Some(Duration::ZERO));
    sh
}

fn go(sh: &mut StudioShell, page: usize) {
    sh.app.screen = Screen::Dashboard;
    sh.app.dashboard.page = page;
    sh.pump(Some(Duration::ZERO));
}

fn press_at(sh: &mut StudioShell, x: f32, y: f32) {
    let (px, py) = sh.to_device(x, y);
    sh.pointer_down(px as f32, py as f32);
    sh.app.mouse_up();
}

fn place(sh: &StudioShell, action: &A) -> Rect {
    dash::controls(&sh.app.dashboard)
        .into_iter()
        .find(|c| &c.action == action)
        .unwrap_or_else(|| panic!("no {action:?} on page {}", sh.app.dashboard.page))
        .rect
}

fn press(sh: &mut StudioShell, action: A) {
    let r = place(sh, &action);
    let y = r.y + r.h * 0.5 - dash::scroll_of(&sh.app.dashboard);
    press_at(sh, r.x + 12.0, y);
    sh.pump(Some(Duration::ZERO));
}

/// How many pixels of the area differ between two frames.
fn changed(sh: &mut StudioShell, before: &[u32], area: Rect) -> usize {
    sh.render();
    let w = sh.canvas.device_size().0 as usize;
    let bar = sh.to_device(0.0, 0.0).1 as usize;
    let mut n = 0;
    for y in area.y as usize + bar..area.bottom() as usize + bar {
        for x in area.x as usize..area.right() as usize {
            n += (sh.canvas.pixels()[y * w + x] != before[y * w + x]) as usize;
        }
    }
    n
}

fn frame(sh: &mut StudioShell) -> Vec<u32> {
    sh.render();
    sh.canvas.pixels().to_vec()
}

fn saved_template(dir: &Path, template: &str) -> String {
    let path = dir.join(format!("{template}.yamaarproject"));
    let p = yamaar_app::templates::build(template, 120.0, 4);
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    path.display().to_string()
}

/// Writes the open project to a file the way a save does.
fn saved(sh: &mut StudioShell, dir: &Path, name: &str) -> PathBuf {
    sh.save_custom_template(name);
    dir.join("templates").join(format!("{name}.yamaarproject"))
}

#[test]
fn the_unsaved_changes_question_is_drawn_on_the_dashboard() {
    let (_g, dir) = setup("question");
    let mut sh = shell(&dir);
    sh.app.studio.header.unsaved = true;
    sh.pump(Some(Duration::ZERO));
    let before = frame(&mut sh);
    press(&mut sh, A::NewProject);
    assert!(sh.app.prompt_text().is_some(), "the question is open");
    let r = Rect::new(600.0, 400.0, 280.0, 100.0); // the middle of the window
    let n = changed(&mut sh, &before, r);
    assert!(
        n as f32 > r.w * r.h * 0.9,
        "the question covers its rectangle: {n} pixels changed"
    );
    // and it can be answered where it is drawn
    sh.app.key(yamaar_ui::app::AppKey::Escape);
    assert!(sh.app.prompt_text().is_none());
    assert_eq!(sh.app.screen, Screen::Dashboard);
}

#[test]
fn a_list_of_the_embedded_settings_is_drawn_on_the_dashboard() {
    use yamaar_ui::settings::layout::compute_panel;
    use yamaar_ui::settings::layout::Item;
    let (_g, dir) = setup("list");
    let mut sh = shell(&dir);
    go(&mut sh, SETTINGS_PAGE);
    let before = frame(&mut sh);
    let panel = dash::settings_panel();
    let spots: Vec<Rect> = compute_panel(panel, &sh.app.studio.settings)
        .items
        .iter()
        .filter(|p| matches!(p.item, Item::Control(_)))
        .map(|p| p.rect)
        .collect();
    for r in spots {
        press_at(&mut sh, r.x + r.w * 0.5, r.y + r.h * 0.5);
        if !sh.app.popup_entries().is_empty() {
            break;
        }
        go(&mut sh, SETTINGS_PAGE);
    }
    let entries = sh.app.popup_entries();
    assert!(entries.len() > 1, "a settings list opens");
    for (label, _, _, x, y) in entries {
        let r = Rect::new(x - 8.0, y - 5.0, 16.0, 10.0);
        let n = changed(&mut sh, &before, r);
        assert!(n > 80, "\"{label}\" is seen at {x}, {y}: {n}");
    }
}

#[test]
fn the_workspace_splitters_do_not_take_clicks_or_the_cursor_on_the_dashboard() {
    let (_g, dir) = setup("splitters");
    let mut sh = shell(&dir);
    // along the line where the workspace has its sidebar splitter
    let x = yamaar_ui::studio::side_w() - 2.0;
    let slots = (60..880).step_by(20);
    for y in slots.clone() {
        assert!(
            sh.app.resize_cursor(x, y as f32).is_none(),
            "no resize cursor at {y}"
        );
    }
    let width = yamaar_ui::studio::side_w();
    for y in slots {
        go(&mut sh, 0);
        let (px, py) = sh.to_device(x, y as f32);
        sh.pointer_down(px as f32, py as f32);
        let (mx, my) = sh.to_device(x + 60.0, y as f32);
        sh.pointer_move(mx as f32, my as f32);
        sh.app.mouse_up();
        assert_eq!(yamaar_ui::studio::side_w(), width, "the sidebar at {y}");
        sh.app.key(yamaar_ui::app::AppKey::Escape);
        sh.app.project_requests.clear();
    }
}

#[test]
fn listed_projects_show_what_their_files_hold_and_follow_a_new_version() {
    let (_g, dir) = setup("files");
    let path = saved_template(&dir, "MIDI Production");
    let mut sh = shell(&dir);
    sh.app.dashboard.recent = vec![("Song".into(), path.clone())];
    let wait = |sh: &mut StudioShell, tracks: usize| {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            sh.pump(Some(Duration::from_millis(5)));
            let s = sh.app.dashboard.summaries.get(&path);
            if s.is_some_and(|s| s.tracks == tracks) {
                return true;
            }
        }
        false
    };
    assert!(wait(&mut sh, 4), "read in the background");
    let s = sh.app.dashboard.summaries[&path].clone();
    assert_eq!((s.bpm, s.clips), (110.0, 4));
    let mut p = yamaar_app::templates::build("Recording", 120.0, 4);
    p.tracks.retain(|t| t.name != "Room");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    assert!(wait(&mut sh, 3), "the saved file is read again");
    // a file that is no project has no picture, and is not reported as anything else
    let bad = dir.join("bad.yamaarproject").display().to_string();
    std::fs::write(&bad, "not a project").unwrap();
    sh.app.dashboard.recent.push(("Bad".into(), bad.clone()));
    for _ in 0..300 {
        sh.pump(Some(Duration::from_millis(5)));
    }
    assert!(!sh.app.dashboard.summaries.contains_key(&bad));
}

#[test]
fn the_key_of_a_new_project_reaches_the_piano_roll_and_the_saved_file() {
    let (_g, dir) = setup("key");
    let mut sh = shell(&dir);
    go(&mut sh, TEMPLATES_PAGE);
    press(&mut sh, A::TemplateKey(10)); // A
    press(&mut sh, A::TemplateScale(1));
    let d = &sh.app.dashboard;
    assert_eq!(
        (dash::KEY_NAMES[d.template_key], d.template_scale),
        ("A", 1)
    );
    press(&mut sh, A::CreateFromTemplate);
    let piano = &sh.app.studio.piano;
    assert_eq!(
        (piano.key_root, piano.key_scale, piano.scale_snap),
        (9, 1, true)
    );
    let path = saved(&mut sh, &dir, "keyed");
    let text = std::fs::read_to_string(&path).unwrap();
    let p: Project = yamaar_project::read_project_str(&text).unwrap();
    let int = |k: &str| p.settings.raw.get(k).and_then(|v| v.as_f64());
    assert_eq!((int("scaleRoot"), int("scaleType")), (Some(9.0), Some(1.0)));
    let mut again = shell(&dir);
    again.load_project(path.to_str().unwrap(), true).unwrap();
    let piano = &again.app.studio.piano;
    assert_eq!(
        (piano.key_root, piano.key_scale, piano.scale_snap),
        (9, 1, true)
    );
}

#[test]
fn a_project_without_a_key_is_saved_without_one() {
    let (_g, dir) = setup("no-key");
    let mut sh = shell(&dir);
    go(&mut sh, TEMPLATES_PAGE);
    press(&mut sh, A::CreateFromTemplate);
    let path = saved(&mut sh, &dir, "plain");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("scaleRoot"), "no key, no entry");
}

#[test]
fn the_templates_make_what_their_descriptions_say() {
    let rec = yamaar_app::templates::build("Recording", 120.0, 4);
    let inputs: Vec<i64> = rec
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Audio)
        .map(|t| t.input_channel)
        .collect();
    assert_eq!(inputs, [0, 1, 2, 3], "inputs 1 to 4");
    assert!(rec.settings.metronome_on);
    assert_eq!(rec.settings.count_in_bars, 1);
    let midi = yamaar_app::templates::build("MIDI Production", 120.0, 4);
    assert!(midi.settings.metronome_on);
    let snap = midi.settings.raw.get("scaleSnap").and_then(|v| v.as_bool());
    assert_eq!(snap, Some(true));
    let empty = yamaar_app::templates::build("Empty Project", 120.0, 4);
    assert!(!empty.settings.metronome_on, "the others stay as they were");
}

#[test]
fn choosing_a_template_takes_its_own_settings_and_the_page_can_change_them() {
    let (_g, dir) = setup("own");
    let mut sh = shell(&dir);
    go(&mut sh, TEMPLATES_PAGE);
    press(&mut sh, A::SelectTemplate(5)); // MIDI Production
    let d = &sh.app.dashboard;
    assert!(d.template_metronome);
    assert_eq!((d.template_key, d.template_scale), (1, 0), "C major");
    press(&mut sh, A::TemplateMetronome);
    press(&mut sh, A::TemplateKey(-1)); // No key
    press(&mut sh, A::CreateFromTemplate);
    assert!(!sh.app.studio.piano.scale_snap, "no key was asked for");
    let path = saved(&mut sh, &dir, "m");
    let text = std::fs::read_to_string(&path).unwrap();
    let p = yamaar_project::read_project_str(&text).unwrap();
    assert!(!p.settings.metronome_on, "switched off on the page");
}

#[test]
fn a_text_field_of_any_page_keeps_the_keyboard() {
    let (_g, dir) = setup("typing");
    let mut sh = shell(&dir);
    for (page, field) in [
        (0, A::FocusSearch),
        (TEMPLATES_PAGE, A::FocusTemplateName),
        (SAMPLES_PAGE, A::FocusSampleSearch),
        (dash::INTERFACE_PAGE, A::FocusThemeName),
    ] {
        let mut sh2 = shell(&dir);
        go(&mut sh2, page);
        assert!(!sh2.app.text_focus(), "page {page}");
        press(&mut sh2, field);
        assert!(sh2.app.text_focus(), "page {page}: shortcuts are held back");
    }
    assert!(!sh.app.text_focus());
    sh.pump(Some(Duration::ZERO));
}

#[test]
fn a_pinned_project_is_unpinned_from_its_card() {
    let (_g, dir) = setup("unpin");
    let mut sh = shell(&dir);
    let files = ["a", "b"].map(|n| {
        let p = dir.join(n).display().to_string();
        std::fs::write(&p, "{}").unwrap();
        (n.to_string(), p)
    });
    sh.app.dashboard.pinned = files.to_vec();
    press(&mut sh, A::Unpin(0));
    assert_eq!(sh.app.dashboard.pinned, files[1..].to_vec());
    assert!(Path::new(&files[0].1).exists(), "the project stays");
}

#[test]
fn the_colour_picker_follows_a_held_pointer() {
    let (_g, dir) = setup("picker");
    let mut sh = shell(&dir);
    go(&mut sh, dash::INTERFACE_PAGE);
    press(&mut sh, A::PickThemeColour(false));
    let hue = dash::picker_hue();
    let at = |sh: &StudioShell, t: f32| sh.to_device(hue.x + hue.w * t, hue.y + hue.h * 0.5);
    let (x, y) = at(&sh, 0.1);
    sh.pointer_down(x as f32, y as f32);
    let first = sh.app.dashboard.theme_custom_acc;
    let (x, y) = at(&sh, 0.7);
    sh.pointer_move(x as f32, y as f32);
    let second = sh.app.dashboard.theme_custom_acc;
    assert!(first.is_some() && second.is_some() && first != second);
    sh.app.mouse_up();
    let (x, y) = at(&sh, 0.3);
    sh.pointer_move(x as f32, y as f32);
    assert_eq!(sh.app.dashboard.theme_custom_acc, second, "let go");
}

#[test]
fn stems_can_be_shown_in_their_folder() {
    let (_g, dir) = setup("stems");
    let mut sh = shell(&dir);
    let stems = dir.join("Song stems");
    std::fs::create_dir_all(&stems).unwrap();
    sh.app.dashboard.last_export = Some(dash::ExportRecord {
        file: stems.display().to_string(),
        ok: true,
        ..Default::default()
    });
    assert!(dash::export_can_reveal(&sh.app.dashboard));
    std::fs::remove_dir_all(&stems).unwrap();
    assert!(!dash::export_can_reveal(&sh.app.dashboard), "it is gone");
}

#[test]
fn the_first_start_offers_steps_that_work() {
    let (_g, dir) = setup("first");
    for (step, page) in [
        (A::GoToPage(1), Some(1)),
        (A::GoToPage(6), Some(6)),
        (A::CreateBeat, None),
    ] {
        let mut sh = shell(&dir);
        sh.app.dashboard.recent.clear();
        sh.app.dashboard.all_projects.clear();
        let inside = dash::recent_card(&sh.app.dashboard);
        let r = dash::controls(&sh.app.dashboard)
            .into_iter()
            .filter(|c| c.action == step)
            .map(|c| c.rect)
            .find(|r| r.y > inside.y && r.x < inside.right())
            .expect("a step on the empty list");
        press_at(&mut sh, r.x + 20.0, r.y + 20.0);
        match page {
            Some(p) => assert_eq!(sh.app.dashboard.page, p),
            None => assert_eq!(sh.app.screen, Screen::Studio),
        }
    }
}

/// Presses every control of every page once: each takes the click, and the frame after it can be drawn.
#[test]
fn every_control_of_every_page_takes_its_click() {
    let (_g, dir) = setup("all");
    let song = saved_template(&dir, "Beat Making");
    let fill = |sh: &mut StudioShell, page: usize| {
        go(sh, page);
        let d = &mut sh.app.dashboard;
        d.recent = vec![("Song".into(), song.clone())];
        d.pinned = d.recent.clone();
        d.theme_names = vec!["Sunset".into()];
    };
    for page in 0..dash::NAV_ITEMS.len() {
        let mut sh = shell(&dir);
        fill(&mut sh, page);
        let start = sh.app.dashboard.clone();
        let all = dash::controls(&start);
        for (i, c) in all.iter().enumerate() {
            // whatever the last press changed, this one meets the page as it was
            sh.app.screen = Screen::Dashboard;
            sh.app.dashboard = start.clone();
            // a point of the control no other control lies on, brought into view
            let r = c.rect;
            let p = (0..40)
                .map(|k| {
                    yamaar_gfx::Point::new(
                        r.x + r.w * ((k % 8) as f32 + 0.5) / 8.0,
                        r.y + r.h * ((k / 8) as f32 + 0.5) / 5.0,
                    )
                })
                .find(|p| all.iter().position(|o| o.rect.contains(*p)) == Some(i))
                .expect("covered");
            sh.app.dashboard.scroll =
                (p.y - 600.0).clamp(0.0, dash::max_scroll(page, &sh.app.dashboard));
            let y = p.y - dash::scroll_of(&sh.app.dashboard);
            assert!(
                sh.app.mouse_down(p.x, y),
                "page {page} \"{}\" {:?}",
                c.label,
                c.action
            );
            sh.app.mouse_up();
            sh.app.key(yamaar_ui::app::AppKey::Escape);
            sh.app.project_requests.clear();
        }
        sh.render();
    }
}

/// The original's rule for the keys: nothing of the workspace is on screen, so its keys rest; saving works, Escape goes back.
#[test]
fn on_the_dashboard_escape_goes_back_save_works_and_the_transport_keys_rest() {
    use yamaar_ui::app::AppKey as K;
    let (_g, dir) = setup("keys");
    for page in 0..dash::NAV_ITEMS.len() {
        let mut sh = shell(&dir);
        go(&mut sh, page);
        for k in [K::Space, K::Undo, K::Delete] {
            assert!(!sh.app.key(k), "page {page}");
        }
        assert!(!sh.app.studio.header.playing, "page {page}: not playing");
        assert!(sh.app.key(K::Save) && sh.app.save_requested, "page {page}");
        sh.app.save_requested = false;
        assert_eq!(sh.app.screen, Screen::Dashboard);
        let tracks = sh.app.studio.tracks.len();
        assert!(sh.app.key(K::Escape), "page {page}");
        assert_eq!(sh.app.screen, Screen::Studio, "page {page}");
        assert_eq!(sh.app.studio.tracks.len(), tracks, "the project stays");
    }
    // Escape first closes an open colour picker or a question, then leaves the page
    let mut sh = shell(&dir);
    go(&mut sh, dash::INTERFACE_PAGE);
    press(&mut sh, A::PickThemeColour(true));
    sh.app.key(K::Escape);
    assert!(sh.app.dashboard.theme_picker.is_none());
    assert_eq!(sh.app.screen, Screen::Dashboard);
    go(&mut sh, TEMPLATES_PAGE);
    sh.app.dashboard.template_delete_pending = Some(0);
    sh.app.key(K::Escape);
    assert_eq!(sh.app.dashboard.template_delete_pending, None);
    assert_eq!(sh.app.screen, Screen::Dashboard);
    // and it leaves a field before the page
    let mut sh = shell(&dir);
    go(&mut sh, 0);
    press(&mut sh, A::FocusSearch);
    sh.app.key(K::Escape);
    assert_eq!(sh.app.screen, Screen::Dashboard);
    sh.app.key(K::Escape);
    assert_eq!(sh.app.screen, Screen::Studio);
}

#[test]
fn typing_on_the_dashboard_does_not_reach_the_notes_behind_it() {
    use yamaar_window::{Key, Modifiers};
    let (_g, dir) = setup("notes");
    let mut sh = shell(&dir);
    sh.app.screen = Screen::Studio;
    sh.app.studio.notes.open = true;
    sh.app.studio.notes.focused = true;
    assert!(sh.app.notes_focused());
    go(&mut sh, 0);
    assert!(!sh.app.notes_focused());
    let before = sh.app.studio.notes.area.text();
    sh.handle_key_down(&Key::Char('q'), &Modifiers::default());
    sh.handle_key_down(&Key::Backspace, &Modifiers::default());
    assert_eq!(sh.app.studio.notes.area.text(), before);
}
