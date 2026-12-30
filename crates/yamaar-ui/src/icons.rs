//! A small built-in vector icon set (drawn with the renderer's polygons, lines and arcs; no image assets).

use yamaar_gfx::{Canvas, Color, Point, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Stop,
    Record,
    Loop,
    Plus,
    Minus,
    Close,
    Menu,
    Folder,
    Note,
    Mixer,
    Metronome,
    Settings,
    ChevronDown,
    ChevronRight,
    Check,
    Magnet,
    Speaker,
    Search,
}

impl Icon {
    /// Draw the icon centred in `r` (square-fitted) with `color`.
    pub fn draw(&self, c: &mut Canvas, r: Rect, color: Color) {
        let s = r.w.min(r.h);
        let cx = r.x + r.w * 0.5;
        let cy = r.y + r.h * 0.5;
        let u = s / 16.0; // 16-unit design grid
        let p = |x: f32, y: f32| Point::new(cx + (x - 8.0) * u, cy + (y - 8.0) * u);
        let pt = |x: f32, y: f32| (cx + (x - 8.0) * u, cy + (y - 8.0) * u);
        let w = (1.6 * u).max(1.0);
        match self {
            Icon::Play => c.fill_polygon(&[pt(4.0, 2.5), pt(13.5, 8.0), pt(4.0, 13.5)], color),
            Icon::Pause => {
                c.fill_rect(
                    Rect::new(cx - 4.5 * u, cy - 5.0 * u, 3.0 * u, 10.0 * u),
                    color,
                );
                c.fill_rect(
                    Rect::new(cx + 1.5 * u, cy - 5.0 * u, 3.0 * u, 10.0 * u),
                    color,
                );
            }
            Icon::Stop => c.fill_rounded_rect(
                Rect::new(cx - 5.0 * u, cy - 5.0 * u, 10.0 * u, 10.0 * u),
                u,
                color,
            ),
            Icon::Record => c.fill_circle(Point::new(cx, cy), 5.5 * u, color),
            Icon::Loop => {
                c.stroke_arc(Point::new(cx, cy), 5.0 * u, 0.5, 5.3, w, color);
                c.fill_polygon(&[pt(11.0, 1.5), pt(14.5, 5.5), pt(9.0, 6.0)], color);
            }
            Icon::Plus => {
                c.draw_line(p(8.0, 3.0), p(8.0, 13.0), w, color);
                c.draw_line(p(3.0, 8.0), p(13.0, 8.0), w, color);
            }
            Icon::Minus => c.draw_line(p(3.0, 8.0), p(13.0, 8.0), w, color),
            Icon::Close => {
                c.draw_line(p(4.0, 4.0), p(12.0, 12.0), w, color);
                c.draw_line(p(12.0, 4.0), p(4.0, 12.0), w, color);
            }
            Icon::Menu => {
                for y in [4.0, 8.0, 12.0] {
                    c.draw_line(p(3.0, y), p(13.0, y), w, color);
                }
            }
            Icon::Folder => {
                c.fill_polygon(
                    &[
                        pt(1.5, 3.5),
                        pt(6.0, 3.5),
                        pt(7.5, 5.0),
                        pt(14.5, 5.0),
                        pt(14.5, 13.0),
                        pt(1.5, 13.0),
                    ],
                    color,
                );
            }
            Icon::Note => {
                c.fill_circle(p(5.5, 11.5), 2.6 * u, color);
                c.draw_line(p(7.8, 11.0), p(7.8, 2.5), w, color);
                c.draw_line(p(7.8, 2.5), p(12.5, 4.5), w, color);
            }
            Icon::Mixer => {
                for (i, h) in [9.0f32, 5.0, 11.0].iter().enumerate() {
                    let x = 3.5 + i as f32 * 4.5;
                    c.draw_line(p(x, 2.5), p(x, 13.5), w * 0.7, color.faded(0.55));
                    c.fill_rounded_rect(
                        Rect::new(
                            cx + (x - 8.0 - 1.6) * u,
                            cy + (h - 8.0 - 1.2) * u,
                            3.2 * u,
                            2.4 * u,
                        ),
                        0.8 * u,
                        color,
                    );
                }
            }
            Icon::Metronome => {
                c.fill_polygon(
                    &[pt(5.5, 14.0), pt(10.5, 14.0), pt(9.0, 2.5), pt(7.0, 2.5)],
                    color.faded(0.5),
                );
                c.draw_line(p(8.0, 11.5), p(11.0, 4.5), w, color);
            }
            Icon::Settings => {
                c.stroke_circle(Point::new(cx, cy), 4.2 * u, w, color);
                for i in 0..8 {
                    let a = i as f32 * std::f32::consts::FRAC_PI_4;
                    c.draw_line(
                        p(8.0 + 5.2 * a.cos(), 8.0 + 5.2 * a.sin()),
                        p(8.0 + 7.0 * a.cos(), 8.0 + 7.0 * a.sin()),
                        w,
                        color,
                    );
                }
            }
            Icon::ChevronDown => {
                c.draw_line(p(3.5, 6.0), p(8.0, 10.5), w, color);
                c.draw_line(p(8.0, 10.5), p(12.5, 6.0), w, color);
            }
            Icon::ChevronRight => {
                c.draw_line(p(6.0, 3.5), p(10.5, 8.0), w, color);
                c.draw_line(p(10.5, 8.0), p(6.0, 12.5), w, color);
            }
            Icon::Check => {
                c.draw_line(p(3.0, 8.5), p(6.5, 12.0), w * 1.15, color);
                c.draw_line(p(6.5, 12.0), p(13.0, 4.5), w * 1.15, color);
            }
            Icon::Magnet => {
                c.stroke_arc(
                    Point::new(cx, cy + 1.0 * u),
                    4.5 * u,
                    std::f32::consts::PI,
                    std::f32::consts::TAU,
                    3.0 * u,
                    color,
                );
                c.fill_rect(
                    Rect::new(cx - 6.0 * u, cy + 0.5 * u, 3.0 * u, 5.0 * u),
                    color,
                );
                c.fill_rect(
                    Rect::new(cx + 3.0 * u, cy + 0.5 * u, 3.0 * u, 5.0 * u),
                    color,
                );
            }
            Icon::Speaker => {
                c.fill_polygon(
                    &[
                        pt(2.0, 6.0),
                        pt(5.0, 6.0),
                        pt(9.0, 2.5),
                        pt(9.0, 13.5),
                        pt(5.0, 10.0),
                        pt(2.0, 10.0),
                    ],
                    color,
                );
                c.stroke_arc(Point::new(cx - 1.0 * u, cy), 4.5 * u, -0.9, 0.9, w, color);
            }
            Icon::Search => {
                c.stroke_circle(p(7.0, 7.0), 4.0 * u, w, color);
                c.draw_line(p(10.0, 10.0), p(13.5, 13.5), w * 1.2, color);
            }
        }
    }
}
