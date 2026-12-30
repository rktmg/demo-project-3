//! The Dashboard features added for JUCE parity: the all-projects list and its wheel, Quick Start and Quick Access, the
//! Samples page (search, filters, favourites, recently used, folders), the templates page (settings, custom templates),
//! Studio Status, Interface controls and the saved preferences. Each test clicks the rectangles the page draws (or types
//! and wheels over them) and checks what the application ends in. Where a button opens a file dialog, the test answers it
//! with a stand-in program that prints the path, the way the MIDI export test does.
//!
//! The configuration directory is process-wide (`YAMAAR_CONFIG_DIR`), so every test takes `LOCK` and points it at its
//! own directory first.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use yamaar_app::file_dialog::{FileDialog, Kind};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_app::settings_io;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::app::{AppKey, Screen};
use yamaar_ui::arrangement::RowKind;
use yamaar_ui::browser::{ProjectRequest, TemplateSettings, TemplateSource};
use yamaar_ui::dashboard::{
    self as dash, DashAction, DashboardState, SampleEntry, TIME_SIGNATURES,
};
use yamaar_ui::dashboard_pages::{
    content, page_buttons, DASH_SETTINGS_PAGE, QUICK_START_PAGE, SAMPLES_PAGE, STATUS_PAGE,
    TEMPLATES_PAGE,
};

static LOCK: Mutex<()> = Mutex::new(());

thread_local! {
    /// The path the stand-in dialog program prints for this test.
    static ANSWER: RefCell<String> = const { RefCell::new(String::new()) };
}

fn starter(_k: &Kind, _t: &str) -> Result<FileDialog, String> {
    let a = ANSWER.with(|a| a.borrow().clone());
    Ok(FileDialog::answered(Ok((!a.is_empty()).then(|| a.into()))))
}

