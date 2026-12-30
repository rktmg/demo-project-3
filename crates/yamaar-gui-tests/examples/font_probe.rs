//! Renders "BPM 124.00 Neon Skyline" in Inter (system font) with the new sfnt reader, for visual verification.
use yamaar_gfx::{png, sfnt::Face, Canvas, Color, Path};

fn main() {
    let out = std::env::args().nth(1).expect("png");
    let file = std::env::args().nth(2).expect("font file");
    let f = Face::parse(std::fs::read(file).unwrap()).expect("parse");
    println!(
        "upem {} asc {} desc {} glyphs {}",
        f.units_per_em,
        f.ascent,
        f.descent,
        f.num_glyphs()
    );
    let mut c = Canvas::new(520, 120, 1.0);
    c.begin_frame(None);
    c.clear(Color::rgb(16, 17, 20));
    for (row, (txt, px)) in [
        ("BPM 124.00  Neon Skyline  4/4 @#%&", 28.0f32),
        ("All changes saved — Piano Roll Mixer 0123456789", 17.0),
    ]
    .iter()
    .enumerate()
    {
        let mut pen = 8.0f32;
        let s = px / f.units_per_em as f32;
        let mut p = Path::new();
        for ch in txt.chars() {
            let g = f.glyph_index(ch);
            f.outline(g, pen, 36.0 + row as f32 * 44.0, s, &mut p);
            pen += f.advance(g) * s;
        }
        c.fill_path(&p, Color::rgb(232, 234, 238));
    }
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
