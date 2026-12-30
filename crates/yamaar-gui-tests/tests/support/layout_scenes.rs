//! The screens of the layout lock (`layout_lock.rs`, `layout_lock_text.rs`): how each one is opened, and the file format of
//! the recorded layout in `crates/yamaar-gui-tests/layout/`.
//!
//! Nothing here reads the user's folders, devices or settings: the Browser gets an empty source, projects are made in
//! memory or in a temporary folder of the test.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_model::{Asset, Clip, Project, Track, TrackKind};
use yamaar_ui::app::Screen;
use yamaar_ui::browser::{BrowserSource, Listing};
use yamaar_ui::sidebar::Page;
use yamaar_ui::studio::{self, PanelState};

/// Window sizes every main screen is recorded at: the smallest window, a small laptop, the design size, a desktop and an
/// ultra-wide. The layout itself is never narrower than 1480 points: the first two show it scaled down, with more height.
pub const MAIN_SIZES: &[(u32, u32)] = &[
    (1000, 640),
    (1280, 720),
    (1480, 900),
    (1920, 1080),
    (3440, 1440),
];
/// The sizes of the other screens.
pub const SIDE_SIZES: &[(u32, u32)] = &[(1280, 720), (1480, 900), (1920, 1080)];

pub struct Scene {
    pub name: &'static str,
    pub main: bool,
    pub open: fn(&mut StudioShell),
}

impl Scene {
    pub fn sizes(&self) -> &'static [(u32, u32)] {
        if self.main {
            MAIN_SIZES
        } else {
            SIDE_SIZES
        }
    }

    /// The screen, opened in a fresh shell without a window and drawn once. `None`: this system has no usable font.
    pub fn shell(&self, w: u32, h: u32, dpi: f32) -> Option<StudioShell> {
        studio::set_viewport(1480.0, 900.0);
        studio::set_side_width(325.0);
        studio::set_lower_override(None);
        studio::set_side_collapsed(false);
        studio::set_panel_state(PanelState {
            hidden: false,
            full: false,
            floating: false,
            anim: None,
        });
        let px = |v: u32| (v as f32 * dpi).round() as u32;
        let mut sh = StudioShell::headless_scaled(px(w), px(h), dpi)?;
        sh.app.set_browser_source(Box::new(NoFiles));
        sh.render();
        (self.open)(&mut sh);
        with_theme_colours(&mut sh);
        sh.render();
        Some(sh)
    }
}

/// `YAMAAR_LAYOUT_THEME=<file.yamtheme>` checks the same records with the colours of a theme file. Only the colours are set: the
/// words that name the theme in use belong to `dashboard_themes.rs`.
fn with_theme_colours(sh: &mut StudioShell) {
    let Some(path) = std::env::var_os("YAMAAR_LAYOUT_THEME") else {
        return;
    };
    let text = std::fs::read_to_string(&path).expect("the theme file");
    let t = yamaar_app::theme_file::parse_theme(&text, "the theme").expect("a theme");
    let theme = &mut sh.app.theme;
    theme.set_preset(t.preset);
    theme.set_custom_colours(t.background, t.accent);
    theme.set_theme_colours(t.colours);
    theme.set_high_contrast(t.high_contrast);
}

struct NoFiles;
impl BrowserSource for NoFiles {
    fn list(&self, _section: usize, _folder: Option<&str>) -> Option<Listing> {
        None
    }
}

/// Effects on three channels, so that the insert rows, the Device page and the Plugins page have something to show.
fn with_effects(sh: &mut StudioShell) {
    let chains: [(usize, &[&str]); 3] = [
        (1, &["eq", "compressor"]),
        (3, &["eq", "compressor", "reverb"]),
        (6, &["tune", "reverb"]),
    ];
    for (row, tags) in chains {
        chain(sh, row, tags);
    }
}