/// Lets the open dialog finish and its answer be carried out.
fn settle(sh: &mut StudioShell) {
    let t = Instant::now();
    loop {
        sh.pump_dialogs();
        sh.pump(Some(Duration::ZERO));
        if !sh.dialog_open() {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "the dialog did not finish"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn setup(tag: &str) -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir =
        std::env::temp_dir().join(format!("yamaar-dash-features-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("YAMAAR_CONFIG_DIR", &dir);
    (guard, dir)
}

fn shell(dir: &Path) -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.to_path_buf()));
    sh.set_file_dialog_starter(starter);
    sh
}

/// A shell with a project that is saved on disk (the way the application opens a project file).
fn shell_with_project(dir: &Path) -> StudioShell {
    let mut p = Project::new("feat", "Feature song");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = shell(dir);
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh
}

/// Clicks a point given in the coordinates of the Dashboard's pages (a changed interface size scales them).
fn click(sh: &mut StudioShell, logical: (f32, f32)) {
    let k = if sh.app.screen == Screen::Dashboard {
        yamaar_ui::app::dashboard_surface().0
    } else {
        1.0
    };
    let (px, py) = sh.to_device(logical.0 * k, logical.1 * k);
    sh.pointer_down(px as f32, py as f32);
    sh.app.mouse_up();
}

/// Opens the Dashboard on its Home page, the way the application does at startup.
fn dashboard(sh: &mut StudioShell) {
    sh.app.show_dashboard();
    sh.pump(Some(Duration::ZERO));
    sh.app.dashboard.page = 0;
}

/// Shows `page` of the Dashboard (its buttons and lists as the page draws them).
fn go_to(sh: &mut StudioShell, page: usize) {
    dashboard(sh);
    sh.app.dashboard.page = page;
    sh.pump(Some(Duration::ZERO));
}

/// Clicks the button of `action` on `page`, as the page draws it.
fn press_on(sh: &mut StudioShell, page: usize, action: &DashAction) {
    let r = page_buttons(page, &sh.app.dashboard)
        .into_iter()
        .find(|b| &b.1 == action)
        .unwrap_or_else(|| panic!("page {page} has no {action:?} button"))
        .2;
    click(sh, (r.x + 10.0, r.y + 5.0));
}

/// Clicks a Home button (the Home page draws its buttons itself).
fn press_home(sh: &mut StudioShell, action: &DashAction) {
    let r = dash::home_buttons(&sh.app.dashboard)
        .into_iter()
        .find(|b| &b.1 == action)
        .unwrap_or_else(|| panic!("Home has no {action:?} button"))
        .2;
    click(sh, (r.x + 10.0, r.y + 5.0));
}

fn sample(name: &str, folder: &str) -> SampleEntry {
    SampleEntry {
        name: name.into(),
        key: format!("/samples/{folder}/{name}"),
        folder: folder.into(),
        category: dash::sample_category(name, folder).to_string(),
        size: 2048,
    }
}

/// A one-bar Standard MIDI file with a single note (format 0, one track).
fn midi_file(path: &Path) {
    let mut bytes = b"MThd".to_vec();
    bytes.extend([0, 0, 0, 6, 0, 0, 0, 1, 0, 96]);
    bytes.extend(b"MTrk");
    bytes.extend([0, 0, 0, 12]);
    bytes.extend([0x00, 0x90, 0x3C, 0x64]); // note on, C4
    bytes.extend([0x60, 0x80, 0x3C, 0x00]); // a beat later: note off
    bytes.extend([0x00, 0xFF, 0x2F, 0x00]); // end of track
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn quick_access_adds_and_removes_actions_in_the_usual_order() {
    let (_g, dir) = setup("quick");
    let mut sh = shell(&dir);
    dashboard(&mut sh);
    sh.app.dashboard.page = DASH_SETTINGS_PAGE;
    // Import MIDI is the fifth action (index 4): switching it on puts it after the five defaults
    press_on(&mut sh, DASH_SETTINGS_PAGE, &DashAction::ToggleQuick(4));
    let quick = sh.app.dashboard.quick.clone();
    assert_eq!(
        quick.last().map(String::as_str),
        Some("importMidi"),
        "{quick:?}"
    );
    assert_eq!(&quick[..5], &dash::QUICK_DEFAULT.map(str::to_string)[..]);
    sh.pump(Some(Duration::ZERO));
    let again = shell(&dir);
    assert_eq!(
        again.app.dashboard.quick, quick,
        "the order is saved and read back"
    );
}

#[test]
fn quick_start_lists_all_seven_actions_with_their_descriptions() {
    let (_g, dir) = setup("qstart");
    let mut sh = shell_with_project(&dir);
    go_to(&mut sh, QUICK_START_PAGE);
    assert_eq!(
        page_buttons(QUICK_START_PAGE, &sh.app.dashboard).len(),
        dash::QUICK_LABELS.len()
    );
    let (_, _, cards) = content(QUICK_START_PAGE, &sh.app.dashboard).expect("a text page");
    for desc in dash::QUICK_DESCRIPTIONS {
        assert!(cards[0].text.contains(desc), "the card names {desc}");
    }
}

#[test]
fn import_midi_asks_for_a_file_and_adds_its_tracks() {
    let (_g, dir) = setup("import-midi");
    let mid = dir.join("riff.mid");
    midi_file(&mid);
    ANSWER.with(|a| *a.borrow_mut() = mid.display().to_string());
    let mut sh = shell_with_project(&dir);
    let before = sh.app.studio.tracks.len();
    let status_before = sh.app.studio.status_message.clone();
    go_to(&mut sh, QUICK_START_PAGE);
    press_on(&mut sh, QUICK_START_PAGE, &DashAction::ImportMidi);
    assert_eq!(
        sh.app.screen,
        Screen::Studio,
        "the MIDI tracks go onto the arrangement"
    );
    settle(&mut sh);
    assert!(
        sh.app.studio.tracks.len() > before,
        "the file's tracks were added"
    );
    // JUCE DashboardView (importMidi): a success shows the MIDI Editor and sets no status of its own
    assert_eq!(sh.app.studio.open_page, 2, "the MIDI Editor tab");
    assert!(!sh.app.studio.panel.hidden, "the editor panel is shown");
    assert_eq!(
        sh.app.studio.status_message, status_before,
        "a dashboard import sets no status message"
    );
}

#[test]
fn import_midi_from_the_dashboard_that_cannot_be_read_keeps_the_dashboard_and_says_why() {
    let (_g, dir) = setup("import-midi-bad");
    let bad = dir.join("broken.mid");
    std::fs::write(&bad, b"not a midi file").unwrap();
    ANSWER.with(|a| *a.borrow_mut() = bad.display().to_string());
    let mut sh = shell_with_project(&dir);
    let tracks = sh.app.studio.tracks.len();
    go_to(&mut sh, QUICK_START_PAGE);
    press_on(&mut sh, QUICK_START_PAGE, &DashAction::ImportMidi);
    settle(&mut sh);
    assert_eq!(
        sh.app.studio.tracks.len(),
        tracks,
        "a file that cannot be read adds no tracks"
    );
    assert!(
        !sh.app.studio.status_message.starts_with("Imported"),
        "status: {}",
        sh.app.studio.status_message
    );
    assert!(
        !sh.app.studio.status_message.is_empty(),
        "the failure is reported"
    );
}

#[test]
fn samples_are_filtered_by_search_text_typed_into_the_field() {
    let (_g, dir) = setup("search");
    let mut sh = shell(&dir);
    go_to(&mut sh, SAMPLES_PAGE);
    sh.app.dashboard.samples = vec![
        sample("Kick 01.wav", "Drums"),
        sample("Snare Tight.wav", "Drums"),
        sample("Vocal Chop.wav", "Vox"),
    ];
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::FocusSampleSearch);
    assert!(sh.app.dashboard.sample_search_focus);
    for ch in "snare".chars() {
        sh.app.text_input(ch);
    }
    assert_eq!(sh.app.dashboard.sample_search, "snare");
    assert_eq!(dash::sample_rows(&sh.app.dashboard), vec![1]);
    // Enter leaves the field; typing then goes nowhere
    sh.app.key(AppKey::Enter);
    assert!(!sh.app.dashboard.sample_search_focus);
    sh.app.text_input('x');
    assert_eq!(sh.app.dashboard.sample_search, "snare");
}

#[test]
fn samples_favourites_and_recent_use_are_saved_and_read_back() {
    let (_g, dir) = setup("samples-save");
    let mut sh = shell(&dir);
    go_to(&mut sh, SAMPLES_PAGE);
    sh.app.dashboard.samples = vec![
        sample("Kick 01.wav", "Drums"),
        sample("Bass Loop.wav", "Loops"),
    ];
    let key = sh.app.dashboard.samples[0].key.clone();

    press_on(&mut sh, SAMPLES_PAGE, &DashAction::SelectSample(0));
    assert_eq!(sh.app.dashboard.sample_selected, Some(0));
    assert_eq!(
        sh.app.dashboard.recent_samples,
        vec![key.clone()],
        "used samples are recent"
    );

    press_on(&mut sh, SAMPLES_PAGE, &DashAction::ToggleFavoriteSample(0));
    assert_eq!(sh.app.dashboard.favorite_samples, vec![key.clone()]);
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::ToggleFavoriteSample(0));
    assert!(
        sh.app.dashboard.favorite_samples.is_empty(),
        "a second press removes it"
    );
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::ToggleFavoriteSample(0));

    sh.pump(Some(Duration::ZERO));
    let again = shell(&dir);
    assert_eq!(again.app.dashboard.favorite_samples, vec![key.clone()]);
    assert_eq!(again.app.dashboard.recent_samples, vec![key]);
}

#[test]
fn the_sample_category_and_view_buttons_change_the_list() {
    let (_g, dir) = setup("views");
    let mut sh = shell(&dir);
    go_to(&mut sh, SAMPLES_PAGE);
    sh.app.dashboard.samples = vec![
        sample("Kick 01.wav", "Drums"),
        sample("Bass Loop.wav", "Loops"),
    ];
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::SampleCategory(1));
    assert_eq!(sh.app.dashboard.sample_category, 1);
    assert_eq!(
        dash::SAMPLE_CATEGORIES[1],
        "Kicks",
        "the second category is Kicks"
    );
    assert_eq!(
        dash::sample_rows(&sh.app.dashboard),
        vec![0],
        "only the kick is in Kicks"
    );
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::SampleView(1));
    assert_eq!(sh.app.dashboard.sample_view, 1, "the favourites view");
    assert!(
        dash::sample_rows(&sh.app.dashboard).is_empty(),
        "no favourites yet"
    );
}

