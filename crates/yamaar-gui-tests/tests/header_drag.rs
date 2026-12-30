//! Step 2.1/2.2 continuation: the header BPM and SIGNATURE fields' JUCE drag-to-scrub and right-click preset
//! behaviour (`BpmField`/`SigField`/`BpmLogic`/`SigLogic`), on top of the existing click-to-type editing covered by
//! `bpm_sync.rs` / `sig_sync.rs`. AUTOMATED headless (no sound card).
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::Project;

const BPM_DOWN: (f32, f32) = (600.0, 26.0);
const SIG_DOWN: (f32, f32) = (680.0, 26.0);

fn open() -> (StudioShell, std::path::PathBuf) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("yamaar-hdrag-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("t.yamaarproject");
    let mut p = Project::new("t", "Drag");
    p.version = yamaar_project::migrate::TARGET_VERSION; // a current-format project: saving it asks nothing (ADR-0006)
    p.settings.bpm = 120.0;
    p.settings.sig_num = 4;
    p.settings.sig_den = 4;
    std::fs::write(&f, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(f.to_str().unwrap(), false).unwrap();
    sh.pump(Some(Duration::ZERO));
    (sh, f)
}

fn saved(sh: &mut StudioShell, f: &std::path::Path) -> (f64, i64, i64) {
    sh.app.save_requested = true;
    sh.pump(Some(Duration::ZERO));
    let p = yamaar_project::read_project_bytes(&std::fs::read(f).unwrap()).unwrap();
    (p.settings.bpm, p.settings.sig_num, p.settings.sig_den)
}

/// A real mouse delivers many small moves, not one big jump: `BpmField`/`SigField` reset their anchor to the exact
/// point the 4 px threshold is first crossed (so the drag does not jump by that initial distance), so a single huge
/// `mouse_drag` call would, correctly, move nothing - the whole distance would be "the threshold". This drives the
/// drag down from `from` to `to` in 1 px steps, the way the original always receives it.
fn drag_from_to(sh: &mut StudioShell, x: f32, from: f32, to: f32) {
    let step: f32 = if to >= from { 1.0 } else { -1.0 };
    let mut y = from;
    while (step > 0.0 && y < to) || (step < 0.0 && y > to) {
        y += step;
        sh.app.mouse_drag(x, y);
    }
    sh.app.mouse_drag(x, to);
    sh.pump(Some(Duration::ZERO));
}

// --- BPM drag ---

#[test]
fn dragging_the_bpm_field_up_raises_the_tempo_live_as_one_undo_step() {
    let (mut sh, f) = open();
    sh.app.mouse_down(BPM_DOWN.0, BPM_DOWN.1);
    drag_from_to(&mut sh, BPM_DOWN.0, BPM_DOWN.1, BPM_DOWN.1 - 10.0);
    let mid = sh.app.studio.header.bpm.clone();
    assert_ne!(mid, "120.00", "the value changes live, mid-drag");
    let mid_v: f64 = mid.parse().unwrap();
    assert!(mid_v > 120.0, "dragging up raises the tempo: {mid}");
    drag_from_to(&mut sh, BPM_DOWN.0, BPM_DOWN.1 - 10.0, BPM_DOWN.1 - 20.0);
    let later_v: f64 = sh.app.studio.header.bpm.parse().unwrap();
    assert!(later_v > mid_v, "still dragging, still rising: {later_v}");
    sh.app.mouse_up_at(Some((BPM_DOWN.0, BPM_DOWN.1 - 20.0)));
    sh.pump(Some(Duration::ZERO));
    assert!(sh.app.has_unsaved_changes());
    assert!(
        sh.app.studio.status_message.contains("BPM"),
        "{}",
        sh.app.studio.status_message
    );
    let after_drag = sh.app.studio.header.bpm.clone();
    // the whole gesture is exactly one undo step: one undo returns to the pre-drag tempo, not a half-way point
    assert!(sh.app.undo());
    assert_eq!(
        sh.app.studio.header.bpm, "120.00",
        "one undo clears the whole drag"
    );
    assert!(sh.app.redo());
    assert_eq!(
        sh.app.studio.header.bpm, after_drag,
        "redo restores the dragged value"
    );
    assert!((saved(&mut sh, &f).0 - after_drag.parse::<f64>().unwrap()).abs() < 1e-9);
}

#[test]
fn a_bpm_drag_is_clamped_to_20_and_300() {
    let (mut sh, _f) = open();
    sh.app.mouse_down(BPM_DOWN.0, BPM_DOWN.1);
    drag_from_to(&mut sh, BPM_DOWN.0, BPM_DOWN.1, BPM_DOWN.1 + 4000.0); // a huge downward drag
    assert_eq!(sh.app.studio.header.bpm, "20.00");
    sh.app.mouse_up_at(Some((BPM_DOWN.0, BPM_DOWN.1 + 4000.0)));
    sh.pump(Some(Duration::ZERO));

    sh.app.mouse_down(BPM_DOWN.0, BPM_DOWN.1);
    drag_from_to(&mut sh, BPM_DOWN.0, BPM_DOWN.1, BPM_DOWN.1 - 4000.0); // a huge upward drag
    assert_eq!(sh.app.studio.header.bpm, "300.00");
    sh.app.mouse_up_at(Some((BPM_DOWN.0, BPM_DOWN.1 - 4000.0)));
}

#[test]
fn a_press_that_never_crosses_the_threshold_still_starts_text_editing() {
    // preserves the existing click-to-type editing exactly: a plain, non-moving click/release still enters edit mode.
    let (mut sh, _f) = open();
    sh.app.mouse_down(BPM_DOWN.0, BPM_DOWN.1);
    sh.app.mouse_drag(BPM_DOWN.0 + 1.0, BPM_DOWN.1 + 1.0); // 1 px jitter, under the 4 px threshold
    sh.app
        .mouse_up_at(Some((BPM_DOWN.0 + 1.0, BPM_DOWN.1 + 1.0)));
    sh.pump(Some(Duration::ZERO));
    assert_eq!(
        sh.app.studio.header.bpm, "",
        "the field cleared for typing, as a plain click always has"
    );
    sh.app.key(yamaar_ui::app::AppKey::Escape);
    assert_eq!(sh.app.studio.header.bpm, "120.00", "escape restores it");
}

// --- SIGNATURE drag ---

#[test]
fn dragging_the_signature_field_up_raises_the_numerator_as_one_undo_step() {
    let (mut sh, f) = open();
    sh.app.mouse_down(SIG_DOWN.0, SIG_DOWN.1);
    drag_from_to(&mut sh, SIG_DOWN.0, SIG_DOWN.1, SIG_DOWN.1 - 15.0); // past the 4 px threshold, 1 step per 10 px
    assert_eq!(sh.app.studio.header.signature, "5/4", "numerator +1");
    sh.app.mouse_up_at(Some((SIG_DOWN.0, SIG_DOWN.1 - 15.0)));
    sh.pump(Some(Duration::ZERO));
    assert!(sh.app.has_unsaved_changes());
    assert!(sh.app.undo());
    assert_eq!(
        sh.app.studio.header.signature, "4/4",
        "one undo clears the whole drag"
    );
    assert!(sh.app.redo());
    assert_eq!(sh.app.studio.header.signature, "5/4");
    assert_eq!(saved(&mut sh, &f).1, 5);
}

#[test]
fn a_signature_drag_clamps_the_numerator_to_1_and_16() {
    let (mut sh, _f) = open();
    sh.app.mouse_down(SIG_DOWN.0, SIG_DOWN.1);
    drag_from_to(&mut sh, SIG_DOWN.0, SIG_DOWN.1, SIG_DOWN.1 - 4000.0);
    assert_eq!(sh.app.studio.header.signature, "16/4");
    sh.app.mouse_up_at(Some((SIG_DOWN.0, SIG_DOWN.1 - 4000.0)));
    sh.pump(Some(Duration::ZERO));

    sh.app.mouse_down(SIG_DOWN.0, SIG_DOWN.1);
    drag_from_to(&mut sh, SIG_DOWN.0, SIG_DOWN.1, SIG_DOWN.1 + 4000.0);
    assert_eq!(sh.app.studio.header.signature, "1/4");
    sh.app.mouse_up_at(Some((SIG_DOWN.0, SIG_DOWN.1 + 4000.0)));
}

#[test]
fn a_signature_drag_updates_bar_and_beat_live() {
    let (mut sh, _f) = open();
    sh.app.studio.view.playhead_beats = 10.0;
    sh.app.studio.refresh_position();
    assert_eq!(sh.app.studio.header.position, "3.3.000");
    sh.app.mouse_down(SIG_DOWN.0, SIG_DOWN.1);
    // numerator 4 -> 6: past the 4 px threshold, then 2 more 10 px steps
    drag_from_to(&mut sh, SIG_DOWN.0, SIG_DOWN.1, SIG_DOWN.1 - 25.0);
    sh.app.studio.refresh_position();
    assert_eq!(sh.app.studio.header.signature, "6/4");
    assert_ne!(
        sh.app.studio.header.position, "3.3.000",
        "bar/beat recompute live during the drag, not only after release"
    );
    sh.app.mouse_up_at(Some((SIG_DOWN.0, SIG_DOWN.1 - 25.0)));
}

// --- right-click presets ---

#[test]
fn right_click_on_bpm_offers_the_six_presets_ticking_the_current_value() {
    let (mut sh, f) = open();
    assert!(sh.app.context_click(BPM_DOWN.0, BPM_DOWN.1));
    let entries = sh.app.popup_entries();
    assert_eq!(entries.len(), 6);
    assert!(
        entries.iter().any(|e| e.0 == "120 BPM" && e.1),
        "120 is ticked"
    );
    let e = entries.iter().find(|e| e.0 == "80 BPM").unwrap();
    let (x, y) = (e.3, e.4);
    sh.app.mouse_down(x, y);
    sh.app.mouse_up_at(Some((x, y)));
    sh.pump(Some(Duration::ZERO));
    assert_eq!(sh.app.studio.header.bpm, "80.00");
    assert_eq!(sh.app.studio.status_message, "Tempo 80.00 BPM.");
    assert!(sh.app.has_unsaved_changes());
    assert!((saved(&mut sh, &f).0 - 80.0).abs() < 1e-9);
    assert!(sh.app.undo());
    assert_eq!(
        sh.app.studio.header.bpm, "120.00",
        "a preset pick is one undo step"
    );
}

#[test]
fn right_click_on_signature_offers_the_eight_presets_ticking_the_current_value() {
    let (mut sh, f) = open();
    assert!(sh.app.context_click(SIG_DOWN.0, SIG_DOWN.1));
    let entries = sh.app.popup_entries();
    assert_eq!(entries.len(), 8);
    assert!(entries.iter().any(|e| e.0 == "4/4" && e.1), "4/4 is ticked");
    let e = entries.iter().find(|e| e.0 == "7/8").unwrap();
    let (x, y) = (e.3, e.4);
    sh.app.mouse_down(x, y);
    sh.app.mouse_up_at(Some((x, y)));
    sh.pump(Some(Duration::ZERO));
    assert_eq!(sh.app.studio.header.signature, "7/8");
    assert_eq!(sh.app.studio.status_message, "Time signature 7/8.");
    assert!(sh.app.has_unsaved_changes());
    assert_eq!(saved(&mut sh, &f), (120.0, 7, 8));
    assert!(sh.app.undo());
    assert_eq!(sh.app.studio.header.signature, "4/4");
}

#[test]
fn right_clicking_while_editing_does_nothing() {
    let (mut sh, _f) = open();
    sh.app.mouse_down(BPM_DOWN.0, BPM_DOWN.1);
    sh.app.mouse_up_at(Some(BPM_DOWN)); // enters edit mode (a non-moving click)
    assert_eq!(sh.app.studio.header.bpm, "");
    assert!(
        !sh.app.context_click(BPM_DOWN.0, BPM_DOWN.1),
        "a right-click mid-edit opens nothing, as in the original"
    );
}
