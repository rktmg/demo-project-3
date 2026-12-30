//! The Dashboard: its state, its actions and the rules behind its lists. What is drawn and where is in the modules below
//! this one: `kit` (the design system), `surface` (the size it is laid out for), `nav`, `home` and one module per page.
//! Every page is a list of controls (`Ctl`): drawing, clicks, tips and tests all read that one list, so what is seen is
//! what can be pressed. Input: `app/dashboard_ui.rs`. Compared with the reference: `docs/status/DASHBOARD-PARITY.md`.

pub mod kit;
pub mod summary;
pub mod surface;

mod ctl;
mod home;
mod nav;

pub(crate) mod about;
pub(crate) mod interface;
pub(crate) mod learn;
pub(crate) mod options;
pub(crate) mod quick_start;
pub(crate) mod samples;
pub(crate) mod settings_page;
pub(crate) mod status;
pub(crate) mod templates;

pub use ctl::{Ctl, CtlLook};
pub use home::*;
pub use interface::*;
pub use nav::*;
pub use samples::sample_rows_visible;
pub use settings_page::settings_panel;
pub use summary::ProjectSummary;

use crate::glyphs::Glyph;
use crate::lcd::UiFonts;
use crate::palette::Palette;
use std::collections::HashMap;
use yamaar_gfx::{Canvas, Color};

pub const NAV_ITEMS: [(&str, Glyph); 11] = [
    ("Home", Glyph::Home),
    ("Project Templates", Glyph::NewFile),
    ("Quick Start", Glyph::Play),
    ("Plugin Manager", Glyph::Effects),
    ("Samples", Glyph::Samples),
    ("Studio Status", Glyph::Info),
    ("Tutorials & Updates", Glyph::Notes),
    ("Dashboard Settings", Glyph::Settings),
    ("Interface", Glyph::Spectrum),
    ("Settings", Glyph::Settings),
    ("About", Glyph::Info),
];

/// The stored id of each navigation entry, in the order of `NAV_ITEMS` (favourite sections are kept by id).
pub const SECTION_IDS: [&str; 11] = [
    "home",
    "templates",
    "quickstart",
    "plugins",
    "samples",
    "status",
    "tutorials",
    "dashsettings",
    "interface",
    "settings",
    "about",
];

/// The Home cards the Dashboard Settings can hide, in the order of their toggles.
pub const CARD_COUNT: usize = 7;
pub const CARD_NAMES: [&str; CARD_COUNT] = [
    "Welcome",
    "Continue last project",
    "Recent projects",
    "Pinned projects",
    "Recent activity",
    "Last export",
    "Quick access",
];
pub const CARD_WELCOME: usize = 0;
pub const CARD_CONTINUE: usize = 1;
pub const CARD_RECENT: usize = 2;
pub const CARD_PINNED: usize = 3;
pub const CARD_ACTIVITY: usize = 4;
pub const CARD_EXPORT: usize = 5;
pub const CARD_QUICK: usize = 6;

/// The ids of the Quick Access actions, in the order of the original's `quickActions()` (its toggles and Quick Start tiles).
pub const QUICK_IDS: [&str; 7] = [
    "beat",
    "record",
    "midi",
    "importAudio",
    "importMidi",
    "mix",
    "master",
];
/// The Quick Access actions a new install shows on Home, in the original's default order.
pub const QUICK_DEFAULT: [&str; 5] = ["beat", "midi", "record", "importAudio", "mix"];

/// The order the Quick Access actions are kept and shown in, whatever order they were switched on in: the five defaults
/// first (as Home has always shown them), then the other actions in the original's order.
pub fn usual_quick_order() -> Vec<&'static str> {
    QUICK_DEFAULT
        .iter()
        .copied()
        .chain(
            QUICK_IDS
                .iter()
                .copied()
                .filter(|id| !QUICK_DEFAULT.contains(id)),
        )
        .collect()
}

pub const RECENT_MIN: usize = 3;
pub const RECENT_MAX: usize = 30;
pub const RECENT_DEFAULT: usize = 8;
/// Entries kept in the activity log, and entries the Recent Activity card shows.
pub const ACTIVITY_MAX: usize = 50;
pub const ACTIVITY_SHOWN: usize = 8;

/// The last export: its file (empty when it failed before a file existed), format, duration and outcome.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExportRecord {
    pub file: String,
    pub format: String,
    pub seconds: f64,
    pub ok: bool,
    pub error: String,
    /// Seconds since the Unix epoch when the export finished.
    pub when: u64,
}