#[test]
fn add_folder_takes_the_chosen_folder_into_the_sample_list() {
    let (_g, dir) = setup("folders");
    let folder = dir.join("kits");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("kick.wav"), b"RIFF").unwrap();
    ANSWER.with(|a| *a.borrow_mut() = folder.display().to_string());
    let mut sh = shell(&dir);
    go_to(&mut sh, SAMPLES_PAGE);
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::AddSampleFolder);
    settle(&mut sh);
    assert!(
        sh.app
            .dashboard
            .sample_folders
            .iter()
            .any(|f| f.ends_with("kits")),
        "{:?}",
        sh.app.dashboard.sample_folders
    );
}

#[test]
fn the_projects_library_folder_is_chosen_discovered_and_cleared_without_touching_recent() {
    let (_g, dir) = setup("library");
    let lib = dir.join("library-projects");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(lib.join("studio.yamaarproject"), "x").unwrap();
    let mut sh = shell(&dir);
    go_to(&mut sh, DASH_SETTINGS_PAGE);
    assert_eq!(
        sh.app.dashboard.library_root, None,
        "no library folder until one is chosen"
    );

    ANSWER.with(|a| *a.borrow_mut() = lib.display().to_string());
    press_on(
        &mut sh,
        DASH_SETTINGS_PAGE,
        &DashAction::ChooseLibraryFolder,
    );
    settle(&mut sh);
    assert_eq!(
        sh.app.dashboard.library_root,
        Some(lib.display().to_string())
    );
    assert!(
        sh.app
            .dashboard
            .recent
            .iter()
            .any(|(_, key)| key.ends_with("studio.yamaarproject")),
        "the library's project is discovered on Home: {:?}",
        sh.app.dashboard.recent
    );
    assert!(
        sh.app.dashboard.pinned.is_empty(),
        "choosing a library folder pins nothing"
    );

    press_on(&mut sh, DASH_SETTINGS_PAGE, &DashAction::ClearLibraryFolder);
    settle(&mut sh);
    assert_eq!(
        sh.app.dashboard.library_root, None,
        "Clear removes the library folder"
    );
    assert!(
        !sh.app
            .dashboard
            .recent
            .iter()
            .any(|(_, key)| key.ends_with("studio.yamaarproject")),
        "cleared: the library's project is no longer discovered"
    );
}

#[test]
fn show_file_says_when_no_sample_is_chosen() {
    let (_g, dir) = setup("show-file");
    let mut sh = shell(&dir);
    go_to(&mut sh, SAMPLES_PAGE);
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::ShowSampleFile);
    assert!(sh.app.reveal_requests.is_empty());
    assert_eq!(sh.app.dashboard.sample_status, "Choose a sample first.");
}

/// A short mono 16-bit WAV (8 kHz, `frames` frames of a quiet ramp) a sample channel can use.
fn wav_file(path: &Path, frames: u32) {
    let mut b = b"RIFF".to_vec();
    b.extend((36 + frames * 2).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend([16, 0, 0, 0, 1, 0, 1, 0]);
    b.extend(8000u32.to_le_bytes());
    b.extend(16000u32.to_le_bytes());
    b.extend([2, 0, 16, 0]);
    b.extend(b"data");
    b.extend((frames * 2).to_le_bytes());
    for i in 0..frames {
        b.extend((((i % 100) as i16 - 50) * 100).to_le_bytes());
    }
    std::fs::write(path, b).unwrap();
}

/// Lists `file` as the chosen sample on the Samples page.
fn choose_sample(sh: &mut StudioShell, file: &Path) {
    let key = file.display().to_string();
    let name = file.file_name().unwrap().to_str().unwrap().to_string();
    sh.app.dashboard.samples = vec![SampleEntry {
        name,
        key,
        folder: "t".into(),
        category: "Other".into(),
        size: 2048,
    }];
    sh.app.dashboard.sample_selected = Some(0);
}

fn sample_channels(sh: &StudioShell) -> Vec<yamaar_model::rack::Channel> {
    let p = sh.project().expect("a project");
    yamaar_model::rack::Rack::read(&p.raw)
        .map(|r| {
            r.channels
                .into_iter()
                .filter(|c| c.source == "sample")
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn add_to_beat_station_without_a_chosen_sample_asks_for_one() {
    let (_g, dir) = setup("beat-none");
    let mut sh = shell_with_project(&dir);
    go_to(&mut sh, SAMPLES_PAGE);
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::AddSampleToBeat);
    assert_eq!(sh.app.dashboard.sample_status, "Choose a sample first.");
    assert!(sample_channels(&sh).is_empty());
    assert_eq!(sh.app.screen, Screen::Dashboard);
}

#[test]
fn add_to_beat_station_needs_an_open_project() {
    let (_g, dir) = setup("beat-noproj");
    let wav = dir.join("kick.wav");
    wav_file(&wav, 800);
    let mut sh = shell(&dir);
    go_to(&mut sh, SAMPLES_PAGE);
    choose_sample(&mut sh, &wav);
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::AddSampleToBeat);
    assert!(
        sh.app
            .dashboard
            .sample_status
            .contains("Open or create a project"),
        "{}",
        sh.app.dashboard.sample_status
    );
}

#[test]
fn add_to_beat_station_makes_a_sample_channel_that_undo_takes_away() {
    let (_g, dir) = setup("beat-add");
    let wav = dir.join("kick.wav");
    wav_file(&wav, 800);
    let mut sh = shell_with_project(&dir);
    go_to(&mut sh, SAMPLES_PAGE);
    choose_sample(&mut sh, &wav);
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::AddSampleToBeat);
    assert!(
        sh.app.dashboard.sample_status.starts_with("Added kick"),
        "{}",
        sh.app.dashboard.sample_status
    );
    let ch = sample_channels(&sh);
    assert_eq!(ch.len(), 1, "one sample channel");
    let asset = ch[0].sample.clone();
    assert!(!asset.is_empty(), "the channel names its asset");
    let p = sh.project().unwrap();
    let a = p
        .assets
        .iter()
        .find(|a| a.id == asset)
        .expect("the asset is in the project");
    assert_eq!(a.path, wav.display().to_string());
    assert_eq!(a.sample_rate, 8000.0);
    assert!(
        (a.duration_seconds - 0.1).abs() < 1e-9,
        "{}",
        a.duration_seconds
    );
    assert_eq!(p.version, yamaar_model::project::SAMPLE_CHANNEL_VERSION);
    assert_eq!(sh.app.screen, Screen::Dashboard);

    // the asset and its channel are ONE typed step: a single undo leaves neither behind
    assert!(sh.app.undo());
    assert!(sample_channels(&sh).is_empty(), "undo removed the channel");
    assert!(
        sh.project().unwrap().assets.is_empty(),
        "undo removed the asset too"
    );
}

#[test]
fn adding_the_same_sample_twice_reuses_its_asset() {
    let (_g, dir) = setup("beat-twice");
    let wav = dir.join("snare.wav");
    wav_file(&wav, 400);
    let mut sh = shell_with_project(&dir);
    go_to(&mut sh, SAMPLES_PAGE);
    choose_sample(&mut sh, &wav);
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::AddSampleToBeat);
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::AddSampleToBeat);
    let ch = sample_channels(&sh);
    assert_eq!(ch.len(), 2, "two channels");
    assert_eq!(ch[0].sample, ch[1].sample, "both play the one asset");
    assert_eq!(
        sh.project().unwrap().assets.len(),
        1,
        "the file is listed once"
    );
}

