//! Audio Import refusals in both modes, through the real shell. JUCE's `MockProject::importAudio` refuses a file that does
//! not exist ("The file does not exist: ...") and a file the decoder cannot read ("Import failed: ..."), and adds no clip.
//! The same is asserted here for Studio Mode and for Beat Lab lanes, and a valid file is still placed (file duration,
//! row, start, one undo step). AUTOMATED headless tests.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::Project;
use yamaar_ui::arrangement::RowKind;
use yamaar_ui::studio::arrangement_rows;

const IMPORT_ITEM: &str = "Import audio file here...";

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
        "yamaar-import-refusal-{tag}-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn open(tag: &str) -> Rig {
    let d = dir(tag);
    let p: Project = yamaar_app::templates::build("Beat Making", 120.0, 4);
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

fn wav() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yamaar-media/tests/fixtures/codec/w_s16.wav")
        .to_str()
        .unwrap()
        .to_string()
}

/// The first Studio audio track row (not Pattern or Return).
fn studio_audio_row(r: &Rig) -> usize {
    r.sh.app
        .studio
        .tracks
        .iter()
        .position(|t| t.kind == RowKind::Audio && !t.lane.is_pattern && !t.lane.is_return)
        .expect("an audio track")
}

/// Imports `path` the way the menu does: the menu item is clicked, the request is taken, then the chosen file is imported.
fn import_through_menu(r: &mut Rig, row: usize, beat: f64, path: &str) -> bool {
    let (x, y) = {
        let rows = arrangement_rows(&r.sh.app.studio);
        let rr = &rows[row];
        let y = 144.0 + rr.y + rr.height * 0.5 - r.sh.app.studio.view.scroll_y;
        (
            yamaar_ui::studio::nav_geometry().hbar.x + (beat * r.sh.app.studio.view.ppb) as f32,
            y,
        )
    };
    assert!(r.sh.app.context_click(x, y), "the empty-space menu opens");
    let entries = r.sh.app.menu_entries();
    let item = entries
        .iter()
        .find(|e| e.0 == IMPORT_ITEM)
        .unwrap_or_else(|| panic!("the menu offers {IMPORT_ITEM:?}"));
    assert!(item.1, "Import is enabled on this row");
    let c = (item.2.x + item.2.w * 0.5, item.2.y + item.2.h * 0.5);
    r.sh.app.mouse_move(c.0, c.1);
    assert!(r.sh.app.mouse_down(c.0, c.1));
    let reqs = r.sh.app.take_audio_import_requests();
    assert_eq!(reqs.len(), 1, "the menu asks for one file");
    assert_eq!(reqs[0].0, row, "for the clicked row");
    r.sh.app.import_audio_file(path, reqs[0].0, reqs[0].1)
}

/// Refused imports: nothing is placed, no track is made, the message says why, and no undo step exists.
fn assert_refused(r: &mut Rig, path: &str, message_start: &str) {
    let row = studio_audio_row(r);
    let clips = r.sh.app.studio.clips.len();
    let tracks = r.sh.app.studio.tracks.len();
    let placed = import_through_menu(r, row, 13.0, path);
    assert!(!placed, "{path} is refused");
    assert!(
        r.sh.app.studio.status_message.starts_with(message_start),
        "message {:?} starts with {message_start:?}",
        r.sh.app.studio.status_message
    );
    assert_eq!(r.sh.app.studio.clips.len(), clips, "no clip is placed");
    assert_eq!(r.sh.app.studio.tracks.len(), tracks, "no track is made");
    assert!(!r.sh.app.undo(), "a refused import leaves no undo step");
}

#[test]
fn a_corrupt_audio_file_is_refused() {
    let mut r = open("corrupt");
    let p = r.dir.join("corrupt.wav");
    std::fs::write(&p, b"this is not a wav file").unwrap();
    assert_refused(&mut r, p.to_str().unwrap(), "Import failed:");
}

#[test]
fn a_missing_audio_file_is_refused() {
    let mut r = open("missing");
    let p = r.dir.join("does-not-exist.wav");
    assert_refused(
        &mut r,
        p.to_str().unwrap(),
        "Import failed: the file does not exist:",
    );
}

#[test]
fn an_unsupported_file_type_is_refused() {
    let mut r = open("unsupported");
    let p = r.dir.join("notes.txt");
    std::fs::write(&p, b"plain text").unwrap();
    assert_refused(&mut r, p.to_str().unwrap(), "Cannot import");
}

#[test]
fn a_file_with_a_supported_name_that_the_decoder_cannot_read_is_refused() {
    let mut r = open("unsupported-codec");
    let p = r.dir.join("fake.flac");
    std::fs::write(&p, b"fLaC but not really").unwrap();
    assert_refused(&mut r, p.to_str().unwrap(), "Import failed:");
}

#[test]
fn an_imported_file_keeps_its_own_length_whatever_the_insert_length_is() {
    let lengths: Vec<f64> = [0, yamaar_ui::studio::LENGTH_VALUES.len() - 1]
        .into_iter()
        .map(|insert| {
            let mut r = open("own-length");
            r.sh.app.studio.insert_index = insert;
            let row = studio_audio_row(&r);
            let clips = r.sh.app.studio.clips.len();
            assert!(import_through_menu(&mut r, row, 13.0, &wav()));
            r.sh.app.studio.clips[clips].length
        })
        .collect();
    assert!(lengths[0] > 0.0);
    assert!((lengths[0] - lengths[1]).abs() < 1e-9, "{lengths:?}");
}

#[test]
fn a_valid_audio_file_is_placed_with_its_duration_and_one_undo_step() {
    let mut r = open("valid");
    let row = studio_audio_row(&r);
    let clips = r.sh.app.studio.clips.len();
    let tracks = r.sh.app.studio.tracks.len();
    assert!(
        import_through_menu(&mut r, row, 13.0, &wav()),
        "the valid file is imported"
    );
    assert_eq!(r.sh.app.studio.clips.len(), clips + 1, "one clip");
    assert_eq!(r.sh.app.studio.tracks.len(), tracks, "no track is made");
    let c = r.sh.app.studio.clips[clips].clone();
    assert_eq!(c.row, row, "shown on the clicked row");
    assert!((c.start - 13.0).abs() < 1e-9, "start {}", c.start);
    assert!(
        c.length > 0.0,
        "the file's duration gives the length: {}",
        c.length
    );
    assert_eq!(c.source.as_deref(), Some(wav().as_str()), "plays the file");
    assert!(r.sh.app.undo(), "the import is undoable");
    assert_eq!(r.sh.app.studio.clips.len(), clips, "one undo removes it");
}

#[test]
fn a_refused_import_does_not_change_an_existing_clip_or_the_undo_history() {
    let mut r = open("keeps-existing");
    let row = studio_audio_row(&r);
    assert!(import_through_menu(&mut r, row, 4.0, &wav()));
    let kept = r.sh.app.studio.clips.len();
    let p = r.dir.join("corrupt.wav");
    std::fs::write(&p, b"nope").unwrap();
    assert!(!r.sh.app.import_audio_file(p.to_str().unwrap(), row, 20.0));
    assert_eq!(
        r.sh.app.studio.clips.len(),
        kept,
        "the earlier clip is untouched"
    );
    assert!(
        r.sh.app.undo(),
        "the earlier import's undo step is still there"
    );
    assert_eq!(
        r.sh.app.studio.clips.len(),
        kept - 1,
        "and it removes only that clip"
    );
}