#[derive(Clone, Debug)]
pub struct DashboardState {
    pub project_name: String,
    pub page: usize,
    pub show_on_startup: bool,
    /// `showTooltips` of the Interface page (Accessibility card).
    pub tooltips: bool,
    /// `editorOpenOnStart` of the Interface page: the editor panel is shown when the app starts (default on).
    pub editor_on_start: bool,
    /// `highContrast` of the Interface page; applied to the palette by the application.
    pub high_contrast: bool,
    /// How far a text page (Tutorials & Updates, About) is scrolled, in pixels.
    pub scroll: f32,
    /// The Keyboard Shortcuts card of Tutorials & Updates (filled when the page opens).
    pub shortcuts_text: String,
    /// The Plugin Manager page (filled by the application from the plug-in manager back end).
    pub plugins: crate::pluginmgr::PmState,
    /// Recent projects, newest first: (name, path or key the host opens). Filled by the application.
    pub recent: Vec<(String, String)>,
    /// The Home page search field: the typed text (filters the recent projects) and whether it has the keyboard.
    pub search: String,
    pub search_focus: bool,
    /// The Studio Status page's text (filled by the application when the page opens).
    /// The Samples page's list: each sample the sample folders hold, and the selected row.
    pub samples: Vec<SampleEntry>,
    pub sample_selected: Option<usize>,
    /// One line for the Home page's foot, e.g. why a project did not open. Cleared when the Dashboard is shown again.
    pub notice: String,
    /// The colour theme in use (kept in step with the application's theme); the Interface page marks it.
    pub theme_preset: usize,
    /// The saved theme in use, by name. Then no built-in theme is marked as the active one.
    pub theme_active: Option<String>,
    /// Pinned projects in the order they were pinned: (name, path).
    pub pinned: Vec<(String, String)>,
    /// The activity log, newest first: (seconds since the Unix epoch, text). At most `ACTIVITY_MAX` entries.
    pub activity: Vec<(u64, String)>,
    /// The last export, when one has finished.
    pub last_export: Option<ExportRecord>,
    /// How many recent projects the Recent Projects card lists (3 to 30).
    pub recent_count: usize,
    /// Which Home cards are shown (see `CARD_*`).
    pub cards: [bool; CARD_COUNT],
    /// The Quick Access actions shown on Home, by id (see `QUICK_IDS`), in their usual order.
    pub quick: Vec<String>,
    /// The navigation sections listed first (see `SECTION_IDS`).
    pub favorite_sections: Vec<String>,
    /// The Dashboard layout: compact (true) or comfortable (false). Tightens the rows of the project lists.
    pub compact: bool,
    /// Whether the open project has changes no Save has written (shown on Home and in the navigation).
    pub unsaved: bool,
    /// True when the open project has a file on disk (JUCE's Continue rule: such a project stays on screen).
    pub project_on_disk: bool,
    /// Open Project's list: every remembered project (name, key), newest modified first. Filled by the application.
    pub all_projects: Vec<(String, String)>,
    /// True while Home lists every project (Open Project) instead of the recent ones.
    pub show_all: bool,
    /// The first visible row of the project list (wheel over the card moves it).
    pub recent_scroll: usize,
    /// Quick Access on the Samples page: the search text, the category (index into `SAMPLE_CATEGORIES`, 0 = all) and the
    /// view (0 = all, 1 = favourites, 2 = recently used, see `SAMPLE_VIEWS`).
    pub sample_search: String,
    pub sample_search_focus: bool,
    pub sample_category: usize,
    pub sample_view: usize,
    /// The first visible row of the Samples list.
    pub sample_scroll: usize,
    /// Favourite and recently used samples, by file path (newest first for the recent list).
    pub favorite_samples: Vec<String>,
    pub recent_samples: Vec<String>,
    /// The sample folders the Samples page lists (the Browser's sample folders, shared).
    pub sample_folders: Vec<String>,
    /// The Projects library folder (C-b), if the user has chosen one; shown and changed on Dashboard Settings.
    pub library_root: Option<String>,
    /// One line for the Samples page: the count, the scan state, or the result of the last action.
    pub sample_status: String,
    /// Project template choices: the selected template, the name field, tempo, time signature index, metronome.
    pub template_selected: usize,
    pub template_name: String,
    pub template_name_focus: bool,
    pub template_bpm: f64,
    pub template_sig: usize,
    pub template_metronome: bool,
    /// The custom templates (name, file path), in the order they are listed.
    pub custom_templates: Vec<(String, String)>,
    /// Interface: the saved themes' names (sorted), the theme name field and its focus, the saved theme selected in
    /// the list, the colour the picker edits (when open), the custom colours in use, and the line under the cards.
    pub theme_names: Vec<String>,
    pub theme_name: String,
    pub theme_name_focus: bool,
    pub theme_selected: Option<usize>,
    pub theme_picker: Option<PickerTarget>,
    /// The picker's hex field (`AARRGGBB`, matching `palette::colour_text`), and whether it is being typed into.
    pub picker_hex: String,
    pub picker_hex_focus: bool,
    pub theme_custom_bg: Option<Color>,
    pub theme_custom_acc: Option<Color>,
    pub theme_status: String,
    /// The custom template whose deletion is waiting for an answer (its index in `custom_templates`).
    pub template_delete_pending: Option<usize>,
    /// The three Studio Status cards (refreshed by the application while the page is shown).
    pub status_audio: String,
    pub status_midi: String,
    pub status_system: String,
    /// Device lines the app layer reads for the Studio Status page (audio device, MIDI ports, system figures).
    pub device_audio: String,
    pub device_midi: String,
    pub device_system: String,
    /// The Interface page's UI scale: the percentage in use and whether it follows the screen automatically.
    pub zoom_percent: i32,
    pub zoom_automatic: bool,
    /// The Interface page's "Browser panel open at start" (default on, as the original).
    pub browser_open_on_start: bool,
    /// What the listed project files hold, by path (read in the background by the application).
    pub summaries: HashMap<String, ProjectSummary>,
    /// When the listed project files were last saved, by path (seconds since the Unix epoch).
    pub modified: HashMap<String, u64>,
    /// The open project: what it holds, and its file.
    pub open_summary: Option<ProjectSummary>,
    pub open_key: Option<String>,
    /// What each built-in template makes, in the order of `TEMPLATES`.
    pub template_previews: Vec<ProjectSummary>,
    /// Key of a new project: 0 = no key, 1..=12 = C..B; the scale is an index into `KEY_SCALES`.
    pub template_key: usize,
    pub template_scale: usize,
    /// Rate, channels and seconds of the chosen sample, when the file can be read.
    pub sample_info: Option<(f64, i64, f64)>,
    /// The interface language in use, and how many are installed.
    pub language: String,
    pub languages: usize,
    /// The colour picker's part the pointer holds: the square (true) or the hue strip.
    pub picker_drag: Option<bool>,
    /// The pointer, in Dashboard coordinates.
    pub hover: Option<(f32, f32)>,
}