#[test]
fn a_missing_sample_file_is_refused_by_name_and_nothing_is_added() {
    let (_g, dir) = setup("beat-missing");
    let gone = dir.join("gone.wav");
    let mut sh = shell_with_project(&dir);
    go_to(&mut sh, SAMPLES_PAGE);
    choose_sample(&mut sh, &gone);
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::AddSampleToBeat);
    let s = sh.app.dashboard.sample_status.clone();
    assert!(s.contains("gone.wav") && s.contains("missing"), "{s}");
    assert!(sample_channels(&sh).is_empty());
    assert!(
        sh.project().unwrap().assets.is_empty(),
        "no asset was recorded"
    );
}

#[test]
fn template_settings_reach_the_request_for_a_new_project() {
    let (_g, dir) = setup("tpl-settings");
    let mut sh = shell(&dir);
    sh.new_project_from_template("Empty Project", false);
    go_to(&mut sh, TEMPLATES_PAGE);
    press_on(&mut sh, TEMPLATES_PAGE, &DashAction::TemplateBpm(1));
    press_on(&mut sh, TEMPLATES_PAGE, &DashAction::TemplateBpm(1));
    press_on(&mut sh, TEMPLATES_PAGE, &DashAction::TemplateSignature(1));
    press_on(&mut sh, TEMPLATES_PAGE, &DashAction::TemplateMetronome);
    assert_eq!(sh.app.dashboard.template_bpm, 122.0);
    press_on(&mut sh, TEMPLATES_PAGE, &DashAction::CreateFromTemplate);
    let (sig_num, sig_den) = TIME_SIGNATURES[3];
    assert!(
        matches!(
            sh.app.project_requests.as_slice(),
            [ProjectRequest::NewFromTemplateWith(TemplateSettings { source: TemplateSource::Builtin(n), bpm, sig_num: sn, sig_den: sd, metronome, .. })]
                if n == "Empty Project" && *bpm == 122.0 && *sn == sig_num && *sd == sig_den && *metronome
        ),
        "{:?}",
        sh.app.project_requests
    );
}

#[test]
fn the_template_name_field_takes_typed_text() {
    let (_g, dir) = setup("tpl-name");
    let mut sh = shell(&dir);
    sh.new_project_from_template("Empty Project", false);
    go_to(&mut sh, TEMPLATES_PAGE);
    press_on(&mut sh, TEMPLATES_PAGE, &DashAction::FocusTemplateName);
    for ch in "Demo kit".chars() {
        sh.app.text_input(ch);
    }
    press_on(&mut sh, TEMPLATES_PAGE, &DashAction::CreateFromTemplate);
    assert!(
        matches!(
            sh.app.project_requests.as_slice(),
            [ProjectRequest::NewFromTemplateWith(TemplateSettings { name, .. })] if name == "Demo kit"
        ),
        "{:?}",
        sh.app.project_requests
    );
}

#[test]
fn a_custom_template_is_saved_listed_used_and_deleted_after_a_confirmation() {
    let (_g, dir) = setup("custom");
    let mut sh = shell(&dir);
    sh.new_project_from_template("Beat Making", false);
    sh.save_custom_template("Test Kit");
    let file = dir.join("templates").join("Test Kit.yamaarproject");
    assert!(file.is_file(), "the template file is written");
    sh.refresh_custom_templates();
    assert_eq!(
        sh.app.dashboard.custom_templates,
        vec![("Test Kit".to_string(), file.display().to_string())]
    );
    // chosen as the template for a new project (Create leaves the Dashboard, so the page is shown again after)
    go_to(&mut sh, TEMPLATES_PAGE);
    press_on(
        &mut sh,
        TEMPLATES_PAGE,
        &DashAction::SelectTemplate(dash::TEMPLATES.len()),
    );
    press_on(&mut sh, TEMPLATES_PAGE, &DashAction::CreateFromTemplate);
    assert!(
        matches!(
            sh.app.project_requests.as_slice(),
            [ProjectRequest::NewFromTemplateWith(TemplateSettings { source: TemplateSource::File(p), .. })]
                if p == &file.display().to_string()
        ),
        "{:?}",
        sh.app.project_requests
    );
    sh.app.project_requests.clear();
    go_to(&mut sh, TEMPLATES_PAGE);
    // delete asks first; "Keep it" changes nothing
    press_on(
        &mut sh,
        TEMPLATES_PAGE,
        &DashAction::DeleteCustomTemplate(0),
    );
    assert_eq!(sh.app.dashboard.template_delete_pending, Some(0));
    press_on(&mut sh, TEMPLATES_PAGE, &DashAction::CancelDeleteTemplate);
    assert!(sh.app.dashboard.template_delete_pending.is_none());
    assert!(file.is_file());
    // Yes deletes the file when the request is carried out
    press_on(
        &mut sh,
        TEMPLATES_PAGE,
        &DashAction::DeleteCustomTemplate(0),
    );
    press_on(&mut sh, TEMPLATES_PAGE, &DashAction::ConfirmDeleteTemplate);
    sh.pump(Some(Duration::ZERO));
    assert!(!file.exists(), "the template file is removed");
    assert!(sh.app.dashboard.custom_templates.is_empty());
}

