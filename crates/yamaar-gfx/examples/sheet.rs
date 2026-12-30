use yamaar_gfx::*;
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let scale: f32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let mut c = Canvas::new((640.0 * scale) as u32, (420.0 * scale) as u32, scale);
    c.begin_frame(None);
    c.clear(Color::hex(0x1b1d22));
    let fg = Color::hex(0xe6e8ee);
    let lines = [
        "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
        "abcdefghijklmnopqrstuvwxyz",
        "0123456789 !\"#$%&'()*+,-./",
        ":;<=>?@[\\]^_`{|}~",
        "The quick brown fox jumps over the lazy dog.",
    ];
    let mut y = 8.0;
    for (i, size) in [24.0f32, 18.0, 14.0, 12.0, 11.0, 10.0].iter().enumerate() {
        for l in lines.iter().take(if i < 2 { 5 } else { 5 }) {
            let w = if i == 1 {
                Weight::Bold
            } else {
                Weight::Regular
            };
            c.draw_text(l, 8.0, y, *size, w, fg);
            y += size * 1.3;
            if i >= 2 && *l == lines[4] {
                break;
            }
        }
        y += 4.0;
    }
    // primitives
    c.fill_rounded_rect(
        Rect::new(440.0, 10.0, 90.0, 40.0),
        8.0,
        Color::hex(0x3d7bff),
    );
    c.stroke_rounded_rect(
        Rect::new(540.0, 10.0, 90.0, 40.0),
        8.0,
        1.0,
        Color::hex(0xff9d3d),
    );
    c.draw_shadow(
        Rect::new(450.0, 70.0, 80.0, 40.0),
        6.0,
        Shadow {
            dx: 0.0,
            dy: 3.0,
            blur: 10.0,
            spread: 0.0,
            color: Color::BLACK.with_alpha(180),
        },
    );
    c.fill_rounded_rect_gradient(
        Rect::new(450.0, 70.0, 80.0, 40.0),
        6.0,
        Color::hex(0x4a4f5c),
        Color::hex(0x2c2f38),
    );
    c.draw_bevel(
        Rect::new(450.0, 70.0, 80.0, 40.0),
        Color::WHITE.with_alpha(40),
        Color::BLACK.with_alpha(80),
    );
    c.fill_circle(Point::new(580.0, 90.0), 18.0, Color::hex(0x41d19b));
    c.stroke_circle(Point::new(580.0, 90.0), 24.0, 2.0, Color::hex(0xffffff));
    c.stroke_arc(
        Point::new(500.0, 160.0),
        22.0,
        2.4,
        6.9,
        3.0,
        Color::hex(0xff5d73),
    );
    c.draw_line(
        Point::new(440.0, 200.0),
        Point::new(630.0, 230.0),
        2.0,
        Color::hex(0xffd84a),
    );
    let mut p = Path::new();
    p.move_to(450.0, 300.0)
        .cubic_to(480.0, 240.0, 540.0, 360.0, 600.0, 280.0)
        .line_to(600.0, 330.0)
        .line_to(450.0, 330.0)
        .close();
    c.fill_path(&p, Color::hex(0x8a5cff).with_alpha(200));
    c.stroke_path(&p, 1.5, Color::WHITE);
    c.fill_polygon(
        &[(450.0, 350.0), (480.0, 365.0), (450.0, 380.0)],
        Color::hex(0x41d19b),
    );
    c.begin_layer(Rect::new(500.0, 340.0, 120.0, 60.0));
    c.fill_rounded_rect(
        Rect::new(500.0, 340.0, 80.0, 40.0),
        6.0,
        Color::hex(0xff0000),
    );
    c.fill_rounded_rect(
        Rect::new(540.0, 360.0, 80.0, 40.0),
        6.0,
        Color::hex(0x0000ff),
    );
    c.end_layer(0.5);
    let png = png::encode_pixmap(c.pixmap());
    std::fs::write(&args[1], png).unwrap();
}
