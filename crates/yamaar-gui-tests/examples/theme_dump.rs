//! Dumps Studio frames (1480x900, raw RGB) for every preset x lower page into the directory given as argument.
//! Used by tools/compare_captures.py to measure the gap to the original's captures. `cargo run -p yamaar-gui-tests --example theme_dump -- DIR`
use yamaar_app::gui::studio_shell::StudioShell;

fn main() {
    let dir = std::env::args().nth(1).expect("output dir");
    std::fs::create_dir_all(&dir).unwrap();
    for preset in 0..yamaar_ui::palette::PRESET_COUNT {
        for page in 0..6usize {
            let Some(mut sh) = StudioShell::headless_scaled(1480, 900, 1.0) else {
                eprintln!("no system font");
                return;
            };
            sh.app.theme.set_preset(preset);
            sh.app.studio.open_page = page;
            sh.render();
            let mut rgb = Vec::with_capacity(1480 * 900 * 3);
            for &p in sh.canvas.pixels() {
                rgb.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
            }
            std::fs::write(format!("{dir}/p{preset}-page{page}.rgb"), rgb).unwrap();
        }
        let mut sh = StudioShell::headless_scaled(1480, 900, 1.0).unwrap();
        sh.app.theme.set_preset(preset);
        sh.app.screen = yamaar_ui::app::Screen::Dashboard;
        sh.render();
        let mut rgb = Vec::new();
        for &p in sh.canvas.pixels() {
            rgb.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
        }
        std::fs::write(format!("{dir}/p{preset}-dash.rgb"), rgb).unwrap();
    }
}