#[test]
fn a_custom_template_creates_a_project_with_the_chosen_name() {
    let (_g, dir) = setup("custom-new");
    let mut sh = shell(&dir);
    sh.new_project_from_template("Beat Making", false);
    sh.save_custom_template("Starter");
    sh.new_project_from_template("Empty Project", false);
    let file = dir.join("templates").join("Starter.yamaarproject");
    let settings = TemplateSettings {
        source: TemplateSource::File(file.display().to_string()),
        name: "From the starter".into(),
        bpm: 97.0,
        sig_num: 6,
        sig_den: 8,
        metronome: true,
        key: None,
    };
    sh.new_from_template_settings(&settings, false);
    assert_eq!(sh.app.studio.project_name, "From the starter");
    assert!(
        sh.project_path().is_none(),
        "a template opens as an unsaved project"
    );
}

#[test]
fn the_studio_status_page_shows_three_cards_for_the_open_project() {
    let (_g, dir) = setup("status");
    let mut sh = shell_with_project(&dir);
    sh.app.fill_dashboard_status();
    let (_, _, cards) = content(STATUS_PAGE, &sh.app.dashboard).expect("a text page");
    let headings: Vec<&str> = cards.iter().map(|c| c.heading).collect();
    assert_eq!(headings, vec!["Audio", "MIDI", "System"]);
    let tracks = sh
        .app
        .studio
        .tracks
        .iter()
        .filter(|t| t.kind != RowKind::Master)
        .count();
    assert!(
        cards[2].text.contains(&format!("Tracks:  {tracks}")),
        "{}",
        cards[2].text
    );
    assert!(
        cards[0].text.contains("Transport:  stopped"),
        "{}",
        cards[0].text
    );
}

#[test]
fn the_interface_controls_change_the_zoom_and_the_automatic_switch() {
    let (_g, dir) = setup("interface");
    let mut sh = shell(&dir);
    dashboard(&mut sh);
    sh.app.dashboard.page = dash::INTERFACE_PAGE;
    sh.pump(Some(Duration::ZERO));
    assert!(
        sh.app.dashboard.zoom_automatic,
        "automatic zoom is on by default"
    );
    let before = sh.zoom();
    press_on(&mut sh, dash::INTERFACE_PAGE, &DashAction::ZoomStep(1));
    assert!(sh.zoom() > before, "Scale + takes the next preset");
    assert!(
        !sh.app.dashboard.zoom_automatic,
        "a step leaves automatic zoom"
    );
    press_on(
        &mut sh,
        dash::INTERFACE_PAGE,
        &DashAction::ZoomAutomatic(true),
    );
    assert!(
        sh.app.dashboard.zoom_automatic,
        "the switch turns automatic zoom back on"
    );
    assert_eq!(
        sh.app.dashboard.zoom_percent,
        (sh.zoom() * 100.0).round() as i32
    );
}

#[test]
fn browser_open_on_start_is_saved_and_read_back() {
    let (_g, dir) = setup("browser-start");
    let mut sh = shell(&dir);
    dashboard(&mut sh);
    sh.app.dashboard.page = dash::INTERFACE_PAGE;
    assert!(sh.app.dashboard.browser_open_on_start, "on by default");
    press_on(
        &mut sh,
        dash::INTERFACE_PAGE,
        &DashAction::ToggleBrowserOnStart,
    );
    assert!(!sh.app.dashboard.browser_open_on_start);
    sh.pump(Some(Duration::ZERO));
    let again = shell(&dir);
    assert!(
        !again.app.dashboard.browser_open_on_start,
        "the choice is read back"
    );
    assert_eq!(
        settings_io::load_show_on_startup(&dir),
        sh.app.dashboard.show_on_startup
    );
}

#[test]
fn continue_keeps_a_project_that_is_saved_on_disk() {
    let (_g, dir) = setup("continue");
    let mut sh = shell_with_project(&dir);
    sh.app.dashboard.recent.clear();
    dashboard(&mut sh);
    sh.pump(Some(Duration::ZERO));
    assert!(
        sh.app.dashboard.project_on_disk,
        "the open project is a file on disk"
    );
    press_home(&mut sh, &DashAction::Continue);
    assert_eq!(
        sh.app.screen,
        Screen::Studio,
        "the project in use stays on screen"
    );
    assert!(sh.app.project_requests.is_empty());
}

/// A saved project with nothing but its Master track: not dirty, no tracks of its own.
fn saved_empty_project(dir: &Path, name: &str) -> PathBuf {
    let mut p = Project::new("empty", name);
    p.tracks = vec![Track::new(2, "Master", TrackKind::Master)];
    let path = dir.join(format!("{name}.json"));
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    path
}

#[test]
fn continue_keeps_a_saved_project_that_has_no_tracks_and_no_changes() {
    // JUCE: a project with a file on disk stays on screen even when it has no tracks and no changes
    let (_g, dir) = setup("continue-empty-saved");
    let older = saved_empty_project(&dir, "older");
    let path = saved_empty_project(&dir, "open");
    let mut sh = shell(&dir);
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    dashboard(&mut sh);
    sh.pump(Some(Duration::ZERO));
    assert!(sh.app.dashboard.project_on_disk);
    sh.app.dashboard.recent = vec![("Older".into(), older.display().to_string())];
    press_home(&mut sh, &DashAction::Continue);
    assert_eq!(
        sh.app.screen,
        Screen::Studio,
        "a saved project in use stays on screen"
    );
    assert!(
        sh.app.project_requests.is_empty(),
        "no other project is opened: {:?}",
        sh.app.project_requests
    );
}

#[test]
fn continue_opens_the_newest_recent_project_when_the_open_file_is_gone() {
    // JUCE: a project whose file no longer exists is not in use, so the newest recent project opens
    let (_g, dir) = setup("continue-gone");
    let older = saved_empty_project(&dir, "older");
    let path = saved_empty_project(&dir, "open");
    let mut sh = shell(&dir);
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    std::fs::remove_file(&path).unwrap();
    dashboard(&mut sh);
    sh.pump(Some(Duration::ZERO));
    assert!(!sh.app.dashboard.project_on_disk);
    // set after the pump: the Dashboard refreshes its recent list from the saved-project store
    sh.app.dashboard.recent = vec![("Older".into(), older.display().to_string())];
    press_home(&mut sh, &DashAction::Continue);
    assert!(
        matches!(
            sh.app.project_requests.as_slice(),
            [yamaar_ui::browser::ProjectRequest::OpenFile(p)] if p == &older.display().to_string()
        ),
        "the newest recent project opens: {:?}",
        sh.app.project_requests
    );
}

/// Writes the Dashboard preferences with only the Browser choice set (everything else at its default).
fn save_browser_choice(dir: &Path, open: bool) {
    let st = DashboardState {
        browser_open_on_start: open,
        ..DashboardState::default()
    };
    settings_io::save_dashboard_state(dir, &st).unwrap();
}

