use yamaar_gfx::{png, Canvas};
use yamaar_ui::dashboard::{draw_dashboard, DashboardState};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;
fn main() {
    let out = std::env::args().nth(1).expect("png");
    let f = UiFonts::load().expect("fonts");
    let mut c = Canvas::new(1480, 900, 1.0);
    c.begin_frame(None);
    draw_dashboard(&mut c, &preset_palette(0), &f, &DashboardState::default());
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