/// The keys a new project can start in (the piano roll lights them up and can snap to them).
pub const KEY_NAMES: [&str; 13] = [
    "No key", "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
/// The scales offered with a key: the first of `yamaar_midi::scales::ALL_SCALES`.
pub const KEY_SCALES: usize = 8;

/// A file dialog the Dashboard asks the host to show (the answer comes back to the same action).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DashDialog {
    /// Import a Standard MIDI file as MIDI tracks.
    ImportMidi,
    /// Add a folder of samples to the sample folders.
    AddSampleFolder,
    /// Import a theme file (`.yamtheme`) into the saved themes and apply it.
    ImportTheme,
    /// Export the current theme to a file the user chooses.
    ExportTheme,
    /// Choose the Projects library folder (C-b).
    ChooseLibraryFolder,
}

/// The time signatures the template settings offer (numerator, denominator), as the original's list.
pub const TIME_SIGNATURES: [(i64, i64); 8] = [
    (2, 4),
    (3, 4),
    (4, 4),
    (5, 4),
    (6, 4),
    (7, 8),
    (6, 8),
    (12, 8),
];

/// The tempo range of the template settings (the original's slider).
pub const TEMPO_MIN: f64 = 20.0;
pub const TEMPO_MAX: f64 = 300.0;

/// The Samples page's category names, in the order of the original's category list (the first is "All categories").
pub const SAMPLE_CATEGORIES: [&str; 11] = [
    "All categories",
    "Kicks",
    "Snares",
    "Claps",
    "Hats",
    "Percussion",
    "Bass",
    "Vocals",
    "Loops",
    "FX",
    "Other",
];

/// The Samples page's views, in the original's order.
pub const SAMPLE_VIEWS: [&str; 3] = ["All", "Favorites", "Recently used"];

/// The most samples the recently used list keeps (the original's `recentSamples` limit).
pub const RECENT_SAMPLES_MAX: usize = 30;
/// The most favourite samples kept (the original's `favoriteSamples` limit).
pub const FAVORITE_SAMPLES_MAX: usize = 2000;

/// A sample as the Samples page lists it: its name, path, folder, category and size.
#[derive(Clone, Debug, PartialEq)]
pub struct SampleEntry {
    pub name: String,
    pub key: String,
    pub folder: String,
    pub category: String,
    pub size: u64,
}