#[test]
fn the_browser_starts_collapsed_when_the_saved_choice_is_off() {
    // JUCE MainComponent: `if (! browserOpenOnStart) browser.setCollapsed (true)` at start
    let (_g, dir) = setup("browser-start-off");
    save_browser_choice(&dir, false);
    let sh = shell(&dir);
    assert!(!sh.app.dashboard.browser_open_on_start);
    assert!(
        yamaar_ui::studio::side_collapsed(),
        "the side panel starts on its rail"
    );
}

#[test]
fn the_browser_starts_open_when_the_saved_choice_is_on_or_missing() {
    let (_g, dir) = setup("browser-start-on");
    // no preference file: on by default, so the panel is open
    let _ = shell(&dir);
    assert!(!yamaar_ui::studio::side_collapsed());
    // a collapsed start first, then a start with the choice on: the second must not inherit the collapsed panel
    save_browser_choice(&dir, false);
    let _ = shell(&dir);
    assert!(yamaar_ui::studio::side_collapsed());
    save_browser_choice(&dir, true);
    let sh = shell(&dir);
    assert!(sh.app.dashboard.browser_open_on_start);
    assert!(!yamaar_ui::studio::side_collapsed());
}

#[test]
fn changing_the_browser_choice_takes_effect_at_the_next_start_only() {
    let (_g, dir) = setup("browser-start-next");
    let mut sh = shell(&dir);
    assert!(!yamaar_ui::studio::side_collapsed());
    dashboard(&mut sh);
    sh.app.dashboard.page = dash::INTERFACE_PAGE;
    press_on(
        &mut sh,
        dash::INTERFACE_PAGE,
        &DashAction::ToggleBrowserOnStart,
    );
    assert!(!sh.app.dashboard.browser_open_on_start);
    sh.pump(Some(Duration::ZERO));
    assert!(
        !yamaar_ui::studio::side_collapsed(),
        "the open session keeps its panel"
    );
    let _ = shell(&dir);
    assert!(
        yamaar_ui::studio::side_collapsed(),
        "the next start applies the choice"
    );
}

/// Opens the Plugin Manager page of the Dashboard and returns the display row of a plugin key.
fn open_plugin_manager(sh: &mut StudioShell, key: &str) -> usize {
    dashboard(sh);
    sh.app.dashboard.page = yamaar_ui::pluginmgr::PAGE;
    // tab 0 lists the instruments, tab 1 the effects (the built-in EQ is an effect)
    sh.app.dashboard.plugins.set_tab(1);
    sh.pump(Some(Duration::ZERO));
    sh.app
        .dashboard
        .plugins
        .visible()
        .iter()
        .position(|r| r.key == key)
        .unwrap_or_else(|| panic!("the plugin list has no {key}"))
}

/// The Studio track with this name (its index in the Studio's track list).
fn track_named(sh: &StudioShell, name: &str) -> usize {
    sh.app
        .studio
        .tracks
        .iter()
        .position(|t| t.header.name == name)
        .unwrap_or_else(|| panic!("no track named {name}"))
}

#[test]
fn a_double_click_on_a_plugin_row_adds_it_to_the_selected_track() {
    // JUCE: the Plugin Manager list's double-click adds the plugin to the selected track
    let (_g, dir) = setup("pm-double");
    let mut sh = shell_with_project(&dir);
    let vox = track_named(&sh, "Vox");
    for (i, t) in sh.app.studio.tracks.iter_mut().enumerate() {
        t.header.selected = i == vox;
    }
    let row = open_plugin_manager(&mut sh, "builtin:eq");
    let (x, y) = yamaar_ui::pluginmgr::row_point(&sh.app.dashboard.plugins, row);
    assert!(sh.app.studio.tracks[vox].lane.inserts.is_empty());
    // a single click only selects the row
    click(&mut sh, (x, y));
    sh.pump(Some(Duration::ZERO));
    assert!(
        sh.app.studio.tracks[vox].lane.inserts.is_empty(),
        "one click adds nothing"
    );
    assert_eq!(
        sh.app.dashboard.plugins.selected.as_deref(),
        Some("builtin:eq")
    );
    // the second press, close in time and place, is the double-click
    click(&mut sh, (x, y));
    sh.pump(Some(Duration::ZERO));
    assert_eq!(
        sh.app.studio.tracks[vox].lane.inserts,
        vec!["eq".to_string()],
        "the built-in EQ is the first insert of the selected track"
    );
}

#[test]
fn a_double_click_with_no_selected_track_adds_nothing_and_says_why() {
    let (_g, dir) = setup("pm-double-none");
    let mut sh = shell_with_project(&dir);
    for t in sh.app.studio.tracks.iter_mut() {
        t.header.selected = false;
    }
    let row = open_plugin_manager(&mut sh, "builtin:eq");
    let (x, y) = yamaar_ui::pluginmgr::row_point(&sh.app.dashboard.plugins, row);
    click(&mut sh, (x, y));
    click(&mut sh, (x, y));
    sh.pump(Some(Duration::ZERO));
    assert!(
        sh.app
            .studio
            .tracks
            .iter()
            .all(|t| t.lane.inserts.is_empty()),
        "no track changed"
    );
    assert!(
        sh.app.dashboard.plugins.add_block.is_some(),
        "the Add reason is shown in the page"
    );
}

/// Presses the Create MIDI quick card on the Home page.
fn press_create_midi(sh: &mut StudioShell) {
    dashboard(sh);
    press_home(sh, &DashAction::CreateMidi);
    sh.pump(Some(Duration::ZERO));
}

/// Sets the playhead, the time signature and the snap grid (index into the Studio's snap list) before a Create MIDI.
fn set_timing(sh: &mut StudioShell, playhead: f64, sig_num: i32, snap_index: usize) {
    sh.app.studio.view.playhead_beats = playhead;
    sh.app.studio.view.sig_num = sig_num;
    sh.app.studio.snap_index = snap_index;
}

