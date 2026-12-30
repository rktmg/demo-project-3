//! Renders each of the six floating editors (Mixer, Device, MIDI Editor, Plugins, Audio Editor, Beat Station) through
//! the real `App::draw_floating` paint path, at the floating window's minimum size (480x200), a normal medium size,
//! and a larger size, so the pixels can be inspected directly (not just asserted on) for the Step 5 small-window-layout
//! verification. Usage: `cargo run -p yamaar-gui-tests --example floating_probe -- <out_dir>`.
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::{png, Canvas};
use yamaar_ui::editorbar::LOWER_TABS;
use yamaar_ui::lcd::UiFonts;

fn main() {
    let out_dir = std::env::args().nth(1).expect("output directory");
    std::fs::create_dir_all(&out_dir).unwrap();
    let f = UiFonts::load().expect("a system font");
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");

    let sizes: [(&str, u32, u32); 3] = [
        ("01_min_480x200", 480, 200),
        ("02_medium_900x560", 900, 560),
        ("03_large_1400x900", 1400, 900),
    ];

    for (page, (name, _group, _x, _w)) in LOWER_TABS.iter().enumerate() {
        sh.app.studio.open_page = page;
        let slug = name.to_lowercase().replace(' ', "_");
        for (size_label, w, h) in sizes {
            let mut c = Canvas::new(w, h, 1.0);
            c.begin_frame(None);
            sh.app.draw_floating(&mut c, &f, w as f32, h as f32);
            let path = format!("{out_dir}/{page}_{slug}_{size_label}.png");
            std::fs::write(&path, png::encode_pixmap(c.pixmap())).unwrap();
            println!("wrote {path}");
        }
    }
}
