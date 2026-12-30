//! #23 (part): the header's tips are the original's strings. AUTOMATED headless test of `tooltip_now`.
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;

#[test]
fn the_metronome_button_shows_the_originals_tip() {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.pump(Some(Duration::ZERO));
    sh.app.set_show_tooltips(true);
    let mut tip_at = |x: f32, y: f32| {
        sh.app.mouse_move(x, y);
        for _ in 0..40 {
            sh.app.tick(0.05);
        }
        sh.app.tooltip_now().map(|t| t.2)
    };
    let t = tip_at(1003.0, 26.0).expect("a tip over the metronome button");
    assert!(t.starts_with("Metronome: a click on every beat"), "{t}");
    // over the arrangement far from any control there is none
    assert!(tip_at(1300.0, 700.0).is_none());
}
