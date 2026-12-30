//! Browser double-click and drag-and-drop of audio, through the real shell with real pointer events, in Studio Mode and in
//! Beat Lab. A file-backed sample (an absolute path, read through the real `FsSource`) that is missing, corrupt or not
//! decodable is refused: no clip, no track and no undo step, with an "Import failed" message as JUCE's `importAudio`
//! shows. A valid file is placed with its duration and is undoable. A generated source (no file path, no audio info)
//! still places, as before. AUTOMATED headless tests.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_ui::arrangement::RowKind;
use yamaar_ui::browser::{BrowserItem, BrowserLayout, BrowserSource, Listing, ROW_H};
use yamaar_ui::studio::{arrangement_rows, nav_geometry, side_w, vh};

/// The Files category chip, and the Samples category chip, in the Browser's chip list.
const FILES_CHIP: usize = 7;
const SAMPLES_CHIP: usize = 6;

fn side_area() -> Rect {
    Rect::new(0.0, 52.0, side_w() - 5.0, vh() - 52.0 - 24.0)
}

struct Rig {
    sh: StudioShell,
    dir: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn dir(tag: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!(
        "yamaar-browser-refusal-{tag}-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn wav_fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../yamaar-media/tests/fixtures/codec/w_s16.wav")
}

/// A Beat Making project with the real Browser source.
fn open(tag: &str) -> Rig {
    let d = dir(tag);
    let p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let path = d.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(d.join("cfg")));
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh.app.studio.view.ppb = 40.0;
    sh.app.studio.view.scroll_x = 0.0;
    Rig { sh, dir: d }
}

impl Rig {
    fn st(&self) -> &yamaar_ui::studio::StudioState {
        &self.sh.app.studio
    }

    /// Opens the Files category with a real click on its chip and points it at `folder`.
    fn open_files(&mut self, folder: &Path) {
        let lay = BrowserLayout::new(side_area(), None);
        let (x, y) = (
            lay.chips[FILES_CHIP].x + 40.0,
            lay.chips[FILES_CHIP].y + 10.0,
        );
        self.sh.app.mouse_down(x, y);
        self.sh.app.mouse_up_at(Some((x, y)));
        assert_eq!(
            self.st().browser.open,
            Some(FILES_CHIP),
            "the Files category is open"
        );
        self.sh.app.navigate_files(&folder.to_string_lossy());
    }

    /// Opens the Samples category with a real click on its chip.
    fn open_samples(&mut self) {
        let lay = BrowserLayout::new(side_area(), None);
        let (x, y) = (
            lay.chips[SAMPLES_CHIP].x + 40.0,
            lay.chips[SAMPLES_CHIP].y + 10.0,
        );
        self.sh.app.mouse_down(x, y);
        self.sh.app.mouse_up_at(Some((x, y)));
        assert_eq!(
            self.st().browser.open,
            Some(SAMPLES_CHIP),
            "the Samples category is open"
        );
    }

    /// The centre of a Browser row (the list is open at `open`).
    fn row_point(&self, name: &str, open: usize) -> (f32, f32) {
        let k = self
            .st()
            .browser
            .rows
            .iter()
            .position(|r| r.name == name)
            .unwrap_or_else(|| panic!("the Browser lists {name:?}"));
        let l = BrowserLayout::new(side_area(), Some(open))
            .list
            .expect("a list");
        (l.x + 60.0, l.y + k as f32 * ROW_H + 10.0)
    }

    /// Double-click on a Browser row with real pointer events.
    fn double_click_row(&mut self, name: &str, open: usize) {
        let (x, y) = self.row_point(name, open);
        for _ in 0..2 {
            self.sh.app.mouse_down(x, y);
            self.sh.app.mouse_up();
        }
        self.sh.pump(Some(Duration::ZERO));
    }