/// The indices (into `samples`) of the rows the Samples page lists, in the order it lists them: the view decides which
/// samples and in what order (all in the folders' order, the favourites, or the recently used newest first), then the
/// category and the search text filter them.
pub fn sample_rows(st: &DashboardState) -> Vec<usize> {
    let q = st.sample_search.trim().to_lowercase();
    let category = SAMPLE_CATEGORIES[st.sample_category.min(SAMPLE_CATEGORIES.len() - 1)];
    let candidates: Vec<usize> = match st.sample_view {
        1 => st
            .samples
            .iter()
            .enumerate()
            .filter(|(_, s)| st.favorite_samples.contains(&s.key))
            .map(|(i, _)| i)
            .collect(),
        2 => st
            .recent_samples
            .iter()
            .filter_map(|k| st.samples.iter().position(|s| s.key == *k))
            .collect(),
        _ => (0..st.samples.len()).collect(),
    };
    candidates
        .into_iter()
        .filter(|&i| {
            let s = &st.samples[i];
            (st.sample_category == 0 || s.category == category)
                && (q.is_empty()
                    || s.name.to_lowercase().contains(&q)
                    || s.folder.to_lowercase().contains(&q))
        })
        .collect()
}

/// The original's category rule for a sample: the first category whose words the file name or its folder contains (lower
/// case), else "Other". The word lists are the original's; this is a native re-implementation of the same rule.
pub fn sample_category(name: &str, folder: &str) -> &'static str {
    let n = format!("{name} {folder}").to_lowercase();
    const RULES: [(&str, &[&str]); 9] = [
        ("Kicks", &["kick", "bd", "bassdrum"]),
        ("Snares", &["snare", "sd", "rim"]),
        ("Claps", &["clap", "snap"]),
        ("Hats", &["hat", "hh", "hihat", "cymbal", "ride", "crash"]),
        ("Percussion", &["perc", "tom", "conga", "shaker", "bongo"]),
        ("Bass", &["bass", "808", "sub"]),
        ("Vocals", &["vox", "vocal", "voice"]),
        ("Loops", &["loop", "bpm"]),
        ("FX", &["fx", "riser", "sweep", "impact", "noise"]),
    ];
    for (category, words) in RULES {
        if words.iter().any(|w| n.contains(w)) {
            return category;
        }
    }
    "Other"
}

/// The sample size as the original shows it: bytes, KB, MB or GB with one decimal (two for GB).
pub fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.1} KB", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / (KB * KB))
    } else {
        format!("{:.2} GB", b / (KB * KB * KB))
    }
}