fn chain(sh: &mut StudioShell, row: usize, tags: &[&str]) {
    let lane = &mut sh.app.studio.tracks[row].lane;
    lane.inserts = tags.iter().map(|t| (*t).into()).collect();
    lane.insert_off = vec![false; tags.len()];
    lane.insert_params = tags
        .iter()
        .map(|t| yamaar_ui::fxmath::default_params(t).unwrap_or_default())
        .collect();
}

fn lower(sh: &mut StudioShell, page: usize) {
    with_effects(sh);
    sh.app.studio.open_page = page;
}

/// One effect of the Kick track, open on the Plugins page.
fn effect(sh: &mut StudioShell, tag: &str) {
    for (i, t) in sh.app.studio.tracks.iter_mut().enumerate() {
        t.header.selected = i == 1;
    }
    chain(sh, 1, &[tag]);
    sh.app.studio.plugin_sel = 0;
    sh.app.studio.open_page = 3;
}

fn temp_dir() -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("yamaar-layout-lock-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn load(sh: &mut StudioShell, p: &Project, dir: &std::path::Path) {
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
}

/// The "Beat Making" template: a real project with a pattern, a rack and Mixer Inserts.
fn beat_making(sh: &mut StudioShell, page: usize) {
    let dir = temp_dir();
    let p = yamaar_app::templates::build("Beat Making", 140.0, 4);
    load(sh, &p, &dir);
    sh.app.studio.open_page = page;
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Mixer showing every Insert of the project.
fn all_inserts(sh: &mut StudioShell) {
    beat_making(sh, 0);
    sh.app
        .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
}

/// The MIDI Editor on the selected pattern clip.
fn pattern_editor(sh: &mut StudioShell) {
    beat_making(sh, 2);
    for c in sh.app.studio.clips.iter_mut() {
        c.selected = c.pattern != 0;
    }
}

/// An audio clip of eight seconds, selected and open in the Audio Editor, its waveform read.
fn audio_editor(sh: &mut StudioShell) {
    let dir = temp_dir();
    let n = 8000 * 8;
    let mut b = yamaar_media::AudioBuffer::new(8000, 1, n);
    for i in 0..n {
        let t = i as f32 / 8000.0;
        b.channels[0][i] = (t * 900.0).sin() * (-(t % 0.5) * 7.0).exp() * 0.8;
    }
    let wav = dir.join("a.wav");
    let bytes = yamaar_media::wav::write(&b, yamaar_media::SampleFormat::Pcm16, None).unwrap();
    std::fs::write(&wav, bytes).unwrap();
    let mut p = Project::new("layout", "Layout");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    p.assets.push(Asset {
        id: "a".into(),
        storage: "external".into(),
        path: wav.to_string_lossy().into(),
        relative_path: "a.wav".into(),
        sample_rate: 8000.0,
        duration_seconds: 8.0,
        channels: 1,
        raw: yamaar_core::Obj::new(),
    });
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 16.0));
    load(sh, &p, &dir);
    for c in sh.app.studio.clips.iter_mut() {
        c.selected = c.id == 10;
    }
    sh.app.studio.open_page = 4;
    let end = Instant::now() + Duration::from_secs(30);
    while sh.app.studio.audioed.wave.is_none() {
        assert!(Instant::now() < end, "the waveform was not read");
        sh.pump(Some(Duration::from_millis(5)));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn dashboard(sh: &mut StudioShell, page: usize) {
    sh.app.screen = Screen::Dashboard;
    sh.app.dashboard.page = page;
}

/// Presses Full (0), Detach (1) or Hide (2) of the editor and waits for the panel to stop.
fn zone_button(sh: &mut StudioShell, which: usize) {
    let (full, detach, hide) =
        yamaar_ui::editorbar::zone_control_rects(studio::tab_y(), studio::vw());
    let c = [full, detach, hide][which].center();
    sh.app.mouse_down(c.x, c.y);
    sh.app.mouse_up_at(Some((c.x, c.y)));
    for _ in 0..200 {
        sh.app.tick_panel(0.05);
    }
}

/// The Sends editor of the second mixer strip.
fn sends_panel(sh: &mut StudioShell) {
    beat_making(sh, 0);
    sh.render();
    // the Sends row of the second strip
    let x = studio::side_w() + 1.5 * yamaar_ui::mixer::STRIP_W;
    let y = studio::mixer_y() + yamaar_ui::mixer::EFFECTS_BOTTOM + 9.0;
    sh.app.mouse_down(x, y);
    sh.app.mouse_up_at(Some((x, y)));
    assert!(sh.app.sends_panel_view().is_some(), "no Sends editor");
}

fn mixer_graph(sh: &mut StudioShell) {
    beat_making(sh, 0);
    sh.app.open_mixer_graph();
    assert!(sh.app.mixer_graph_open(), "no Mixer Graph");
}

fn settings(sh: &mut StudioShell, section: i32) {
    sh.app.rail_press(Page::Setting);
    sh.app.studio.settings.select_section(section);
}

macro_rules! scenes {
    ($($main:ident $name:literal $open:expr;)*) => {
        &[$(Scene { name: $name, main: scenes!(@ $main), open: $open }),*]
    };
    (@ main) => { true };
    (@ side) => { false };
}

pub const SCENES: &[Scene] = scenes! {
    main "studio-mixer" |s| lower(s, 0);
    main "studio-device" |s| lower(s, 1);
    main "studio-midi-editor" |s| lower(s, 2);
    main "studio-plugins" |s| lower(s, 3);
    main "studio-audio-editor" audio_editor;
    main "studio-beat-station" |s| lower(s, 5);
    main "all-inserts-mixer" all_inserts;
    main "pattern-midi-editor" pattern_editor;
    main "project-beat-station" |s| beat_making(s, 5);
    main "dashboard-home" |s| dashboard(s, 0);
    main "dashboard-templates" |s| dashboard(s, 1);
    main "dashboard-samples" |s| dashboard(s, 4);
    main "dashboard-settings" |s| dashboard(s, 9);
    main "studio-menu-bar" |s| { lower(s, 0); s.set_menu_bar(true); };
    side "studio-editor-full" |s| { lower(s, 0); zone_button(s, 0); };
    side "studio-editor-hidden" |s| { lower(s, 0); zone_button(s, 2); };
    side "studio-side-collapsed" |s| { lower(s, 0); studio::set_side_collapsed(true); };
    side "studio-notes" |s| { s.app.toggle_notes(); s.app.tick(1.0); };
    side "effect-eq" |s| effect(s, "eq");
    side "effect-compressor" |s| effect(s, "compressor");
    side "effect-reverb" |s| effect(s, "reverb");
    side "effect-delay" |s| effect(s, "delay");
    side "effect-tune" |s| effect(s, "tune");
    side "side-projects" |s| s.app.rail_press(Page::Projects);
    side "side-instrument" |s| s.app.rail_press(Page::Instrument);
    side "side-effect" |s| s.app.rail_press(Page::Effect);
    side "side-sample" |s| s.app.rail_press(Page::Sample);
    side "render-window" |s| s.app.show_render_page();
    side "sends-panel" sends_panel;
    side "mixer-graph" mixer_graph;
    side "settings-0" |s| settings(s, 0);
    side "settings-1" |s| settings(s, 1);
    side "settings-2" |s| settings(s, 2);
    side "settings-3" |s| settings(s, 3);
    side "settings-4" |s| settings(s, 4);
    side "settings-5" |s| settings(s, 5);
    side "dashboard-quick-start" |s| dashboard(s, 2);
    side "dashboard-plugin-manager" |s| dashboard(s, 3);
    side "dashboard-status" |s| dashboard(s, 5);
    side "dashboard-tutorials" |s| dashboard(s, 6);
    side "dashboard-dashboard-settings" |s| dashboard(s, 7);
    side "dashboard-interface" |s| dashboard(s, 8);
    side "dashboard-about" |s| dashboard(s, 10);
};

// ---- the recorded layout -------------------------------------------------------------------------------------------

/// A name and a number (a mixer strip, a row, a step), and the boxes found under it.
pub type Boxes = BTreeMap<(String, u32), Vec<Rect>>;

/// `YAMAAR_UPDATE_LAYOUT=1` writes the files instead of comparing. Only for a change of the layout the owner has approved.
pub fn updating() -> bool {
    std::env::var_os("YAMAAR_UPDATE_LAYOUT").is_some()
}

fn file(kind: &str) -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("layout")
        .join(format!("{kind}.txt"))
}

