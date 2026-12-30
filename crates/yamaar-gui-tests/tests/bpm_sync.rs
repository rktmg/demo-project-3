//! HI-3: the tempo typed in the header is the project's tempo: it is saved, the export uses it, out-of-range values are
//! refused. AUTOMATED headless (no sound card: the engine side is covered by `set_bpm` in the live bridge).
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::Project;
use yamaar_ui::app::AppKey;

fn open() -> (StudioShell, std::path::PathBuf) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("yamaar-bpm-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("t.yamaarproject");
    let mut p = Project::new("t", "Tempo");
    p.version = yamaar_project::migrate::TARGET_VERSION; // a current-format project: saving it asks nothing (ADR-0006)
    p.settings.bpm = 120.0;
    std::fs::write(&f, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(f.to_str().unwrap(), false).unwrap();
    sh.pump(Some(Duration::ZERO));
    (sh, f)
}
fn type_bpm(sh: &mut StudioShell, text: &str) {
    sh.app.mouse_down(600.0, 26.0);
    sh.app.mouse_up_at(Some((600.0, 26.0)));
    for c in text.chars() {
        sh.app.key(AppKey::Char(c));
    }
    sh.app.key(AppKey::Enter);
    sh.pump(Some(Duration::ZERO));
}
fn saved_bpm(sh: &mut StudioShell, f: &std::path::Path) -> f64 {
    sh.app.save_requested = true;
    sh.pump(Some(Duration::ZERO));
    yamaar_project::read_project_bytes(&std::fs::read(f).unwrap())
        .unwrap()
        .settings
        .bpm
}

#[test]
fn a_typed_tempo_reaches_the_project_and_the_saved_file() {
    let (mut sh, f) = open();
    type_bpm(&mut sh, "93.5");
    assert_eq!(sh.app.studio.header.bpm, "93.50");
    assert!(sh.app.has_unsaved_changes());
    assert!((saved_bpm(&mut sh, &f) - 93.5).abs() < 1e-9);
}

#[test]
fn a_tempo_outside_20_to_300_is_refused_and_the_old_one_stays() {
    let (mut sh, f) = open();
    type_bpm(&mut sh, "450");
    assert_eq!(sh.app.studio.header.bpm, "120.00");
    type_bpm(&mut sh, "10");
    assert_eq!(sh.app.studio.header.bpm, "120.00");
    let got = saved_bpm(&mut sh, &f);
    assert!((got - 120.0).abs() < 1e-9, "saved {got}");
}

#[test]
fn opening_a_project_with_an_odd_tempo_does_not_rewrite_it() {
    let d = std::env::temp_dir().join(format!("yamaar-bpm-odd-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("o.yamaarproject");
    let mut p = Project::new("o", "Odd");
    p.version = yamaar_project::migrate::TARGET_VERSION; // a current-format project: saving it asks nothing (ADR-0006)
    p.settings.bpm = 123.456;
    std::fs::write(&f, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(f.to_str().unwrap(), false).unwrap();
    sh.pump(Some(Duration::ZERO));
    assert!(
        (saved_bpm(&mut sh, &f) - 123.456).abs() < 1e-9,
        "only a typed change counts"
    );
}