/// What a Dashboard button does (the application carries it out).
#[derive(Clone, Debug, PartialEq)]
pub enum DashAction {
    NewProject,
    OpenProject,
    /// Keeps the workspace when the project is in use, else opens the newest recent project.
    Continue,
    /// The n-th row of the (filtered) recent list.
    Recent(usize),
    /// The n-th project template of `TEMPLATES`.
    Template(usize),
    CreateBeat,
    CreateMidi,
    RecordAudio,
    ImportAudio,
    StartMixing,
    ToggleStartup,
    OpenSamples,
    /// The n-th sample of the Samples page: selects it and plays it (as the Browser's auto-preview does).
    SelectSample(usize),
    /// Plays the selected sample again.
    PlaySample,
    /// Stops the preview.
    StopSample,
    /// Pins or unpins the n-th row of the recent list.
    TogglePin(usize),
    /// Opens the n-th pinned project.
    OpenPinned(usize),
    /// Shows the last export's file in its folder (only when `export_can_reveal`).
    ShowExport,
    /// Shows or hides the n-th Home card (`CARD_*`).
    ToggleCard(usize),
    /// Lists or unlists the n-th Quick Access action (`QUICK_IDS`).
    ToggleQuick(usize),
    /// Moves the recent-projects count by this many (clamped to 3 to 30).
    RecentCount(i32),
    /// Switches between the comfortable and the compact layout.
    ToggleLayout,
    /// Lists or unlists the n-th navigation section first (`SECTION_IDS`).
    ToggleFavorite(usize),
    /// Removes every pinned project (the projects stay).
    UnpinAll,
    /// Starts typing the open picker's hex field (`AARRGGBB`); no-op when no picker is open.
    FocusPickerHex,
    /// Quick Access: import a Standard MIDI file as MIDI tracks (a file dialog asks for it).
    ImportMidi,
    /// Quick Access: select the Master track and open its insert chain.
    StartMastering,
    /// Open Project: lists every remembered project with search (again: back to the recent list).
    ToggleAllProjects,
    /// Open Project's "Browse for a file...": the file dialog, for a project outside the list.
    BrowseProject,
    /// Moves the project list's first row by this many rows (the wheel over the card).
    ScrollProjects(i32),
    /// Selects the n-th project template (its card). Creating needs the Create button.
    SelectTemplate(usize),
    /// Creates a project from the selected template with the settings on the page.
    CreateFromTemplate,
    /// Moves the tempo by this many BPM (clamped to 20 to 300).
    TemplateBpm(i32),
    /// Moves the time signature by this many steps through `TIME_SIGNATURES` (clamped).
    TemplateSignature(i32),
    /// Turns the metronome of the new project on or off.
    TemplateMetronome,
    /// Focuses the template name field (typing goes there until Enter or a click elsewhere).
    FocusTemplateName,
    /// Saves the open project as a custom template (named from the name field, else the project's name).
    SaveCustomTemplate,
    /// Asks before deleting the n-th custom template (the file is removed only after Yes).
    DeleteCustomTemplate(usize),
    /// The answer to that question: Yes removes the file, No keeps it.
    ConfirmDeleteTemplate,
    CancelDeleteTemplate,
    /// Samples: focuses the search field.
    FocusSampleSearch,
    /// Samples: the category moves by this many steps (wraps around).
    SampleCategory(i32),
    /// Samples: the view moves by this many steps (wraps around).
    SampleView(i32),
    /// Samples: moves the first visible row by this many rows.
    ScrollSamples(i32),
    /// Samples: marks or unmarks the n-th listed sample as a favourite.
    ToggleFavoriteSample(usize),
    /// Samples: adds the selected sample to the Beat Station as a new channel that plays it.
    AddSampleToBeat,
    /// Samples: shows the selected sample's file in its folder.
    ShowSampleFile,
    /// Samples: a file dialog adds a folder of samples to the Browser's sample folders.
    AddSampleFolder,
    /// Samples: removes the last sample folder added (the files stay).
    RemoveSampleFolder,
    /// Samples: reads the sample folders again.
    RescanSamples,
    /// Dashboard Settings: a file dialog chooses the Projects library folder (C-b).
    ChooseLibraryFolder,
    /// Dashboard Settings: clears the Projects library folder, if one is set.
    ClearLibraryFolder,
    /// Interface: the UI scale moves by this many percentage points (clamped to 75..150, in 5 steps).
    ZoomStep(i32),
    /// Interface: the UI scale follows the screen (true) or is set by hand (false).
    ZoomAutomatic(bool),
    /// Interface: "Browser panel open at start".
    ToggleBrowserOnStart,
    /// Interface: opens the colour picker for the background (true) or the accent (false), or closes it.
    PickThemeColour(bool),
    /// Interface: drops the custom colours and goes back to the preset's own.
    ResetThemeColours,
    /// Interface: focuses the theme name field.
    FocusThemeName,
    /// Interface: saves the current theme under the name in the field.
    SaveTheme,
    /// Interface: selects the n-th saved theme in the list.
    SelectTheme(usize),
    /// Interface: applies the selected saved theme.
    ApplyTheme,
    /// Interface: deletes the selected saved theme.
    DeleteTheme,
    /// Interface: import a theme file (a file dialog asks for it).
    ImportTheme,
    /// Interface: export the current theme (a file dialog asks for the place).
    ExportTheme,
    /// Shows a page of the Dashboard (its index in `NAV_ITEMS`).
    GoToPage(usize),
    /// Leaves the Dashboard; the open project stays as it is.
    BackToWorkspace,
    /// Starts typing in the Home page's search field.
    FocusSearch,
    /// Unpins the n-th pinned project.
    Unpin(usize),
    /// Templates: the key moves by this many steps through `KEY_NAMES` (wraps around).
    TemplateKey(i32),
    /// Templates: the scale moves by this many steps (wraps around).
    TemplateScale(i32),
    /// Interface: uses the n-th colour theme.
    SetTheme(usize),
    ToggleTooltips,
    ToggleEditorOnStart,
    ToggleContrast,
    /// Interface: the next installed language.
    NextLanguage,
}

/// The project templates (name, what it makes), in the order of the Project Templates page.
pub const TEMPLATES: [(&str, &str); 6] = [
    ("Empty Project", "A clean start: only the Master track."),
    ("Beat Making", "Beat Station drum kit with a starting beat and a fill, a pattern track, a drum bus with compression and a bass track."),
    ("Music Production", "A full song layout: a drums folder, bass, keys and lead MIDI tracks, vocals, and reverb / delay returns with sends."),
    ("Recording", "Four audio tracks on inputs 1 to 4, ready to arm and record, with the metronome on and a one bar count-in."),
    ("Mixing and Mastering", "Eight audio tracks with EQ and compressor inserts, a drum bus folder, a reverb return and a master chain."),
    ("MIDI Production", "Four MIDI tracks with four-bar clips, the metronome on and scale snap ready for the piano roll."),
];