#[test]
fn create_midi_adds_a_midi_track_with_a_snapped_clip_named_midi_clip() {
    // JUCE runQuickAction("midi"): a MIDI track, a clip "MIDI Clip" at the playhead snapped to the grid, length 4 bars
    let (_g, dir) = setup("create-midi");
    let mut sh = shell_with_project(&dir);
    let tracks_before = sh.app.studio.tracks.len();
    let clips_before = sh.app.studio.clips.len();
    set_timing(&mut sh, 5.4, 4, 3); // grid 1 beat: 5.4 snaps to 5
    press_create_midi(&mut sh);

    assert_eq!(
        sh.app.studio.tracks.len(),
        tracks_before + 1,
        "one track added"
    );
    let row = sh
        .app
        .studio
        .tracks
        .iter()
        .position(|t| t.header.name == "MIDI Track")
        .expect("the new track is a MIDI Track");
    assert_eq!(sh.app.studio.tracks[row].kind, RowKind::Midi);
    assert_eq!(
        sh.app.studio.clips.len(),
        clips_before + 1,
        "one clip added"
    );
    let clip = sh
        .app
        .studio
        .clips
        .iter()
        .find(|c| c.row == row)
        .expect("the clip is on the new track");
    assert_eq!(clip.name, "MIDI Clip");
    assert_eq!(clip.start, 5.0, "the playhead snapped to the 1-beat grid");
    assert_eq!(clip.length, 16.0, "4 bars of 4/4");
    assert!(clip.selected, "the new clip is selected");
    assert_eq!(
        sh.app.studio.clips.iter().filter(|c| c.selected).count(),
        1,
        "only the new clip is selected"
    );
    assert_eq!(sh.app.screen, Screen::Studio);
    assert_eq!(sh.app.studio.open_page, 2, "the MIDI editor opens");
}

#[test]
fn create_midi_uses_the_playhead_unchanged_when_snap_is_off_and_the_bar_length_of_the_signature() {
    let (_g, dir) = setup("create-midi-off");
    let mut sh = shell_with_project(&dir);
    set_timing(&mut sh, 5.4, 3, 0); // snap off, 3/4
    press_create_midi(&mut sh);
    let row = sh
        .app
        .studio
        .tracks
        .iter()
        .position(|t| t.header.name == "MIDI Track")
        .expect("a MIDI Track");
    let clip = sh.app.studio.clips.iter().find(|c| c.row == row).unwrap();
    assert_eq!(clip.start, 5.4);
    assert_eq!(clip.length, 12.0, "4 bars of 3/4");
}

#[test]
fn one_undo_removes_the_create_midi_track_and_its_clip_together() {
    let (_g, dir) = setup("create-midi-undo");
    let mut sh = shell_with_project(&dir);
    let tracks_before = sh.app.studio.tracks.len();
    let clips_before = sh.app.studio.clips.len();
    set_timing(&mut sh, 0.0, 4, 3);
    press_create_midi(&mut sh);
    assert_eq!(sh.app.studio.tracks.len(), tracks_before + 1);
    assert!(sh.app.undo(), "the action can be undone");
    assert_eq!(
        sh.app.studio.tracks.len(),
        tracks_before,
        "the track is gone after one undo"
    );
    assert_eq!(
        sh.app.studio.clips.len(),
        clips_before,
        "the clip is gone after the same undo"
    );
}

// ---- regression tests for Batch 1 (Create Beat, sample folders, Last Export, Recent Activity) ----

/// Presses the Create Beat quick card on the Home page.
fn press_create_beat(sh: &mut StudioShell) {
    dashboard(sh);
    press_home(sh, &DashAction::CreateBeat);
    sh.pump(Some(Duration::ZERO));
}

#[test]
fn create_beat_adds_one_pattern_to_an_empty_rack_and_no_more_on_a_second_press() {
    // JUCE runQuickAction("beat"): a pattern is added only when the rack has none; then the Beat Station (tab 4) opens
    let (_g, dir) = setup("create-beat");
    let mut sh = shell_with_project(&dir);
    assert!(
        sh.app.studio.rack.patterns.is_empty(),
        "the fixture has no pattern"
    );
    press_create_beat(&mut sh);
    assert_eq!(sh.app.studio.rack.patterns.len(), 1, "one pattern is added");
    assert_eq!(sh.app.screen, Screen::Studio);
    assert_eq!(sh.app.studio.open_page, 5, "the Beat Station opens (tab 4)");
    press_create_beat(&mut sh);
    assert_eq!(
        sh.app.studio.rack.patterns.len(),
        1,
        "a second press adds no pattern"
    );
}

#[test]
fn removing_the_last_sample_folder_and_rescanning_changes_the_sample_list() {
    let (_g, dir) = setup("folders-remove");
    let first = dir.join("first");
    let second = dir.join("second");
    for (folder, file) in [(&first, "kick.wav"), (&second, "snare.wav")] {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join(file), b"RIFF").unwrap();
    }
    let mut sh = shell(&dir);
    go_to(&mut sh, SAMPLES_PAGE);
    for folder in [&first, &second] {
        ANSWER.with(|a| *a.borrow_mut() = folder.display().to_string());
        press_on(&mut sh, SAMPLES_PAGE, &DashAction::AddSampleFolder);
        settle(&mut sh);
    }
    let names = |sh: &StudioShell| -> Vec<String> {
        sh.app
            .dashboard
            .samples
            .iter()
            .map(|s| s.name.clone())
            .collect()
    };
    assert_eq!(sh.app.dashboard.sample_folders.len(), 2);
    assert!(names(&sh).contains(&"kick.wav".to_string()));
    assert!(names(&sh).contains(&"snare.wav".to_string()));

    // remove last: the second folder goes, its samples leave the list, the first folder's stay
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::RemoveSampleFolder);
    settle(&mut sh);
    assert_eq!(sh.app.dashboard.sample_folders.len(), 1);
    assert!(sh.app.dashboard.sample_folders[0].ends_with("first"));
    assert!(names(&sh).contains(&"kick.wav".to_string()));
    assert!(
        !names(&sh).contains(&"snare.wav".to_string()),
        "the removed folder's sample leaves the list: {:?}",
        names(&sh)
    );

    // rescan: a file added to a kept folder shows up
    std::fs::write(first.join("hat.wav"), b"RIFF").unwrap();
    assert!(
        !names(&sh).contains(&"hat.wav".to_string()),
        "not scanned yet"
    );
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::RescanSamples);
    settle(&mut sh);
    assert!(
        names(&sh).contains(&"hat.wav".to_string()),
        "the rescan lists the new file: {:?}",
        names(&sh)
    );

    // removing everything leaves no folder, and a further remove says so
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::RemoveSampleFolder);
    settle(&mut sh);
    assert!(sh.app.dashboard.sample_folders.is_empty());
    press_on(&mut sh, SAMPLES_PAGE, &DashAction::RemoveSampleFolder);
    settle(&mut sh);
    assert_eq!(
        sh.app.dashboard.sample_status,
        "There is no sample folder to remove."
    );
}

