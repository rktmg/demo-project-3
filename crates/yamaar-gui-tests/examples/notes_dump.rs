//! Writes a PNG of the Studio with the Notes panel open: `cargo run -p yamaar-gui-tests --example notes_dump -- out.png`
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
fn main() {
    let path = std::env::args().nth(1).expect("output png");
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.app.toggle_notes();
    for c in "Verse 1: C  G  Am  F\nLa la la, this is a long line of lyrics that has to wrap around the panel edge.\n\nChorus".chars() {
        if c == '\n' {
            sh.handle_key_down(&yamaar_window::Key::Enter, &Default::default());
        } else {
            sh.handle_text(c);
        }
    }
    sh.pump(Some(Duration::ZERO));
    sh.save_png(&path).expect("write png");
}
