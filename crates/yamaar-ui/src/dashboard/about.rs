//! About: the name, the version and who made it.

use super::kit::{Kit, PAD, STRIP, T_BODY, T_DISPLAY};
use super::surface::{body_top, column};
use crate::controls;
use yamaar_gfx::Rect;

const FACTS: [(&str, &str); 6] = [
    ("Version", env!("CARGO_PKG_VERSION")),
    ("Build", "the Rust rebuild of YamAarStudio (no build date is recorded)"),
    ("Developer", "YamAar"),
    ("Copyright", "(c) YamAar. All rights reserved."),
    (
        "Third-party software",
        "None. The interface, the audio engine and the file formats are written in Rust with no third-party crates.",
    ),
    ("Website", "No official website is set for this build."),
];

const NAME_H: f32 = 96.0;
const ROW: f32 = 34.0;

fn card() -> Rect {
    let (x, w) = column();
    let h = STRIP + NAME_H + FACTS.len() as f32 * ROW + 6.0;
    Rect::new(x, body_top(), w, h)
}

pub(crate) fn bottom() -> f32 {
    card().bottom()
}

pub(crate) fn draw(k: &mut Kit) {
    let c = card();
    k.card(c);
    k.title(c, "This program");
    let y = c.y + STRIP + 20.0;
    controls::draw_logo(k.c, k.p, k.f, Rect::new(c.x + PAD, y, 56.0, 56.0));
    let x = c.x + PAD + 72.0;
    let w = c.right() - x - PAD;
    k.left(true, "YamAarStudio", x, y + 2.0, w, T_DISPLAY, k.p.text);
    let line = "Music from the first idea to the finished master.";
    k.left(false, line, x, y + 33.0, w, T_BODY, k.p.text_dim);
    for (i, (name, v)) in FACTS.iter().enumerate() {
        let y = c.y + STRIP + NAME_H + i as f32 * ROW;
        let line = Rect::new(c.x + 1.0, y, c.w - 2.0, 1.0);
        k.c.fill_rect(line, k.p.line());
        k.left(false, name, c.x + PAD, y + 9.0, 180.0, T_BODY, k.p.text_dim);
        let x = c.x + PAD + 190.0;
        k.left(true, v, x, y + 9.0, c.right() - x - PAD, T_BODY, k.p.text);
    }
}