/// Compares with, or writes, a file of plain text.
pub fn recorded_text(kind: &str, got: &str) -> String {
    if updating() {
        std::fs::create_dir_all(file(kind).parent().unwrap()).unwrap();
        std::fs::write(file(kind), got).unwrap();
    }
    std::fs::read_to_string(file(kind)).unwrap_or_else(|e| panic!("layout/{kind}.txt: {e}"))
}

fn num(v: f32) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0" } else { s }.to_string()
}

pub fn show(r: &Rect) -> String {
    format!("{},{},{},{}", num(r.x), num(r.y), num(r.w), num(r.h))
}

pub fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        out.extend(match c {
            '\\' => it.next().map(|c| match c {
                'n' => '\n',
                't' => '\t',
                c => c,
            }),
            c => Some(c),
        });
    }
    out
}

/// The boxes of every screen at every size: the key is `<screen> <width>x<height>`.
pub type Record = BTreeMap<String, Boxes>;

/// One line per name: `name<TAB>number:x,y,w,h number:x,y,w,h ...`.
fn lines(b: &Boxes) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut last: Option<&str> = None;
    for ((name, index), rects) in b {
        for r in rects {
            if last != Some(name) {
                out.push(format!("{}\t{index}:{}", escape(name), show(r)));
                last = Some(name);
            } else {
                let _ = write!(out.last_mut().unwrap(), " {index}:{}", show(r));
            }
        }
    }
    out
}