/// The Quick Access actions: the button label, the action and the original's description (its tooltip and Quick Start
/// tile text), in the order of `QUICK_IDS`.
pub const QUICK_LABELS: [(&str, DashAction); 7] = [
    ("Create Beat", DashAction::CreateBeat),
    ("Record Audio", DashAction::RecordAudio),
    ("Create MIDI", DashAction::CreateMidi),
    ("Import Audio", DashAction::ImportAudio),
    ("Import MIDI", DashAction::ImportMidi),
    ("Start Mixing", DashAction::StartMixing),
    ("Start Mastering", DashAction::StartMastering),
];

/// The original's description of each Quick Access action (`DashboardView::quickActions()`), in the order of `QUICK_IDS`.
pub const QUICK_DESCRIPTIONS: [&str; 7] = [
    "Opens the Beat Station to program drums (a pattern is made when there is none).",
    "Arms an audio track (a new one when there is none) - press Record to start.",
    "Adds a MIDI track with an empty clip and opens it in the MIDI Editor.",
    "Imports an audio file onto an audio track (the workspace's import).",
    "Imports a Standard MIDI file as new MIDI tracks.",
    "Opens the Mixer.",
    "Selects the Master track and opens its insert chain (Plugins).",
];

/// The project list the Home card shows: the recent projects, or every remembered project while Open Project is on.
pub fn project_list(st: &DashboardState) -> &[(String, String)] {
    if st.show_all {
        &st.all_projects
    } else {
        &st.recent
    }
}

/// The rows the list holds: the projects that match the search. The count from the settings applies to the recent list
/// only; Open Project and a search list every match, as the original does.
pub fn recent_list_len(st: &DashboardState) -> usize {
    let matches = recent_matches(st).len();
    if st.show_all || !st.search.trim().is_empty() {
        matches
    } else {
        matches.min(st.recent_count.clamp(RECENT_MIN, RECENT_MAX))
    }
}

/// The projects of the list that match the search text (in the list's order).
pub fn recent_matches(st: &DashboardState) -> Vec<&(String, String)> {
    let q = st.search.trim().to_lowercase();
    project_list(st)
        .iter()
        .filter(|(n, _)| q.is_empty() || n.to_lowercase().contains(&q))
        .collect()
}

/// The navigation entries in the order they are listed: the favourite sections first, the others after them in their
/// usual order. Returns the page index of each row.
pub fn nav_order(favorites: &[String]) -> Vec<usize> {
    let is_fav = |i: usize| favorites.iter().any(|f| f == SECTION_IDS[i]);
    (0..NAV_ITEMS.len())
        .filter(|&i| is_fav(i))
        .chain((0..NAV_ITEMS.len()).filter(|&i| !is_fav(i)))
        .collect()
}

/// Whether "Show in folder" can be used: the last export succeeded and its file (or its folder, for stems) is still there.
pub fn export_can_reveal(st: &DashboardState) -> bool {
    st.last_export
        .as_ref()
        .is_some_and(|e| e.ok && !e.file.is_empty() && std::path::Path::new(&e.file).exists())
}

/// Seconds since the Unix epoch now.
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The original's `timeAgo`: "-" for no time, "just now", "N min ago", "N h ago", "N days ago" up to a week, then the date
/// ("03 Dec 2026"). The date is in UTC; the original uses the local time zone.
pub fn time_ago(then: u64, now: u64) -> String {
    if then == 0 {
        return "-".into();
    }
    let s = now.saturating_sub(then);
    if s < 60 {
        "just now".into()
    } else if s < 3600 {
        format!("{} min ago", s / 60)
    } else if s < 86_400 {
        format!("{} h ago", s / 3600)
    } else if s < 86_400 * 7 {
        match s / 86_400 {
            1 => "1 day ago".to_string(),
            d => format!("{d} days ago"),
        }
    } else {
        let (y, m, d) = civil_from_days((then / 86_400) as i64);
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        format!("{d:02} {} {y}", MONTHS[(m - 1) as usize])
    }
}

/// One line of Recent Activity, as the original writes it: the time, three spaces, then the text.
pub fn activity_line(when: u64, text: &str, now: u64) -> String {
    format!("{}   {}", time_ago(when, now), text)
}

/// Year, month (1 to 12) and day of a count of days since 1970-01-01 (the proleptic Gregorian calendar).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe as i64 + era * 400;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The Interface page (its index in `NAV_ITEMS`).
pub const INTERFACE_PAGE: usize = 8;
/// The Settings page (the navigation entry "Settings"): the application's settings panel.
pub const SETTINGS_ENTRY: usize = crate::dashboard_pages::SETTINGS_PAGE;

