//! CP08aw: the Render page driven through the real shell (menu, header button, rail, form, export on a worker thread).
//! The pure rules are in `yamaar-ui/src/render_page/*` and `yamaar-tests/tests/export.rs`. Visual comparison with the
//! original is NOT done: the original's Render page was never captured.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_ui::app::AppKey;
use yamaar_ui::render_page::layout::window_rect;
use yamaar_ui::render_page::{compute_layout, RCtl};
use yamaar_ui::sidebar::Page;
use yamaar_window as w;

/// The Render window's rectangle in the Studio window (the window is modal, centred over the whole Studio).
fn side() -> Rect {
    window_rect(yamaar_ui::studio::vw(), yamaar_ui::studio::vh())
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

struct Rig {
    sh: StudioShell,
    dir: PathBuf,
}

fn rig(tag: &str, with_project: bool) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-render-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    if with_project {
        let path = dir.join("song.json");
        let p = yamaar_app::project_view::sample_project();
        std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
        sh.load_project(path.to_str().unwrap(), false).unwrap();
    }
    sh.app.show_render_page();
    Rig { sh, dir }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    fn click(&mut self, p: (f32, f32)) {
        self.sh.app.mouse_down(p.0, p.1);
        self.sh.app.mouse_up_at(Some(p));
        self.sh.pump_render();
    }
    /// Scrolls the control into view (the page is taller than the window) and clicks it.
    fn click_ctl(&mut self, c: RCtl) {
        let find = |sh: &StudioShell| {
            let l = compute_layout(side(), &sh.app.studio.render);
            (l.control_rect(c), l)
        };
        let (r, l) = find(&self.sh);
        let r = r.unwrap_or_else(|| panic!("no control {c:?}"));
        if r.bottom() > l.body.bottom() {
            let st = &mut self.sh.app.studio.render;
            st.scroll = (st.scroll + r.bottom() - l.body.bottom() + 4.0).min(l.max_scroll());
        } else if r.y < l.body.y {
            let st = &mut self.sh.app.studio.render;
            st.scroll = (st.scroll - (l.body.y - r.y) - 4.0).max(0.0);
        }
        let r = find(&self.sh).0.unwrap();
        self.click(centre(r));
    }
    fn pick(&mut self, text: &str) {
        let e = self
            .sh
            .app
            .menu_entries()
            .into_iter()
            .find(|e| e.0 == text)
            .unwrap_or_else(|| panic!("no menu entry {text}"));
        self.click(centre(e.2));
    }
    fn type_text(&mut self, s: &str) {
        for c in s.chars() {
            assert!(self.sh.app.text_input(c));
        }
    }
    fn set_destination(&mut self) {
        self.click_ctl(RCtl::Destination);
        for _ in 0..200 {
            self.sh.app.key(AppKey::Backspace);
        }
        let d = self.dir.join("out").display().to_string();
        self.type_text(&d);
        self.sh.app.key(AppKey::Enter);
    }
    fn set_name(&mut self, n: &str) {
        self.click_ctl(RCtl::Filename);
        for _ in 0..200 {
            self.sh.app.key(AppKey::Backspace);
        }
        self.type_text(n);
        self.sh.app.key(AppKey::Enter);
    }
    fn wait_done(&mut self) {
        let t = Instant::now();
        while self.sh.app.studio.render.running
            || self.sh.app.studio.render.state_text == "Starting..."
        {
            self.sh.pump_render();
            assert!(
                t.elapsed() < Duration::from_secs(60),
                "export did not finish"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        self.sh.pump_render();
    }
    fn state(&self) -> String {
        self.sh.app.studio.render.state_text.clone()
    }
    fn summary(&self) -> String {
        self.sh.app.studio.render.summary.clone()
    }
    fn out(&self, n: &str) -> PathBuf {
        self.dir.join("out").join(n)
    }
}

#[test]
fn the_menu_item_the_header_button_and_the_rail_button_open_the_window() {
    let mut sh = StudioShell::headless(1480, 928).unwrap();
    sh.set_menu_bar(true);
    assert!(!sh.app.render_open());
    let items = sh.app.menu_entries();
    assert!(items.is_empty(), "no menu is open yet");
    // header button
    let r = yamaar_ui::header::header_right(yamaar_ui::studio::vw())
        .render
        .unwrap();
    sh.app.mouse_down(r.x + 5.0, r.y + 5.0);
    assert!(sh.app.render_open());
    // the window is modal: a press outside it neither closes it nor changes the sidebar page
    sh.app.mouse_down(10.0, 10.0);
    assert!(sh.app.render_open());
    assert_eq!(sh.app.studio.sidebar_page, Page::Browser);
    // Escape closes it; the rail's Render button (the 6th rail row) opens it again
    assert!(sh.app.key(AppKey::Escape));
    assert!(!sh.app.render_open());
    sh.app.mouse_down(22.0, 52.0 + 6.0 + 5.0 * 38.0 + 17.0);
    assert!(sh.app.render_open());
    assert_eq!(sh.app.studio.sidebar_page, Page::Browser);
    assert!(sh.app.key(AppKey::Escape));
    // the File menu item
    sh.app.menu_command(yamaar_ui::appmenu::cmd::EXPORT_RENDER);
    assert!(sh.app.render_open());
}

#[test]
fn close_button_and_escape_close_the_window_and_the_form_keeps_its_values() {
    let mut rig = rig("close", true);
    rig.set_name("kept-name");
    assert!(rig.sh.app.render_open());
    rig.click_ctl(RCtl::Close);
    assert!(!rig.sh.app.render_open());
    assert_eq!(rig.sh.app.studio.render.filename.text(), "kept-name");
    rig.sh.app.show_render_page();
    rig.sh.app.key(AppKey::Escape);
    assert!(!rig.sh.app.render_open(), "Escape closes the window");
}

#[test]
fn rendering_writes_a_valid_wav_and_reports_it() {
    let mut r = rig("wav", true);
    r.set_destination();
    r.set_name("take one");
    r.click_ctl(RCtl::Render);
    assert!(r.sh.app.studio.render.running);
    r.wait_done();
    let s = r.state();
    assert!(s.starts_with("Done"), "{s}\n{}", r.summary());
    let bytes = std::fs::read(r.out("take one.wav")).unwrap();
    let wav = yamaar_media::wav::read(&bytes).unwrap();
    assert!(wav.frames() > 0 && wav.channels.len() == 2 && wav.sample_rate == 48000);
    let sum = r.summary();
    assert!(
        sum.contains("File: ") && sum.contains("Format: WAV, 24-bit PCM, 48000 Hz, stereo"),
        "{sum}"
    );
    assert!(!r.sh.app.studio.render.running);
    assert_eq!(
        r.sh.app.studio.render.progress, 1.0,
        "a finished export fills the bar"
    );
    r.sh.render();
}

#[test]
fn the_form_is_checked_before_anything_runs() {
    let mut r = rig("check", true);
    r.set_name("");
    r.click_ctl(RCtl::Render);
    assert_eq!(r.state(), "Enter a file name.");
    assert!(r.sh.app.studio.render.state_error);
    assert!(!r.sh.app.studio.render.running);
    r.set_name("a/b");
    r.click_ctl(RCtl::Render);
    assert!(r.state().starts_with("The file name contains characters"));
}

#[test]
fn an_existing_file_is_replaced_only_after_the_answer() {
    let mut r = rig("replace", true);
    r.set_destination();
    r.set_name("mix");
    std::fs::create_dir_all(r.dir.join("out")).unwrap();
    std::fs::write(r.out("mix.wav"), b"old").unwrap();
    r.click_ctl(RCtl::Render);
    assert_eq!(r.state(), "Replace existing file?");
    assert!(!r.sh.app.studio.render.running);
    assert_eq!(std::fs::read(r.out("mix.wav")).unwrap(), b"old");
    r.click_ctl(RCtl::Keep);
    assert_eq!(r.state(), "Cancelled. The existing file was kept.");
    assert_eq!(std::fs::read(r.out("mix.wav")).unwrap(), b"old");
    r.click_ctl(RCtl::Render);
    r.click_ctl(RCtl::Replace);
    r.wait_done();
    assert!(r.state().starts_with("Done"), "{}", r.state());
    assert_ne!(std::fs::read(r.out("mix.wav")).unwrap(), b"old");
    let names: Vec<_> = std::fs::read_dir(r.dir.join("out"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["mix.wav"], "no temp file left");
}

#[test]
fn a_missing_destination_folder_is_created() {
    let mut r = rig("mkdir", true);
    r.set_destination();
    assert!(!r.dir.join("out").exists());
    r.click_ctl(RCtl::Render);
    r.wait_done();
    assert!(r.dir.join("out").is_dir());
}

#[test]
fn a_file_as_destination_is_refused() {
    let mut r = rig("fileasdir", true);
    let f = r.dir.join("plain");
    std::fs::write(&f, b"x").unwrap();
    r.click_ctl(RCtl::Destination);
    for _ in 0..200 {
        r.sh.app.key(AppKey::Backspace);
    }
    r.type_text(&f.display().to_string());
    r.sh.app.key(AppKey::Enter);
    r.click_ctl(RCtl::Render);
    assert_eq!(r.state(), "The destination is a file, not a folder.");
}

#[test]
fn without_a_project_the_export_fails_honestly() {
    let mut r = rig("noproject", false);
    r.set_destination();
    r.click_ctl(RCtl::Render);
    assert_eq!(r.state(), "Failed. See the details below.");
    assert!(r.sh.app.studio.render.state_error);
    assert!(
        r.summary().contains("no project file open"),
        "{}",
        r.summary()
    );
    assert!(!r.dir.join("out").exists());
}

#[test]
fn format_and_depth_choices_decide_the_file() {
    let mut r = rig("aiff", true);
    r.set_destination();
    r.set_name("song");
    r.click_ctl(RCtl::Format);
    let f: Vec<String> = r.sh.app.menu_entries().into_iter().map(|e| e.0).collect();
    // CHANGED ON PURPOSE (sidebar completion): FLAC, MP3 and OGG are now offered as well
    // CHANGED ON PURPOSE (I7): CAF and AU export, kept in step with `FileFormat::ALL` by
    // `the_pages_format_lists_match_the_engines`
    assert_eq!(f, ["WAV", "AIFF", "FLAC", "MP3", "OGG", "CAF", "AU"]);
    r.pick("AIFF");
    r.click_ctl(RCtl::Depth);
    let d: Vec<String> = r.sh.app.menu_entries().into_iter().map(|e| e.0).collect();
    // CHANGED ON PURPOSE: AIFF float is written as AIFC now
    assert_eq!(d, ["16-bit", "24-bit", "32-bit", "32-bit float"]);
    r.pick("16-bit");
    r.click_ctl(RCtl::Dither);
    assert!(r.sh.app.studio.render.dither);
    r.click_ctl(RCtl::Channels);
    r.pick("Mono");
    r.click_ctl(RCtl::Render);
    r.wait_done();
    let a = yamaar_media::aiff::read(&std::fs::read(r.out("song.aiff")).unwrap()).unwrap();
    assert_eq!(a.channels.len(), 1);
    assert!(
        r.summary()
            .contains("Format: AIFF, 16-bit PCM, 48000 Hz, mono"),
        "{}",
        r.summary()
    );
}

#[test]
fn caf_and_au_are_chosen_in_the_dialog_and_write_files_our_readers_open() {
    for (tag, name, ext) in [("caf", "CAF", "caf"), ("au", "AU", "au")] {
        let mut r = rig(tag, true);
        r.set_destination();
        r.set_name("song");
        r.click_ctl(RCtl::Format);
        r.pick(name);
        r.click_ctl(RCtl::Depth);
        let d: Vec<String> = r.sh.app.menu_entries().into_iter().map(|e| e.0).collect();
        assert_eq!(d, ["16-bit", "24-bit", "32-bit", "32-bit float"], "{name}");
        r.pick("24-bit");
        r.click_ctl(RCtl::Render);
        r.wait_done();
        let bytes = std::fs::read(r.out(&format!("song.{ext}"))).unwrap();
        let a = if ext == "caf" {
            yamaar_media::caf::read(&bytes)
        } else {
            yamaar_media::au::read(&bytes)
        }
        .unwrap();
        assert_eq!(a.channels.len(), 2, "{name}");
        assert_eq!(a.sample_rate, 48000, "{name}");
        assert!(
            a.frames() > 0 && a.channels[0].iter().any(|x| *x != 0.0),
            "{name}: audible"
        );
        assert!(
            r.summary().contains(&format!("Format: {name}, 24-bit PCM")),
            "{}",
            r.summary()
        );
    }
}

#[test]
fn custom_range_fields_take_the_keyboard_and_the_range_decides_the_length() {
    let mut r = rig("custom", true);
    r.set_destination();
    r.click_ctl(RCtl::Range);
    r.pick("Custom range");
    r.click_ctl(RCtl::Start);
    assert!(r.sh.app.text_focus());
    for _ in 0..10 {
        r.sh.app.key(AppKey::Backspace);
    }
    r.type_text("1.1.000");
    r.click_ctl(RCtl::End);
    for _ in 0..10 {
        r.sh.app.key(AppKey::Backspace);
    }
    r.type_text("2.1.000");
    r.sh.app.key(AppKey::Escape);
    assert!(!r.sh.app.text_focus());
    r.sh.app.studio.render.tail = false;
    r.click_ctl(RCtl::Render);
    r.wait_done();
    assert!(
        r.state().starts_with("Done"),
        "{} / {}",
        r.state(),
        r.summary()
    );
    let name = format!("{}.wav", r.sh.app.studio.render.filename.text());
    let wav = yamaar_media::wav::read(&std::fs::read(r.out(&name)).unwrap()).unwrap();
    // one bar = 4 beats at the project's tempo
    let bpm = yamaar_app::project_view::sample_project().settings.bpm;
    let want = (4.0 * 60.0 / bpm * 48000.0).round() as usize;
    assert_eq!(wav.frames(), want);
}

#[test]
fn caret_keys_edit_inside_the_text() {
    let mut r = rig("caret", true);
    let before = r.sh.app.studio.render.filename.text().to_string();
    r.click_ctl(RCtl::Filename);
    r.sh.app.key(AppKey::Home);
    r.type_text("X");
    assert_eq!(r.sh.app.studio.render.filename.text(), format!("X{before}"));
    r.sh.app.key(AppKey::End);
    r.sh.app.key(AppKey::Left);
    r.sh.app.key(AppKey::Delete);
    let want = format!("X{}", &before[..before.len() - 1]);
    assert_eq!(
        r.sh.app.studio.render.filename.text(),
        want,
        "Delete at the end does nothing; Left then Delete removes the last character"
    );
}

#[test]
fn the_form_is_locked_while_exporting_and_cancel_is_queued() {
    let mut r = rig("lock", true);
    r.sh.app.studio.render.begin();
    r.click_ctl(RCtl::Format);
    assert!(r.sh.app.menu_entries().is_empty(), "combo boxes stay shut");
    r.click_ctl(RCtl::Normalise);
    assert!(r.sh.app.studio.render.normalise);
    r.click_ctl(RCtl::Cancel);
    assert_eq!(r.state(), "Cancelling...");
    r.sh.render();
}

#[test]
fn the_pages_format_lists_match_the_engines() {
    use yamaar_engine::export::{sample_format_name, FileFormat};
    assert_eq!(yamaar_ui::render_page::FORMATS.len(), FileFormat::ALL.len());
    for (ui, engine) in yamaar_ui::render_page::FORMATS
        .iter()
        .zip(FileFormat::ALL.iter())
    {
        assert_eq!((ui.0, ui.1), (engine.name(), engine.extension()));
        assert_eq!(ui.2.to_vec(), engine.depth_names().to_vec());
        if !engine.is_lossy() {
            // lossless formats: the list is the sample formats the encoder writes
            let depths: Vec<&str> = engine
                .sample_formats()
                .iter()
                .map(|f| sample_format_name(*f))
                .collect();
            assert_eq!(ui.2.to_vec(), depths);
        }
    }
}

#[test]
fn stems_toggle_writes_one_file_per_track_and_asks_before_replacing_them() {
    let mut r = rig("stems", true);
    r.set_destination();
    r.set_name("song");
    let tracks = yamaar_engine::export::stem_tracks(r.sh.project().unwrap());
    assert!(
        tracks.len() >= 2,
        "the sample project has several tracks with clips"
    );
    r.click_ctl(RCtl::Stems);
    assert!(r.sh.app.studio.render.stems);
    r.click_ctl(RCtl::Render);
    r.wait_done();
    assert!(
        r.state().starts_with("Done"),
        "{} / {}",
        r.state(),
        r.summary()
    );
    for t in &tracks {
        let f = r.out(&format!("song - {}.wav", t.name.replace('/', "_")));
        let b = yamaar_media::wav::read(&std::fs::read(&f).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e:?}", f.display()));
        assert_eq!(b.channels.len(), 2);
    }
    assert!(
        r.summary()
            .contains(&format!("{} stem file(s) written", tracks.len())),
        "{}",
        r.summary()
    );
    // the plain mix file was not written
    assert!(!r.out("song.wav").exists());
    // a second run would replace the stems: the page asks first
    r.click_ctl(RCtl::Render);
    assert_eq!(r.state(), "Replace existing file?", "{}", r.summary());
    assert!(
        r.summary().contains("stem files already exist"),
        "{}",
        r.summary()
    );
}

fn key(sh: &mut StudioShell, k: w::Key) -> bool {
    sh.handle_key_down(&k, &w::Modifiers::default())
}

fn ctrl(k: w::Key) -> (w::Key, w::Modifiers) {
    (
        k,
        w::Modifiers {
            ctrl: true,
            ..Default::default()
        },
    )
}

/// What the Studio underneath would show if a click, key or wheel had reached it.
fn studio_snapshot(sh: &StudioShell) -> String {
    let selected: Vec<i64> = sh
        .app
        .studio
        .clips
        .iter()
        .filter(|c| c.selected)
        .map(|c| c.id)
        .collect();
    format!(
        "browser={:?} clips={:?} playhead={} playing={}",
        sh.app.studio.browser.selected,
        selected,
        sh.app.studio.view.playhead_beats,
        sh.app.studio.header.playing,
    )
}

#[test]
fn outside_presses_neither_close_the_window_nor_reach_the_studio() {
    let mut rig = rig("outside", true);
    let before = studio_snapshot(&rig.sh);
    for p in [(200.0, 300.0), (1200.0, 400.0), (1450.0, 150.0), (5.0, 5.0)] {
        rig.click(p);
    }
    assert!(
        rig.sh.app.render_open(),
        "an outside press keeps the window open"
    );
    assert_eq!(
        studio_snapshot(&rig.sh),
        before,
        "nothing underneath changed"
    );
}

#[test]
fn an_open_dropdown_closes_on_an_outside_press_and_the_window_stays() {
    let mut rig = rig("dropdown", true);
    rig.click_ctl(RCtl::Format);
    assert!(
        rig.sh.app.render_dropdown_open(),
        "the Format dropdown is open"
    );
    let before = studio_snapshot(&rig.sh);
    rig.click((5.0, 5.0));
    assert!(
        !rig.sh.app.render_dropdown_open(),
        "the outside press closes the dropdown"
    );
    assert!(rig.sh.app.render_open());
    assert_eq!(studio_snapshot(&rig.sh), before);
    // Escape also closes an open dropdown first, and only it
    rig.click_ctl(RCtl::Format);
    assert!(rig.sh.app.render_dropdown_open());
    assert!(key(&mut rig.sh, w::Key::Escape));
    assert!(!rig.sh.app.render_dropdown_open());
    assert!(rig.sh.app.render_open(), "Escape closed only the dropdown");
}

#[test]
fn escape_leaves_a_focused_field_first_and_closes_the_window_after() {
    let mut rig = rig("escape", true);
    rig.click_ctl(RCtl::Filename);
    assert!(rig.sh.app.studio.render.focus.is_some());
    assert!(key(&mut rig.sh, w::Key::Escape));
    assert!(rig.sh.app.studio.render.focus.is_none());
    assert!(
        rig.sh.app.render_open(),
        "the first Escape only leaves the field"
    );
    assert!(key(&mut rig.sh, w::Key::Escape));
    assert!(
        !rig.sh.app.render_open(),
        "the second Escape closes the window"
    );
}

#[test]
fn studio_shortcuts_do_not_run_while_the_window_is_open() {
    let mut rig = rig("shortcuts", true);
    let before = studio_snapshot(&rig.sh);
    let name = rig.sh.app.studio.render.filename.text().to_string();
    assert!(rig.sh.app.studio.render.focus.is_none());
    // Space (play), Home (return to start), an undo, a Studio letter and a Ctrl chord
    key(&mut rig.sh, w::Key::Space);
    key(&mut rig.sh, w::Key::Home);
    let (k, m) = ctrl(w::Key::Char('z'));
    rig.sh.handle_key_down(&k, &m);
    key(&mut rig.sh, w::Key::Char('s'));
    rig.sh.handle_text('q');
    rig.sh.handle_text(' ');
    assert!(rig.sh.app.render_open());
    assert_eq!(studio_snapshot(&rig.sh), before, "no Studio shortcut ran");
    assert_eq!(
        rig.sh.app.studio.render.filename.text(),
        name,
        "no text reached the form"
    );
}

#[test]
fn typing_and_editing_work_in_a_focused_field_only() {
    let mut rig = rig("typing", true);
    rig.click_ctl(RCtl::Filename);
    for _ in 0..200 {
        key(&mut rig.sh, w::Key::Backspace);
    }
    for c in "take-two".chars() {
        rig.sh.handle_text(c);
    }
    assert_eq!(rig.sh.app.studio.render.filename.text(), "take-two");
    key(&mut rig.sh, w::Key::Backspace);
    assert_eq!(rig.sh.app.studio.render.filename.text(), "take-tw");
    key(&mut rig.sh, w::Key::Enter);
    assert!(rig.sh.app.studio.render.focus.is_none());
    rig.sh.handle_text('x');
    assert_eq!(
        rig.sh.app.studio.render.filename.text(),
        "take-tw",
        "unfocused typing is ignored"
    );
}

#[test]
fn the_wheel_scrolls_the_window_body_and_not_the_studio() {
    let mut rig = rig("wheel", true);
    let before = studio_snapshot(&rig.sh);
    let win = side();
    let (x, y) = centre(win);
    assert!(rig.sh.app.wheel(x, y, 0.0, -3.0));
    assert!(rig.sh.app.studio.render.scroll > 0.0, "the body scrolls");
    // over the Studio, outside the window: no scroll, nothing changes
    rig.sh.app.studio.render.scroll = 0.0;
    assert!(!rig.sh.app.wheel(5.0, 300.0, 0.0, -3.0));
    assert_eq!(rig.sh.app.studio.render.scroll, 0.0);
    assert_eq!(studio_snapshot(&rig.sh), before);
}

#[test]
fn ctrl_z_y_s_are_inert_in_a_focused_field_and_never_reach_studio_undo_redo_or_save() {
    let mut rig = rig("ctrl-field", true);
    rig.click_ctl(RCtl::Filename);
    for _ in 0..200 {
        key(&mut rig.sh, w::Key::Backspace);
    }
    for c in "take-one".chars() {
        rig.sh.handle_text(c);
    }
    assert_eq!(rig.sh.app.studio.render.filename.text(), "take-one");
    let before = studio_snapshot(&rig.sh);
    rig.sh.app.save_requested = false;

    // TextField keeps no undo history, so Ctrl+Z/Ctrl+Y are no-ops on the field (its text is unaffected) and,
    // critically, never fall through to the Studio's own undo/redo.
    let (kz, mz) = ctrl(w::Key::Char('z'));
    rig.sh.handle_key_down(&kz, &mz);
    assert_eq!(rig.sh.app.studio.render.filename.text(), "take-one");
    assert_eq!(
        studio_snapshot(&rig.sh),
        before,
        "Ctrl+Z must not run the Studio's undo"
    );

    let (ky, my) = ctrl(w::Key::Char('y'));
    rig.sh.handle_key_down(&ky, &my);
    assert_eq!(rig.sh.app.studio.render.filename.text(), "take-one");
    assert_eq!(
        studio_snapshot(&rig.sh),
        before,
        "Ctrl+Y must not run the Studio's redo"
    );

    // Ctrl+S stays blocked: no save is requested while the field is focused.
    let (ks, ms) = ctrl(w::Key::Char('s'));
    rig.sh.handle_key_down(&ks, &ms);
    assert!(
        !rig.sh.app.save_requested,
        "Ctrl+S must not request a Studio save"
    );

    // the field still edits normally afterwards
    key(&mut rig.sh, w::Key::Backspace);
    assert_eq!(rig.sh.app.studio.render.filename.text(), "take-on");
}

#[test]
fn the_progress_bar_moves_from_zero_to_done_during_an_export() {
    let mut rig = rig("progress", true);
    rig.set_destination();
    rig.click_ctl(RCtl::Render);
    let mut seen = vec![rig.sh.app.studio.render.progress];
    let t = Instant::now();
    while rig.sh.app.studio.render.running || rig.sh.app.studio.render.state_text == "Starting..." {
        rig.sh.pump_render();
        seen.push(rig.sh.app.studio.render.progress);
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "export did not finish"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    rig.sh.pump_render();
    assert!(seen.iter().all(|p| (0.0..=1.0).contains(p)));
    assert!(
        seen.windows(2).all(|w| w[1] >= w[0]),
        "the progress never goes back"
    );
    assert!(
        rig.state().starts_with("Done"),
        "the export reports success: {}",
        rig.state()
    );
}