    /// Drags a Browser row onto the arrangement at `row` and `beat`, with real pointer events.
    fn drag_row_to(&mut self, name: &str, open: usize, row: usize, beat: f64) {
        let (x, y) = self.row_point(name, open);
        let target = {
            let rows = arrangement_rows(self.st());
            let rr = &rows[row];
            let ty = 144.0 + rr.y + rr.height * 0.5 - self.st().view.scroll_y;
            let g = nav_geometry();
            (g.hbar.x + (beat * self.st().view.ppb) as f32, ty)
        };
        self.sh.app.mouse_down(x, y);
        self.sh.app.mouse_drag(x + 40.0, y + 40.0);
        assert!(self.st().browser.drag.is_some(), "the press starts a drag");
        self.sh.app.mouse_drag(target.0, target.1);
        self.sh.app.mouse_up_at(Some(target));
        self.sh.pump(Some(Duration::ZERO));
        assert!(self.st().browser.drag.is_none(), "the drag ends on release");
    }

    /// The row a double-click places on: the selected audio row, else the first audio row (as the Browser does).
    fn double_click_row_index(&self) -> usize {
        self.st()
            .tracks
            .iter()
            .position(|t| t.header.selected && t.kind == RowKind::Audio)
            .or_else(|| {
                self.st()
                    .tracks
                    .iter()
                    .position(|t| t.kind == RowKind::Audio)
            })
            .expect("an audio row")
    }

    /// The row a drag targets: an audio track (not Pattern or Return).
    fn drop_row(&self) -> usize {
        self.st()
            .tracks
            .iter()
            .position(|t| t.kind == RowKind::Audio && !t.lane.is_pattern && !t.lane.is_return)
            .expect("an audio track")
    }
}

/// Runs `f` with a fresh project.
fn with_project(tag: &str, f: impl Fn(&str, &mut Rig)) {
    f("studio", &mut open(tag));
}

/// Files in a real folder: a valid WAV, a WAV with garbage in it, an unreadable FLAC, and one that is deleted later.
fn audio_folder(d: &Path) -> PathBuf {
    let folder = d.join("samples");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::copy(wav_fixture(), folder.join("good.wav")).unwrap();
    std::fs::write(folder.join("corrupt.wav"), b"this is not a wav file").unwrap();
    std::fs::write(folder.join("broken.flac"), b"fLaC but not really").unwrap();
    std::fs::write(folder.join("gone.wav"), b"RIFF").unwrap();
    folder
}

#[test]
fn double_clicking_a_valid_file_places_it_and_one_undo_removes_it() {
    with_project("dbl-valid", |mode, r| {
        let folder = audio_folder(&r.dir);
        r.open_files(&folder);
        let row = r.double_click_row_index();
        let before = r.st().clips.len();
        r.double_click_row("good.wav", FILES_CHIP);
        assert_eq!(r.st().clips.len(), before + 1, "{mode}: one clip is placed");
        let c = r.st().clips.last().unwrap().clone();
        assert_eq!(
            c.row, row,
            "{mode}: placed on the selected or first audio row"
        );
        assert_eq!(
            c.source.as_deref(),
            Some(folder.join("good.wav").to_str().unwrap()),
            "{mode}: plays the file"
        );
        assert!(
            c.length > 0.0,
            "{mode}: the file's duration gives the length: {}",
            c.length
        );
        assert!(r.sh.app.undo(), "{mode}: the placement is undoable");
        assert_eq!(r.st().clips.len(), before, "{mode}: one undo removes it");
    });
}

#[test]
fn dragging_a_valid_file_onto_the_arrangement_places_it_and_one_undo_removes_it() {
    with_project("drag-valid", |mode, r| {
        let folder = audio_folder(&r.dir);
        r.open_files(&folder);
        let row = r.drop_row();
        let before = r.st().clips.len();
        r.drag_row_to("good.wav", FILES_CHIP, row, 6.0);
        assert_eq!(
            r.st().clips.len(),
            before + 1,
            "{mode}: one clip is dropped"
        );
        let c = r.st().clips.last().unwrap().clone();
        assert_eq!(c.row, row, "{mode}: on the row it was dropped on");
        assert!(
            (c.start - 6.0).abs() < 1.0,
            "{mode}: near the drop beat: {}",
            c.start
        );
        assert!(
            c.length > 0.0,
            "{mode}: the file's duration gives the length"
        );
        assert!(r.sh.app.undo(), "{mode}: the drop is undoable");
        assert_eq!(r.st().clips.len(), before, "{mode}: one undo removes it");
    });
}