/// The colour the picker edits: the background or the accent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerTarget {
    Background,
    Accent,
}

impl Default for DashboardState {
    fn default() -> Self {
        Self {
            project_name: "Neon Skyline".into(),
            page: 0,
            show_on_startup: true,
            tooltips: true,
            editor_on_start: true,
            high_contrast: false,
            scroll: 0.0,
            shortcuts_text: String::new(),
            plugins: crate::pluginmgr::PmState::default(),
            recent: Vec::new(),
            search: String::new(),
            search_focus: false,
            device_audio: String::new(),
            device_midi: String::new(),
            device_system: String::new(),
            notice: String::new(),
            theme_preset: 0,
            theme_active: None,
            samples: Vec::new(),
            sample_selected: None,
            pinned: Vec::new(),
            activity: Vec::new(),
            last_export: None,
            recent_count: RECENT_DEFAULT,
            cards: [true; CARD_COUNT],
            quick: QUICK_DEFAULT.iter().map(|s| s.to_string()).collect(),
            favorite_sections: Vec::new(),
            compact: false,
            unsaved: false,
            project_on_disk: false,
            all_projects: Vec::new(),
            show_all: false,
            recent_scroll: 0,
            sample_search: String::new(),
            sample_search_focus: false,
            sample_category: 0,
            sample_view: 0,
            sample_scroll: 0,
            favorite_samples: Vec::new(),
            recent_samples: Vec::new(),
            sample_folders: Vec::new(),
            library_root: None,
            sample_status: String::new(),
            template_selected: 0,
            template_name: String::new(),
            template_name_focus: false,
            theme_names: Vec::new(),
            theme_name: String::new(),
            theme_name_focus: false,
            theme_selected: None,
            theme_picker: None,
            picker_hex: String::new(),
            picker_hex_focus: false,
            theme_custom_bg: None,
            theme_custom_acc: None,
            theme_status: String::new(),
            template_bpm: 120.0,
            template_sig: 2,
            template_metronome: false,
            custom_templates: Vec::new(),
            template_delete_pending: None,
            status_audio: String::new(),
            status_midi: String::new(),
            status_system: String::new(),
            zoom_percent: 100,
            zoom_automatic: true,
            browser_open_on_start: true,
            summaries: HashMap::new(),
            modified: HashMap::new(),
            open_summary: None,
            open_key: None,
            template_previews: Vec::new(),
            template_key: 0,
            template_scale: 0,
            sample_info: None,
            language: "English".into(),
            languages: 1,
            picker_drag: None,
            hover: None,
        }
    }
}

pub fn draw_dashboard(c: &mut Canvas, p: &Palette, f: &UiFonts, st: &DashboardState) {
    let mut k = kit::Kit {
        c,
        p,
        f,
        hover: st.hover,
    };
    surface::draw_ground(&mut k);
    let content = surface::content();
    let nav_hover = k.hover;
    // under the navigation nothing of the page is lit, and the page sees the pointer where its content is
    k.hover = st
        .hover
        .filter(|(x, _)| *x >= content.x)
        .map(|(x, y)| (x, y + scroll_of(st)));
    k.c.save();
    k.c.clip_rect(content);
    k.c.translate(0.0, -scroll_of(st));
    crate::dashboard_pages::draw_page(&mut k, st);
    k.c.restore();
    let total = max_scroll(st.page, st) + content.h;
    k.hover = nav_hover;
    let track = yamaar_gfx::Rect::new(content.right() - 10.0, 2.0, 8.0, content.h - 4.0);
    k.scrollbar(track, scroll_of(st), content.h, total);
    nav::draw(&mut k, st);
    draw_notice(&mut k, st, content);
}

/// One line the Dashboard has to say (why a project did not open), over the foot of the page.
fn draw_notice(k: &mut kit::Kit, st: &DashboardState, area: yamaar_gfx::Rect) {
    if st.notice.is_empty() {
        return;
    }
    let w = (k.width(true, &st.notice, kit::T_BODY) + 56.0).min(area.w - 40.0);
    let r = yamaar_gfx::Rect::new(area.x + (area.w - w) * 0.5, area.bottom() - 52.0, w, 36.0);
    crate::lookandfeel::draw_tooltip_box(k.c, k.p, r);
    k.c.stroke_rounded_rect(r, kit::R_CONTROL, 1.0, k.p.warn);
    let g = yamaar_gfx::Rect::new(r.x + 12.0, r.y + 11.0, 14.0, 14.0);
    k.glyph(Glyph::Info, g, k.p.warn);
    k.text(
        true,
        &st.notice,
        yamaar_gfx::Rect::new(r.x + 36.0, r.y, r.w - 48.0, r.h),
        kit::T_BODY,
        crate::lcd::Justify::Left,
        k.p.text,
    );
}