/// A section per screen and size. Most of a screen (header, toolbar, sidebar) is the same as on another one, so a section
/// names the earlier section it is most like and holds only the lines that differ; `-name` is a line that is not there.
fn write_record(all: &Record) -> String {
    let mut out = String::new();
    let mut before: Vec<(&str, Vec<String>)> = Vec::new();
    for (key, b) in all {
        let own = lines(b);
        let changes = |base: &[String]| {
            let name = |l: &str| l.split('\t').next().unwrap_or_default().to_string();
            let mut v: Vec<String> = base
                .iter()
                .map(|l| name(l))
                .filter(|n| !own.iter().any(|l| name(l) == *n))
                .map(|n| format!("-{n}"))
                .collect();
            v.extend(own.iter().filter(|l| !base.contains(l)).cloned());
            v
        };
        let best = before
            .iter()
            .map(|(k, base)| (*k, changes(base)))
            .min_by_key(|(_, v)| v.len());
        let body = match best {
            Some((like, v)) if v.len() < own.len() => {
                let _ = writeln!(out, "[{key}] like {like}");
                v
            }
            _ => {
                let _ = writeln!(out, "[{key}]");
                own.clone()
            }
        };
        for l in body {
            out.push_str(&l);
            out.push('\n');
        }
        before.push((key, own));
    }
    out
}

fn read_record(text: &str) -> Record {
    let mut all = Record::new();
    let mut key = String::new();
    for (n, line) in text.lines().enumerate() {
        let section = line.strip_prefix('[').filter(|_| !line.contains('\t'));
        if let Some((k, like)) = section.and_then(|l| l.split_once(']')) {
            key = k.to_string();
            let base = like.strip_prefix(" like ").map(|l| all[l].clone());
            all.insert(key.clone(), base.unwrap_or_default());
            continue;
        }
        let b = all.get_mut(&key).expect("a section first");
        if let Some(gone) = line.strip_prefix('-').filter(|_| !line.contains('\t')) {
            b.retain(|k, _| k.0 != unescape(gone));
            continue;
        }
        let name = unescape(line.split('\t').next().unwrap_or_default());
        b.retain(|k, _| k.0 != name);
        assert!(
            read_line(line, b).is_some(),
            "line {} is not readable: {line}",
            n + 1
        );
    }
    all
}