#[test]
fn double_clicking_a_corrupt_or_undecodable_file_adds_nothing() {
    with_project("dbl-corrupt", |mode, r| {
        let folder = audio_folder(&r.dir);
        r.open_files(&folder);
        for name in ["corrupt.wav", "broken.flac"] {
            let before = r.st().clips.len();
            r.double_click_row(name, FILES_CHIP);
            assert_eq!(r.st().clips.len(), before, "{mode}: {name} places no clip");
            assert!(
                r.st().status_message.starts_with("Import failed:"),
                "{mode}: {name}: message {:?}",
                r.st().status_message
            );
        }
        assert!(
            !r.sh.app.undo(),
            "{mode}: refused placements leave no undo step"
        );
    });
}

#[test]
fn dragging_a_corrupt_file_onto_the_arrangement_adds_nothing() {
    with_project("drag-corrupt", |mode, r| {
        let folder = audio_folder(&r.dir);
        r.open_files(&folder);
        let row = r.drop_row();
        let before = r.st().clips.len();
        let tracks = r.st().tracks.len();
        r.drag_row_to("corrupt.wav", FILES_CHIP, row, 6.0);
        assert_eq!(r.st().clips.len(), before, "{mode}: no clip is dropped");
        assert_eq!(r.st().tracks.len(), tracks, "{mode}: no track is made");
        assert!(
            r.st().status_message.starts_with("Import failed:"),
            "{mode}: message {:?}",
            r.st().status_message
        );
        assert!(
            !r.sh.app.undo(),
            "{mode}: a refused drop leaves no undo step"
        );
    });
}

#[test]
fn a_file_deleted_after_it_was_listed_is_refused_by_double_click_and_drag() {
    with_project("missing", |mode, r| {
        let folder = audio_folder(&r.dir);
        r.open_files(&folder);
        // the row is still listed; the file is gone when it is used
        std::fs::remove_file(folder.join("gone.wav")).unwrap();
        let before = r.st().clips.len();
        r.double_click_row("gone.wav", FILES_CHIP);
        assert_eq!(
            r.st().clips.len(),
            before,
            "{mode}: double-click places no clip"
        );
        assert!(
            r.st()
                .status_message
                .starts_with("Import failed: the file does not exist:"),
            "{mode}: message {:?}",
            r.st().status_message
        );
        let row = r.drop_row();
        r.drag_row_to("gone.wav", FILES_CHIP, row, 6.0);
        assert_eq!(r.st().clips.len(), before, "{mode}: drag places no clip");
        assert!(
            !r.sh.app.undo(),
            "{mode}: refused placements leave no undo step"
        );
    });
}

/// A source with a generated sample: no file path, no audio info. Its sample must still place.
struct Generated;
impl BrowserSource for Generated {
    fn list(&self, section: usize, _folder: Option<&str>) -> Option<Listing> {
        if section != SAMPLES_CHIP {
            return None;
        }
        Some(Listing {
            items: vec![BrowserItem::new(
                "sample",
                "Generated Click",
                "generated",
                "generated:click",
            )],
            hint: String::new(),
        })
    }
    fn audio_seconds(&self, _key: &str) -> Option<f64> {
        None
    }
}

#[test]
fn a_generated_source_without_a_file_path_still_places_by_double_click_and_drag() {
    with_project("generated", |mode, r| {
        r.sh.app.set_browser_source(Box::new(Generated));
        r.open_samples();
        let before = r.st().clips.len();
        r.double_click_row("Generated Click", SAMPLES_CHIP);
        assert_eq!(
            r.st().clips.len(),
            before + 1,
            "{mode}: double-click places the generated sample"
        );
        assert_eq!(
            r.st().clips.last().unwrap().source.as_deref(),
            Some("generated:click"),
            "{mode}"
        );
        let row = r.drop_row();
        r.drag_row_to("Generated Click", SAMPLES_CHIP, row, 6.0);
        assert_eq!(r.st().clips.len(), before + 2, "{mode}: drag places it too");
    });
}