/// How far the page is scrolled now (never past its end, also when the window has grown since).
pub fn scroll_of(st: &DashboardState) -> f32 {
    st.scroll.clamp(0.0, max_scroll(st.page, st))
}

/// How far the page can scroll (0 when it fits).
pub fn max_scroll(page: usize, st: &DashboardState) -> f32 {
    (crate::dashboard_pages::content_bottom(page, st) + kit::GAP - surface::size().1).max(0.0)
}

/// Every control of the page shown, in page coordinates.
pub fn controls(st: &DashboardState) -> Vec<Ctl> {
    crate::dashboard_pages::controls(st.page, st)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_ago_follows_the_original_wording_and_steps() {
        let now = 1_767_225_600 + 30 * 86_400; // 2026-01-31 00:00 UTC
        assert_eq!(time_ago(0, now), "-", "no time");
        assert_eq!(time_ago(now - 10, now), "just now");
        assert_eq!(time_ago(now - 5 * 60, now), "5 min ago");
        assert_eq!(time_ago(now - 3 * 3600, now), "3 h ago");
        assert_eq!(time_ago(now - 2 * 86_400, now), "2 days ago");
        // a week or more: the date, day first, zero padded
        assert_eq!(time_ago(1_767_225_600, now), "01 Jan 2026");
        assert_eq!(time_ago(1_767_225_600 + 9 * 86_400, now), "10 Jan 2026");
    }

    #[test]
    fn civil_dates_across_a_leap_day() {
        // 2024-02-29 is day 19782 since the epoch; 2024-03-01 is the next day
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        assert_eq!(civil_from_days(19_783), (2024, 3, 1));
        assert_eq!(civil_from_days(0), (1970, 1, 1));
    }

    fn sample(name: &str, folder: &str, key: &str) -> SampleEntry {
        SampleEntry {
            name: name.into(),
            key: key.into(),
            folder: folder.into(),
            category: sample_category(name, folder).to_string(),
            size: 0,
        }
    }

    #[test]
    fn the_usual_quick_order_starts_with_the_defaults_and_holds_every_action() {
        let order = usual_quick_order();
        assert_eq!(order.len(), QUICK_IDS.len(), "every action is listed once");
        assert_eq!(&order[..QUICK_DEFAULT.len()], &QUICK_DEFAULT[..]);
        for id in QUICK_IDS {
            assert_eq!(order.iter().filter(|x| **x == id).count(), 1, "{id}");
        }
    }

    #[test]
    fn sample_rows_follow_the_view_then_the_category_and_the_search_text() {
        let mut st = DashboardState {
            samples: vec![
                sample("Kick 01.wav", "Drums", "/s/Drums/Kick 01.wav"),
                sample("Snare Tight.wav", "Drums", "/s/Drums/Snare Tight.wav"),
                sample("Bass Loop.wav", "Loops", "/s/Loops/Bass Loop.wav"),
            ],
            ..DashboardState::default()
        };
        assert_eq!(
            sample_rows(&st),
            vec![0, 1, 2],
            "all samples in the folders' order"
        );

        st.sample_search = "snare".into();
        assert_eq!(sample_rows(&st), vec![1], "the search matches the name");
        st.sample_search = "drums".into();
        assert_eq!(
            sample_rows(&st),
            vec![0, 1],
            "the search matches the folder too"
        );
        st.sample_search.clear();

        st.sample_category = SAMPLE_CATEGORIES
            .iter()
            .position(|c| *c == "Kicks")
            .unwrap();
        assert_eq!(sample_rows(&st), vec![0], "the Kicks category");
        st.sample_category = 0;

        st.favorite_samples = vec!["/s/Loops/Bass Loop.wav".into()];
        st.sample_view = 1;
        assert_eq!(sample_rows(&st), vec![2], "the favourites view");

        st.sample_view = 2;
        st.recent_samples = vec![
            "/s/Drums/Snare Tight.wav".into(),
            "/s/Loops/Bass Loop.wav".into(),
        ];
        assert_eq!(
            sample_rows(&st),
            vec![1, 2],
            "the recently used view, newest first"
        );
    }

    #[test]
    fn sizes_are_read_in_the_largest_fitting_unit() {
        assert_eq!(size_text(512), "512 B");
        assert_eq!(size_text(2048), "2.0 KB");
        assert_eq!(size_text(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(size_text(5 * 1024 * 1024 * 1024), "5.00 GB");
    }
}
