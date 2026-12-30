use yamaar_gfx::{png, Canvas};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::{preset_palette, ThemeState};
use yamaar_ui::studio::{demo_state, draw_studio};
fn main() {
    let out = std::env::args().nth(1).expect("png");
    let page: usize = std::env::args()
        .nth(2)
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let f = UiFonts::load().expect("fonts");
    let mut c = Canvas::new(1480, 900, 1.0);
    c.begin_frame(None);
    draw_studio(&mut c, &preset_palette(0), &ThemeState::default(), &f, &{
        let mut st = demo_state();
        st.open_page = page;
        st
    });
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