#[test]
fn a_finished_stem_batch_is_the_last_export_and_is_logged_by_its_folder() {
    // the record rule is `stem_batch_record`; this checks what the Dashboard keeps and logs from it
    let (_g, dir) = setup("stem-record");
    let mut sh = shell(&dir);
    let folder = dir.join("stems-out");
    let rec = yamaar_app::export_summary::stem_batch_record(
        Some(&folder),
        &[2.0, 4.5],
        false,
        dash::now_secs(),
    )
    .expect("a finished batch is kept");
    sh.app.record_export(rec.clone());
    let kept = sh
        .app
        .dashboard
        .last_export
        .clone()
        .expect("the Last Export card has the batch");
    assert_eq!(kept.file, folder.display().to_string());
    assert_eq!(kept.format, "2 stem file(s)");
    assert_eq!(kept.seconds, 4.5);
    assert_eq!(
        sh.app.dashboard.activity.first().map(|a| a.1.clone()),
        Some("Exported stems-out".to_string())
    );
    // a cancelled batch leaves the card and the log as they were
    let before = sh.app.dashboard.activity.len();
    assert!(
        yamaar_app::export_summary::stem_batch_record(Some(&folder), &[1.0], true, 1).is_none()
    );
    assert_eq!(sh.app.dashboard.activity.len(), before);
    assert_eq!(sh.app.dashboard.last_export, Some(rec));
}

#[test]
fn recent_activity_logs_opened_saved_and_successful_exports_newest_first() {
    let (_g, dir) = setup("activity");
    let path = saved_empty_project(&dir, "song");
    let mut sh = shell(&dir);
    // open: the request goes through the same path as the Browser and the Dashboard
    sh.app
        .project_requests
        .push(ProjectRequest::OpenFile(path.display().to_string()));
    sh.pump(Some(Duration::ZERO));
    assert_eq!(
        sh.app.dashboard.activity.first().map(|a| a.1.clone()),
        Some("Opened song.json".to_string()),
        "{:?}",
        sh.app.dashboard.activity
    );
    // save: a project saved by an older version is converted only on the second Save (ADR-0006), so the first Save
    // writes nothing and logs nothing, and the second one writes and logs "Saved"
    sh.app.save_requested = true;
    sh.pump(Some(Duration::ZERO));
    assert!(
        sh.app
            .studio
            .status_message
            .contains("Save again to confirm"),
        "{}",
        sh.app.studio.status_message
    );
    assert_eq!(
        sh.app.dashboard.activity.len(),
        1,
        "the first Save logs nothing"
    );
    sh.app.save_requested = true;
    sh.pump(Some(Duration::ZERO));
    assert_eq!(
        sh.app
            .dashboard
            .activity
            .iter()
            .map(|a| a.1.as_str())
            .collect::<Vec<_>>(),
        vec!["Saved song.json", "Opened song.json"],
        "newest first"
    );
    // a failed export is logged with its reason (as the original does), a successful one with its file
    let failed = yamaar_ui::dashboard::ExportRecord {
        file: String::new(),
        format: String::new(),
        seconds: 0.0,
        ok: false,
        error: "disk full".into(),
        when: 1,
    };
    sh.app.record_export(failed);
    assert_eq!(
        sh.app.dashboard.activity.first().map(|a| a.1.clone()),
        Some("Export failed: disk full".to_string())
    );
    assert_eq!(sh.app.dashboard.activity.len(), 3);
    let ok = yamaar_ui::dashboard::ExportRecord {
        file: dir.join("mix.wav").display().to_string(),
        format: "WAV".into(),
        seconds: 1.0,
        ok: true,
        error: String::new(),
        when: 2,
    };
    sh.app.record_export(ok);
    assert_eq!(
        sh.app.dashboard.activity.first().map(|a| a.1.clone()),
        Some("Exported mix.wav".to_string())
    );
    assert_eq!(sh.app.dashboard.activity.len(), 4);
}

#[test]
fn the_wheel_over_the_recent_list_scrolls_that_list() {
    let (_g, dir) = setup("wheel");
    let mut sh = shell(&dir);
    dashboard(&mut sh);
    sh.app.dashboard.recent_count = 30;
    sh.app.dashboard.recent = (0..25)
        .map(|i| (format!("Song {i}"), format!("/p/song{i}.yamaarproject")))
        .collect();
    let card = dash::recent_card(&sh.app.dashboard);
    let (x, y) = (card.x + card.w / 2.0, card.y + card.h / 2.0);
    assert_eq!(sh.app.dashboard.recent_scroll, 0);
    assert!(sh.app.wheel(x, y, 0.0, 1.0), "the wheel moves the list");
    assert!(
        sh.app.dashboard.recent_scroll > 0,
        "{}",
        sh.app.dashboard.recent_scroll
    );
    let max = dash::recent_list_len(&sh.app.dashboard)
        .saturating_sub(dash::recent_rows(&sh.app.dashboard));
    for _ in 0..20 {
        sh.app.wheel(x, y, 0.0, 1.0);
    }
    assert_eq!(
        sh.app.dashboard.recent_scroll, max,
        "the list stops at its last row"
    );
}

#[test]
fn open_project_lists_every_project_and_its_browse_button_asks_for_a_file() {
    let (_g, dir) = setup("browse");
    let mut sh = shell(&dir);
    dashboard(&mut sh);
    press_home(&mut sh, &DashAction::ToggleAllProjects);
    assert!(sh.app.dashboard.show_all, "the all-projects list is shown");
    press_home(&mut sh, &DashAction::BrowseProject);
    assert!(
        matches!(
            sh.app.project_requests.as_slice(),
            [ProjectRequest::BrowseOpen]
        ),
        "{:?}",
        sh.app.project_requests
    );
}

#[test]
fn a_fresh_start_has_the_new_defaults() {
    let (_g, dir) = setup("defaults");
    let st: DashboardState = shell(&dir).app.dashboard.clone();
    assert!(st.browser_open_on_start);
    assert!(st.favorite_samples.is_empty() && st.recent_samples.is_empty());
    assert_eq!(st.zoom_percent, 100);
    assert!(st.zoom_automatic);
}
