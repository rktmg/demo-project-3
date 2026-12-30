//! Step 2.2: the time signature typed in the header is the project's time signature: it is saved, bar / beat
//! calculations use it, and an invalid value is refused. Mirrors `bpm_sync.rs` for the SIGNATURE field (JUCE
//! `SigField` parity: Project is edited in beats; the engine owns the sample-accurate clock). AUTOMATED headless.
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::Project;
use yamaar_ui::app::AppKey;

fn open() -> (StudioShell, std::path::PathBuf) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("yamaar-sig-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("t.yamaarproject");
    let mut p = Project::new("t", "Signature");
    p.version = yamaar_project::migrate::TARGET_VERSION; // a current-format project: saving it asks nothing (ADR-0006)
    p.settings.sig_num = 4;
    p.settings.sig_den = 4;
    std::fs::write(&f, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(f.to_str().unwrap(), false).unwrap();
    sh.pump(Some(Duration::ZERO));
    (sh, f)
}

fn type_sig(sh: &mut StudioShell, text: &str) {
    sh.app.mouse_down(680.0, 26.0);
    sh.app.mouse_up_at(Some((680.0, 26.0)));
    for c in text.chars() {
        sh.app.key(AppKey::Char(c));
    }
    sh.app.key(AppKey::Enter);
    sh.pump(Some(Duration::ZERO));
}

fn saved_sig(sh: &mut StudioShell, f: &std::path::Path) -> (i64, i64) {
    sh.app.save_requested = true;
    sh.pump(Some(Duration::ZERO));
    let p = yamaar_project::read_project_bytes(&std::fs::read(f).unwrap()).unwrap();
    (p.settings.sig_num, p.settings.sig_den)
}

#[test]
fn a_typed_signature_reaches_the_project_and_the_saved_file() {
    let (mut sh, f) = open();
    type_sig(&mut sh, "7/8");
    assert_eq!(sh.app.studio.header.signature, "7/8");
    assert!(sh.app.has_unsaved_changes());
    assert_eq!(saved_sig(&mut sh, &f), (7, 8));
}

#[test]
fn an_invalid_signature_is_refused_and_the_old_one_stays() {
    let (mut sh, f) = open();
    type_sig(&mut sh, "17/4"); // numerator out of 1..=16
    assert_eq!(sh.app.studio.header.signature, "4/4");
    type_sig(&mut sh, "4/3"); // denominator not 2, 4, 8 or 16
    assert_eq!(sh.app.studio.header.signature, "4/4");
    assert_eq!(saved_sig(&mut sh, &f), (4, 4));
}

#[test]
fn escape_cancels_the_edit_and_keeps_the_old_signature() {
    let (mut sh, _f) = open();
    sh.app.mouse_down(680.0, 26.0);
    sh.app.mouse_up_at(Some((680.0, 26.0)));
    for c in "3/4".chars() {
        sh.app.key(AppKey::Char(c));
    }
    sh.app.key(AppKey::Escape);
    sh.pump(Some(Duration::ZERO));
    assert_eq!(sh.app.studio.header.signature, "4/4");
    assert!(!sh.app.has_unsaved_changes());
}

#[test]
fn a_new_signature_changes_bar_and_beat_calculations() {
    let (mut sh, _f) = open();
    sh.app.studio.view.playhead_beats = 10.0; // bar 3 beat 3 in 4/4 (1-based)
    sh.app.studio.refresh_position();
    assert_eq!(sh.app.studio.header.position, "3.3.000");
    type_sig(&mut sh, "3/4");
    sh.app.studio.refresh_position();
    assert_eq!(sh.app.studio.header.position, "4.2.000"); // the same 10 beats, now 3 per bar
}
