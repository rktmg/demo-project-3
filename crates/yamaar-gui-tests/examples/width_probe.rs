use yamaar_gfx::sfnt::Face;
fn main() {
    for name in ["Regular", "SemiBold", "Bold"] {
        let f = Face::parse(
            std::fs::read(format!(
                "/usr/share/fonts/opentype/inter/InterDisplay-{name}.otf"
            ))
            .unwrap(),
        )
        .unwrap();
        let w = |t: &str, em: f32| {
            t.chars().map(|c| f.advance(f.glyph_index(c))).sum::<f32>() * em / f.units_per_em as f32
        };
        let em17 = 17.0 / ((f.ascent + f.descent) as f32 / f.units_per_em as f32);
        let em9 = 9.0 / ((f.ascent + f.descent) as f32 / f.units_per_em as f32);
        let wr = |t: &str, em: f32| {
            t.chars()
                .map(|c| (f.advance(f.glyph_index(c)) * em / f.units_per_em as f32).round())
                .sum::<f32>()
        };
        println!(
            "   rounded: 124.00 {} 4/4 {} SIGNATURE {} BPM {}",
            wr("124.00", em17),
            wr("4/4", em17),
            wr("SIGNATURE", em9),
            wr("BPM", em9)
        );
        println!(
            "{name:10} asc+desc {} val124.00@17 {:.2} 4/4 {:.2} | SIGNATURE@9 {:.2} BPM {:.2}",
            f.ascent + f.descent,
            w("124.00", em17),
            w("4/4", em17),
            w("SIGNATURE", em9),
            w("BPM", em9)
        );
    }
}