/// Compares with the recorded layout: what moved, was resized, added or removed, in words. An edge may be `margin` points
/// away. With `YAMAAR_UPDATE_LAYOUT` it writes the file, and reads it back.
pub fn compare(kind: &str, got: &Record, margin: f32) -> Vec<String> {
    compare_by(kind, got, margin, |r| *r)
}

/// Compares only where the middle of each place is.
pub fn compare_centres(kind: &str, got: &Record, margin: f32) -> Vec<String> {
    compare_by(kind, got, margin, |r| {
        let c = r.center();
        Rect::new(c.x, c.y, 0.0, 0.0)
    })
}

fn compare_by(kind: &str, got: &Record, margin: f32, of: fn(&Rect) -> Rect) -> Vec<String> {
    let seen = |b: &Boxes| -> Boxes {
        b.iter()
            .map(|(k, v)| (k.clone(), v.iter().map(of).collect()))
            .collect()
    };
    let want = read_record(&recorded_text(kind, &write_record(got)));
    let mut out = Vec::new();
    if want.keys().ne(got.keys()) {
        out.push(format!("{kind}: other screens or sizes than recorded"));
    }
    for (key, b) in got {
        if let Some(w) = want.get(key) {
            let d = differences(&seen(w), &seen(b), margin.max(0.02));
            out.extend(d.into_iter().map(|d| format!("{key}: {d}")));
        }
    }
    out
}

pub fn differences(want: &Boxes, got: &Boxes, margin: f32) -> Vec<String> {
    let near = |a: f32, b: f32| (a - b).abs() <= margin;
    let same = |a: &Rect, b: &Rect| {
        near(a.x, b.x)
            && near(a.y, b.y)
            && near(a.right(), b.right())
            && near(a.bottom(), b.bottom())
    };
    let mut out = Vec::new();
    let keys: std::collections::BTreeSet<_> = want.keys().chain(got.keys()).collect();
    let none = Vec::new();
    for k in keys {
        let a = want.get(k).unwrap_or(&none);
        let b = got.get(k).unwrap_or(&none);
        if a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)) {
            continue;
        }
        let list = |v: &[Rect]| v.iter().map(show).collect::<Vec<_>>().join(" ");
        out.push(match (a.is_empty(), b.is_empty()) {
            (true, _) => format!("added    {} {}: {}", k.0, k.1, list(b)),
            (_, true) => format!("removed  {} {}: {}", k.0, k.1, list(a)),
            _ => format!("moved    {} {}: {} -> {}", k.0, k.1, list(a), list(b)),
        });
    }
    out
}

pub fn report(what: &str, problems: &[String]) {
    assert!(
        problems.is_empty(),
        "{what}: {} differences from the recorded layout\n{}",
        problems.len(),
        problems[..problems.len().min(60)].join("\n")
    );
}

fn read_line(line: &str, into: &mut Boxes) -> Option<()> {
    let (name, places) = line.split_once('\t')?;
    for p in places.split(' ') {
        let (index, r) = p.split_once(':')?;
        let v: Vec<f32> = r.split(',').filter_map(|v| v.parse().ok()).collect();
        let [x, y, w, h] = v[..] else {
            return None;
        };
        into.entry((unescape(name), index.parse().ok()?))
            .or_default()
            .push(Rect::new(x, y, w, h));
    }
    Some(())
}

/// True with the system font the text was recorded with; its width decides the size of menus and the place of labels.
/// Every other system font (Windows, macOS, a Linux without Inter) gets only the checks that do not depend on it.
pub fn recorded_font(f: &yamaar_ui::lcd::UiFonts) -> bool {
    let w = |f: &yamaar_gfx::SystemFont| f.text_width("Hamburgefonts 0123 Wij", 100.0);
    let mark = format!("{:.1} {:.1}\n", w(&f.regular), w(&f.bold));
    recorded_text("font", &mark).replace('\r', "") == mark
}
