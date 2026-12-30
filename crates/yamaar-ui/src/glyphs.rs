//! The YamAarStudio glyph family: hand-authored vector forms on a 24-unit grid, drawn as flat forms.
//! One quiet colour at rest, the accent (or the hue of its role) when on; only the record button is always red.
//! The `Glyph` enum lists every glyph drawn (transport, file, editing, routing ...); a glyph that is not in it is not drawn.

use crate::material::{self, Style, Tone};
use crate::palette::Palette;
use yamaar_gfx::{Canvas, Color, Path, Point, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Play,
    Pause,
    Stop,
    Record,
    ToStart,
    OpenFile,
    Save,
    Undo,
    Redo,
    Loop,
    Metronome,
    Follow,
    Render,
    Notes,
    AutoRead,
    Home,
    Instruments,
    Effects,
    Samples,
    AddFolder,
    Expand,
    NewFile,
    Projects,
    Settings,
    AddAudio,
    AddMidi,
    Minimize,
    Pointer,
    Lasso,
    Range,
    Stretch,
    Knife,
    Trash,
    Reverse,
    Automation,
    Audio,
    Midi,
    Folder,
    Master,
    Full,
    Detach,
    Pencil,
    Eraser,
    Speaker,
    Chord,
    Ghost,
    Magnet,
    Quantize,
    Gain,
    Search,
    Plus,
    Duplicate,
    Cut,
    Copy,
    Paste,
    Fade,
    Marker,
    Info,
    Fit,
    Inspector,
    Spectrum,
    AutoWrite,
    Preroll,
    Close,
    Up,
    Down,
    Left,
    Right,
    Power,
    Bypass,
    Menu,
    Dock,
    Restore,
}

impl Glyph {
    /// Every glyph of the family.
    pub const ALL: [Glyph; 73] = [
        Glyph::Play,
        Glyph::Pause,
        Glyph::Stop,
        Glyph::Record,
        Glyph::ToStart,
        Glyph::OpenFile,
        Glyph::Save,
        Glyph::Undo,
        Glyph::Redo,
        Glyph::Loop,
        Glyph::Metronome,
        Glyph::Follow,
        Glyph::Render,
        Glyph::Notes,
        Glyph::AutoRead,
        Glyph::Home,
        Glyph::Instruments,
        Glyph::Effects,
        Glyph::Samples,
        Glyph::AddFolder,
        Glyph::Expand,
        Glyph::NewFile,
        Glyph::Projects,
        Glyph::Settings,
        Glyph::AddAudio,
        Glyph::AddMidi,
        Glyph::Minimize,
        Glyph::Pointer,
        Glyph::Lasso,
        Glyph::Range,
        Glyph::Stretch,
        Glyph::Knife,
        Glyph::Trash,
        Glyph::Reverse,
        Glyph::Automation,
        Glyph::Audio,
        Glyph::Midi,
        Glyph::Folder,
        Glyph::Master,
        Glyph::Full,
        Glyph::Detach,
        Glyph::Pencil,
        Glyph::Eraser,
        Glyph::Speaker,
        Glyph::Chord,
        Glyph::Ghost,
        Glyph::Magnet,
        Glyph::Quantize,
        Glyph::Gain,
        Glyph::Search,
        Glyph::Plus,
        Glyph::Duplicate,
        Glyph::Cut,
        Glyph::Copy,
        Glyph::Paste,
        Glyph::Fade,
        Glyph::Marker,
        Glyph::Info,
        Glyph::Fit,
        Glyph::Inspector,
        Glyph::Spectrum,
        Glyph::AutoWrite,
        Glyph::Preroll,
        Glyph::Close,
        Glyph::Up,
        Glyph::Down,
        Glyph::Left,
        Glyph::Right,
        Glyph::Power,
        Glyph::Bypass,
        Glyph::Menu,
        Glyph::Dock,
        Glyph::Restore,
    ];
}

/// How a glyph is drawn.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub style: Style,
    /// Explicit hue (a record button that is on stays red); `None`: the accent when on, no hue otherwise.
    pub hue: Option<Color>,
    /// Single colour for the whole glyph.
    pub mono: Option<Color>,
    /// Depth multiplier of the solid forms (`Depth::glyph_depth` of the plate).
    pub depth: f32,
}
impl Default for Look {
    fn default() -> Self {
        Look {
            style: Style::default(),
            hue: None,
            mono: None,
            depth: 1.0,
        }
    }
}

struct Ctx<'a> {
    c: &'a mut Canvas,
    o: Point,
    u: f32,
    body: Tone,
    acc: Tone,
    recess: Color,
    depth: f32,
}

impl Ctx<'_> {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.o.x + x * self.u, self.o.y + y * self.u)
    }
    fn rr(&self, x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
        let mut p = Path::new();
        p.add_rounded_rect(
            Rect::new(
                self.o.x + x * self.u,
                self.o.y + y * self.u,
                w * self.u,
                h * self.u,
            ),
            r * self.u,
        );
        p
    }
    fn poly(&self, pts: &[(f32, f32)]) -> Path {
        let mut p = Path::new();
        for (i, &(x, y)) in pts.iter().enumerate() {
            let (px, py) = self.at(x, y);
            if i == 0 {
                p.move_to(px, py);
            } else {
                p.line_to(px, py);
            }
        }
        p.close();
        p
    }
    fn circ(&self, cx: f32, cy: f32, r: f32) -> Path {
        let mut p = Path::new();
        p.add_ellipse(Rect::new(
            self.o.x + (cx - r) * self.u,
            self.o.y + (cy - r) * self.u,
            2.0 * r * self.u,
            2.0 * r * self.u,
        ));
        p
    }
    /// Thick round-capped / round-joined line through `pts` (24-grid units), as one solid outline.
    fn thick(&self, pts: &[(f32, f32)], width: f32, closed: bool) -> Path {
        let mut p = Path::new();
        let hw = width * 0.5 * self.u;
        let dev: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| self.at(x, y)).collect();
        let n = dev.len();
        let segs = if closed { n } else { n.saturating_sub(1) };
        for i in 0..segs {
            let (a, b) = (dev[i], dev[(i + 1) % n]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let l = (dx * dx + dy * dy).sqrt().max(1e-6);
            let (nx, ny) = (-dy / l * hw, dx / l * hw);
            push_poly(
                &mut p,
                &[
                    (a.0 + nx, a.1 + ny),
                    (b.0 + nx, b.1 + ny),
                    (b.0 - nx, b.1 - ny),
                    (a.0 - nx, a.1 - ny),
                ],
            );
        }
        for &(x, y) in &dev {
            let m = 14;
            let circle: Vec<(f32, f32)> = (0..m)
                .map(|k| {
                    let a = k as f32 / m as f32 * std::f32::consts::TAU;
                    (x + hw * a.cos(), y + hw * a.sin())
                })
                .collect();
            push_poly(&mut p, &circle);
        }
        p
    }
    fn arc_pts(&self, cx: f32, cy: f32, r: f32, from: f32, to: f32) -> Vec<(f32, f32)> {
        let n = (((to - from).abs() * r * self.u / 1.5).ceil() as usize).clamp(4, 80);
        (0..=n)
            .map(|i| {
                let a = from + (to - from) * i as f32 / n as f32;
                (cx + r * a.sin(), cy - r * a.cos())
            })
            .collect()
    }
    /// Arrow head with its tip at (x, y) pointing at `angle` (radians, 0 = up, clockwise).
    fn head(&self, x: f32, y: f32, angle: f32, size: f32) -> Path {
        let (s, c) = angle.sin_cos();
        let pt = |back: f32, side: f32| (x + (-back * s + side * c), y + (back * c + side * s));
        let (b, d) = (pt(size, -size * 0.62), pt(size, size * 0.62));
        self.poly(&[(x, y), b, d])
    }
    fn keys(&mut self, x: f32, y: f32, w: f32, h: f32, black_acc: bool) {
        let body = self.rr(x, y, w, h, 1.5);
        self.fill(&body, false, 0.8);
        for i in 1..4 {
            let cut = self.rr(
                x + w * i as f32 / 4.0 - 0.25,
                y + h * 0.5,
                0.5,
                h * 0.5 - 1.0,
                0.2,
            );
            self.cut(&cut);
        }
        for i in 0..3 {
            if i != 1 {
                let k = self.rr(x + w * (i as f32 + 0.64) / 4.0, y, w * 0.14, h * 0.55, 0.5);
                self.fill(&k, black_acc, 0.6);
            }
        }
    }
    fn plus_badge(&mut self, cx: f32, cy: f32) {
        let a = self.thick(&[(cx - 3.0, cy), (cx + 3.0, cy)], 2.2, false);
        self.fill(&a, true, 1.0);
        let b = self.thick(&[(cx, cy - 3.0), (cx, cy + 3.0)], 2.2, false);
        self.fill(&b, true, 1.0);
    }
    fn folder(&mut self, back_acc: bool, front_acc: bool) {
        let mut b = Path::new();
        for (i, (px, py)) in [
            (2.5, 5.0),
            (9.0, 5.0),
            (11.0, 7.5),
            (21.0, 7.5),
            (21.0, 19.5),
            (2.5, 19.5),
        ]
        .iter()
        .enumerate()
        {
            let (a, c) = self.at(*px, *py);
            if i == 0 {
                b.move_to(a, c);
            } else {
                b.line_to(a, c);
            }
        }
        b.close();
        self.fill(&b, back_acc, 0.8);
        let f = self.poly(&[(2.5, 10.0), (21.0, 10.0), (21.0, 19.5), (2.5, 19.5)]);
        self.fill(&f, front_acc, 0.8);
    }
    fn fill(&mut self, p: &Path, acc: bool, d: f32) {
        let t = if acc { self.acc } else { self.body };
        material::solid(self.c, p, &t, self.u, self.depth * d);
    }
    /// A cut-out (recess) in the form.
    fn cut(&mut self, p: &Path) {
        self.c.fill_path(p, self.recess);
    }
}

/// Adds a closed polygon with positive orientation so overlapping contours union under non-zero filling.
pub(crate) fn push_poly(p: &mut Path, pts: &[(f32, f32)]) {
    let mut a = 0.0;
    for i in 0..pts.len() {
        let (q, r) = (pts[i], pts[(i + 1) % pts.len()]);
        a += q.0 * r.1 - r.0 * q.1;
    }
    let order: Vec<(f32, f32)> = if a < 0.0 {
        pts.iter().rev().copied().collect()
    } else {
        pts.to_vec()
    };
    for (i, &(x, y)) in order.iter().enumerate() {
        if i == 0 {
            p.move_to(x, y);
        } else {
            p.line_to(x, y);
        }
    }
    p.close();
}

/// Closed polygon with rounded corners (radius `r`, device units), as the original's `createPathWithRoundedCorners`.
pub(crate) fn rounded_poly(pts: &[(f32, f32)], r: f32) -> Path {
    let n = pts.len();
    let mut p = Path::new();
    for i in 0..n {
        let (a, b, c) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let (d1, d2) = ((a.0 - b.0, a.1 - b.1), (c.0 - b.0, c.1 - b.1));
        let (l1, l2) = (
            (d1.0 * d1.0 + d1.1 * d1.1).sqrt().max(1e-6),
            (d2.0 * d2.0 + d2.1 * d2.1).sqrt().max(1e-6),
        );
        let t = r.min(l1 * 0.5).min(l2 * 0.5);
        let p1 = (b.0 + d1.0 / l1 * t, b.1 + d1.1 / l1 * t);
        let p2 = (b.0 + d2.0 / l2 * t, b.1 + d2.1 / l2 * t);
        if i == 0 {
            p.move_to(p1.0, p1.1);
        } else {
            p.line_to(p1.0, p1.1);
        }
        p.quad_to(b.0, b.1, p2.0, p2.1);
    }
    p.close();
    p
}

/// Thick round-capped / round-joined polyline in device units as a union-safe outline.
pub(crate) fn stroke_outline(dev: &[(f32, f32)], hw: f32, closed: bool) -> Path {
    let mut p = Path::new();
    let n = dev.len();
    let segs = if closed { n } else { n.saturating_sub(1) };
    for i in 0..segs {
        let (a, b) = (dev[i], dev[(i + 1) % n]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = (dx * dx + dy * dy).sqrt().max(1e-6);
        let (nx, ny) = (-dy / l * hw, dx / l * hw);
        push_poly(
            &mut p,
            &[
                (a.0 + nx, a.1 + ny),
                (b.0 + nx, b.1 + ny),
                (b.0 - nx, b.1 - ny),
                (a.0 - nx, a.1 - ny),
            ],
        );
    }
    for &(x, y) in dev {
        let circle: Vec<(f32, f32)> = (0..14)
            .map(|k| {
                let a = k as f32 / 14.0 * std::f32::consts::TAU;
                (x + hw * a.cos(), y + hw * a.sin())
            })
            .collect();
        push_poly(&mut p, &circle);
    }
    p
}

fn cubic_pts(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    out: &mut Vec<(f32, f32)>,
) {
    for i in 1..=14 {
        let t = i as f32 / 14.0;
        let m = 1.0 - t;
        out.push((
            m * m * m * p0.0 + 3.0 * m * m * t * p1.0 + 3.0 * m * t * t * p2.0 + t * t * t * p3.0,
            m * m * m * p0.1 + 3.0 * m * m * t * p1.1 + 3.0 * m * t * t * p2.1 + t * t * t * p3.1,
        ));
    }
}

fn draw24(x: &mut Ctx, g: Glyph) {
    match g {
        Glyph::Play => {
            let p = x.poly(&[(7.0, 4.0), (7.0, 20.0), (20.0, 12.0)]);
            x.fill(&p, true, 1.0);
        }
        Glyph::Pause => {
            let a = x.rr(6.0, 4.5, 4.2, 15.0, 1.2);
            let b = x.rr(13.8, 4.5, 4.2, 15.0, 1.2);
            x.fill(&a, true, 1.0);
            x.fill(&b, true, 1.0);
        }
        Glyph::Stop => {
            let p = x.rr(5.5, 5.5, 13.0, 13.0, 2.0);
            x.fill(&p, false, 1.0);
        }
        Glyph::Record => {
            let p = x.circ(12.0, 12.0, 7.5);
            x.fill(&p, true, 1.0);
        }
        Glyph::ToStart => {
            let bar = x.rr(4.5, 5.0, 3.0, 14.0, 1.0);
            x.fill(&bar, true, 1.0);
            let tri = x.poly(&[(19.5, 4.5), (19.5, 19.5), (9.0, 12.0)]);
            x.fill(&tri, false, 1.0);
        }
        Glyph::OpenFile => {
            let mut b = Path::new();
            for (i, (px, py)) in [
                (2.5, 5.0),
                (9.0, 5.0),
                (11.0, 7.5),
                (21.0, 7.5),
                (21.0, 19.5),
                (2.5, 19.5),
            ]
            .iter()
            .enumerate()
            {
                let (a, c) = x.at(*px, *py);
                if i == 0 {
                    b.move_to(a, c);
                } else {
                    b.line_to(a, c);
                }
            }
            b.close();
            x.fill(&b, false, 0.8);
            let f = x.poly(&[(2.5, 10.0), (21.0, 10.0), (21.0, 19.5), (2.5, 19.5)]);
            x.fill(&f, true, 0.8);
        }
        Glyph::Undo | Glyph::Redo => {
            let sg = if g == Glyph::Redo { -1.0f32 } else { 1.0 };
            let mut pts = vec![(12.0 - sg * 5.5, 9.5)];
            cubic_pts(
                (12.0 - sg * 5.5, 9.5),
                (12.0 - sg * 1.0, 5.5),
                (12.0 + sg * 7.5, 7.0),
                (12.0 + sg * 7.5, 13.5),
                &mut pts,
            );
            cubic_pts(
                (12.0 + sg * 7.5, 13.5),
                (12.0 + sg * 7.5, 17.0),
                (12.0 + sg * 4.0, 19.0),
                (12.0 + sg * 1.0, 19.0),
                &mut pts,
            );
            let body = x.thick(&pts, 2.4, false);
            x.fill(&body, false, 1.0);
            let h = x.head(12.0 - sg * 8.2, 9.5, sg * -std::f32::consts::FRAC_PI_2, 4.5);
            x.fill(&h, true, 1.0);
        }
        Glyph::Loop => {
            let a = x.arc_pts(12.0, 12.0, 6.5, 0.55, 2.7);
            let b = x.arc_pts(12.0, 12.0, 6.5, 3.7, 5.85);
            let (pa, pb) = (x.thick(&a, 2.4, false), x.thick(&b, 2.4, false));
            x.fill(&pa, false, 1.0);
            x.fill(&pb, false, 1.0);
            let h1 = x.head(17.3, 15.9, 2.6, 4.2);
            let h2 = x.head(6.7, 8.1, -0.55, 4.2);
            x.fill(&h1, true, 1.0);
            x.fill(&h2, true, 1.0);
        }
        Glyph::Metronome => {
            let b = x.poly(&[
                (8.5, 20.5),
                (15.5, 20.5),
                (17.5, 20.5),
                (14.0, 3.5),
                (10.0, 3.5),
                (6.5, 20.5),
            ]);
            x.fill(&b, false, 1.0);
            let slot = x.rr(11.2, 8.0, 1.6, 9.0, 0.5);
            x.cut(&slot);
            let arm = x.thick(&[(12.0, 16.5), (16.5, 6.5)], 1.6, false);
            x.fill(&arm, true, 1.0);
            let w = x.circ(15.8, 8.0, 1.6);
            x.fill(&w, true, 1.0);
        }
        Glyph::Follow => {
            let bar = x.rr(11.0, 3.0, 2.2, 18.0, 0.8);
            x.fill(&bar, true, 1.0);
            let l = x.poly(&[(5.0, 7.5), (5.0, 16.5), (10.0, 12.0)]);
            x.fill(&l, false, 1.0);
            let r = x.poly(&[(19.5, 7.5), (19.5, 16.5), (14.5, 12.0)]);
            x.fill(&r, false, 0.7);
        }
        Glyph::Render => {
            let tray = x.rr(3.5, 16.0, 17.0, 4.5, 1.4);
            x.fill(&tray, false, 0.8);
            let shaft = x.thick(&[(12.0, 3.5), (12.0, 12.5)], 3.0, false);
            x.fill(&shaft, true, 1.0);
            let t = x.poly(&[(6.5, 11.5), (17.5, 11.5), (12.0, 17.0)]);
            x.fill(&t, true, 1.0);
        }
        Glyph::Notes => {
            let page = x.rr(4.5, 4.5, 15.0, 17.0, 2.0);
            x.fill(&page, false, 0.8);
            let clip = x.rr(8.5, 2.5, 7.0, 4.0, 1.2);
            x.fill(&clip, true, 0.8);
            for i in 0..3 {
                let l = x.rr(7.5, 10.0 + i as f32 * 3.4, 9.0, 1.3, 0.5);
                x.cut(&l);
            }
        }
        Glyph::AutoRead => {
            let mut pts = vec![(3.0, 17.0)];
            cubic_pts((3.0, 17.0), (7.0, 17.0), (7.0, 6.0), (12.0, 8.5), &mut pts);
            pts.push((14.0, 7.0));
            let curve = x.thick(&pts, 2.2, false);
            x.fill(&curve, false, 1.0);
            let t = x.poly(&[(15.0, 11.0), (15.0, 20.0), (22.0, 15.5)]);
            x.fill(&t, true, 0.8);
        }
        Glyph::Home => {
            let roof = x.poly(&[
                (12.0, 3.0),
                (22.0, 11.5),
                (19.6, 11.5),
                (12.0, 5.5),
                (4.4, 11.5),
                (2.0, 11.5),
            ]);
            x.fill(&roof, true, 1.0);
            let body = x.poly(&[
                (5.5, 11.0),
                (12.0, 6.0),
                (18.5, 11.0),
                (18.5, 20.5),
                (5.5, 20.5),
            ]);
            x.fill(&body, false, 0.8);
            let door = x.rr(10.0, 14.0, 4.0, 6.5, 0.8);
            x.cut(&door);
        }
        Glyph::Instruments => x.keys(2.5, 4.5, 19.0, 15.0, true),
        Glyph::Effects => {
            let ring = x.circ(12.0, 12.5, 8.5);
            x.fill(&ring, false, 1.0);
            let hole = x.circ(12.0, 12.5, 5.0);
            x.cut(&hole);
            let hand = x.thick(&[(12.0, 12.5), (15.2, 7.8)], 2.4, false);
            x.fill(&hand, true, 1.0);
        }
        Glyph::Samples => {
            let body = x.rr(3.0, 4.5, 18.0, 15.0, 3.0);
            x.fill(&body, false, 0.8);
            for (i, h) in [4.0f32, 8.0, 11.0, 6.0, 9.0].iter().enumerate() {
                let bar = x.rr(6.0 + i as f32 * 2.9, 12.0 - h * 0.5, 1.8, *h, 0.8);
                x.fill(&bar, true, 0.5);
            }
        }
        Glyph::AddFolder => {
            x.folder(false, false);
            x.plus_badge(18.0, 6.5);
        }
        Glyph::Expand => {
            let a = x.thick(&[(6.0, 10.0), (12.0, 4.5), (18.0, 10.0)], 2.4, false);
            x.fill(&a, false, 1.0);
            let b = x.thick(&[(6.0, 14.0), (12.0, 19.5), (18.0, 14.0)], 2.4, false);
            x.fill(&b, false, 1.0);
        }
        Glyph::NewFile => {
            let (px, py, w, h, f) = (5.0f32, 2.5f32, 14.0f32, 19.0f32, 5.0f32);
            let page = x.poly(&[
                (px, py),
                (px + w - f, py),
                (px + w, py + f),
                (px + w, py + h),
                (px, py + h),
            ]);
            x.fill(&page, false, 0.8);
            x.plus_badge(12.0, 13.5);
        }
        Glyph::Projects => {
            let top = x.poly(&[(12.0, 3.0), (22.0, 8.0), (12.0, 13.0), (2.0, 8.0)]);
            x.fill(&top, true, 0.8);
            let base = x.poly(&[
                (2.0, 11.5),
                (12.0, 16.5),
                (22.0, 11.5),
                (22.0, 14.0),
                (12.0, 19.0),
                (2.0, 14.0),
            ]);
            x.fill(&base, false, 0.8);
        }
        Glyph::AddAudio => {
            for (i, h) in [6.0f32, 12.0, 16.0, 9.0, 13.0].iter().enumerate() {
                let bar = x.rr(3.0 + i as f32 * 3.4, 12.0 - h * 0.5 + 1.5, 2.2, *h, 1.0);
                x.fill(&bar, false, 0.7);
            }
            x.plus_badge(18.5, 6.0);
        }
        Glyph::AddMidi => {
            x.keys(2.5, 9.0, 15.0, 11.0, true);
            x.plus_badge(19.0, 6.0);
        }
        Glyph::Minimize => {
            let a = x.thick(&[(6.0, 5.0), (12.0, 10.5), (18.0, 5.0)], 2.4, false);
            x.fill(&a, false, 1.0);
            let b = x.thick(&[(6.0, 19.0), (12.0, 13.5), (18.0, 19.0)], 2.4, false);
            x.fill(&b, false, 1.0);
        }
        Glyph::Pointer => {
            let p = x.poly(&[
                (6.0, 3.0),
                (6.0, 18.5),
                (10.0, 14.8),
                (12.8, 20.8),
                (15.4, 19.6),
                (12.7, 13.8),
                (18.0, 13.8),
            ]);
            x.fill(&p, true, 1.0);
        }
        Glyph::Lasso => {
            let ell: Vec<(f32, f32)> = (0..48)
                .map(|k| {
                    let a = k as f32 / 48.0 * std::f32::consts::TAU;
                    (12.0 + 8.5 * a.cos(), 10.0 + 5.5 * a.sin())
                })
                .collect();
            let ring = x.thick(&ell, 2.2, true);
            x.fill(&ring, false, 1.0);
            let tail = x.thick(&[(9.0, 15.2), (8.0, 19.5), (11.0, 21.0)], 1.8, false);
            x.fill(&tail, true, 1.0);
        }
        Glyph::Range => {
            let l = x.thick(
                &[(7.0, 5.0), (4.0, 5.0), (4.0, 19.0), (7.0, 19.0)],
                2.2,
                false,
            );
            x.fill(&l, true, 1.0);
            let r = x.thick(
                &[(17.0, 5.0), (20.0, 5.0), (20.0, 19.0), (17.0, 19.0)],
                2.2,
                false,
            );
            x.fill(&r, true, 1.0);
            let m = x.thick(&[(8.5, 12.0), (15.5, 12.0)], 1.8, false);
            x.fill(&m, false, 1.0);
        }
        Glyph::Stretch => {
            let bar = x.rr(11.0, 4.5, 2.0, 15.0, 0.8);
            x.fill(&bar, false, 0.7);
            let line = x.thick(&[(4.5, 12.0), (19.5, 12.0)], 2.0, false);
            x.fill(&line, true, 1.0);
            let pi = std::f32::consts::PI;
            let h1 = x.head(3.0, 12.0, -pi / 2.0, 4.6);
            x.fill(&h1, true, 1.0);
            let h2 = x.head(21.0, 12.0, pi / 2.0, 4.6);
            x.fill(&h2, true, 1.0);
        }
        Glyph::Knife => {
            let blade = x.poly(&[(4.0, 20.0), (5.0, 8.5), (16.0, 3.0), (17.0, 11.0)]);
            x.fill(&blade, true, 1.0);
            let guard = x.rr(13.5, 13.0, 7.5, 3.4, 1.2);
            x.fill(&guard, false, 1.0);
            let grip = x.rr(16.5, 14.5, 5.0, 4.4, 1.4);
            x.fill(&grip, false, 0.7);
        }
        Glyph::Trash => {
            let bin = x.poly(&[(6.0, 8.0), (18.0, 8.0), (16.8, 20.5), (7.2, 20.5)]);
            x.fill(&bin, false, 1.0);
            let lid = x.rr(4.5, 5.0, 15.0, 2.6, 1.0);
            x.fill(&lid, true, 1.0);
            let knob = x.rr(9.5, 2.8, 5.0, 2.6, 0.9);
            x.fill(&knob, true, 0.7);
            let c1 = x.rr(9.2, 10.5, 1.4, 7.5, 0.5);
            x.cut(&c1);
            let c2 = x.rr(13.4, 10.5, 1.4, 7.5, 0.5);
            x.cut(&c2);
        }
        Glyph::Reverse => {
            let a = x.poly(&[(11.5, 5.5), (11.5, 18.5), (3.0, 12.0)]);
            x.fill(&a, true, 1.0);
            let b = x.poly(&[(21.0, 5.5), (21.0, 18.5), (12.5, 12.0)]);
            x.fill(&b, false, 1.0);
        }
        Glyph::Automation => {
            let pts = [(3.5f32, 17.0f32), (9.0, 8.0), (14.5, 14.5), (20.5, 5.5)];
            let line = x.thick(&pts, 1.9, false);
            x.fill(&line, false, 0.8);
            for (px, py) in pts {
                let d = x.circ(px, py, 2.3);
                x.fill(&d, true, 0.8);
            }
        }
        Glyph::Audio => {
            for (i, h) in [6.0f32, 11.0, 17.0, 9.0, 14.0, 7.0].iter().enumerate() {
                let bar = x.rr(3.0 + i as f32 * 3.2, 12.0 - h * 0.5, 2.2, *h, 1.0);
                x.fill(&bar, i % 2 == 1, 0.7);
            }
        }
        Glyph::Midi => x.keys(3.0, 5.0, 18.0, 14.0, true),
        Glyph::Folder => x.folder(true, false),
        Glyph::Pencil => {
            let body = x.poly(&[
                (4.0, 20.5),
                (5.0, 15.5),
                (16.0, 4.5),
                (19.5, 8.0),
                (8.5, 19.0),
            ]);
            x.fill(&body, true, 1.0);
            let tip = x.poly(&[(4.0, 20.5), (5.0, 15.5), (8.5, 19.0)]);
            x.fill(&tip, false, 0.7);
        }
        Glyph::Eraser => {
            let a = x.poly(&[(3.5, 14.0), (12.5, 4.5), (20.5, 11.5), (11.5, 19.5)]);
            x.fill(&a, false, 1.0);
            let b = x.poly(&[(3.5, 14.0), (8.2, 9.0), (16.3, 16.2), (11.5, 19.5)]);
            x.fill(&b, true, 0.8);
            let base = x.rr(3.0, 20.5, 18.0, 1.8, 0.8);
            x.fill(&base, false, 0.4);
        }
        Glyph::Speaker => {
            let cone = x.poly(&[
                (3.5, 9.5),
                (7.5, 9.5),
                (12.5, 5.0),
                (12.5, 19.0),
                (7.5, 14.5),
                (3.5, 14.5),
            ]);
            x.fill(&cone, false, 1.0);
            let pi = std::f32::consts::PI;
            let a = x.arc_pts(12.5, 12.0, 5.0, pi * 0.2, pi * 0.8);
            let a = x.thick(&a, 2.0, false);
            x.fill(&a, true, 1.0);
            let b = x.arc_pts(12.5, 12.0, 8.4, pi * 0.25, pi * 0.75);
            let b = x.thick(&b, 2.0, false);
            x.fill(&b, true, 0.8);
        }
        Glyph::Chord => {
            let a = x.circ(9.0, 17.0, 3.2);
            x.fill(&a, false, 1.0);
            let b = x.circ(9.0, 10.5, 3.2);
            x.fill(&b, true, 1.0);
            let c2 = x.circ(15.5, 6.5, 3.2);
            x.fill(&c2, false, 1.0);
            let stem = x.rr(11.7, 3.5, 1.4, 14.0, 0.5);
            x.fill(&stem, false, 0.5);
        }
        Glyph::Ghost => {
            let mut p = Path::new();
            let pts = [(4.5f32, 20.5f32), (4.5, 11.0)];
            let (m, l) = (x.at(pts[0].0, pts[0].1), x.at(pts[1].0, pts[1].1));
            p.move_to(m.0, m.1);
            p.line_to(l.0, l.1);
            let (c1, c2, e) = (x.at(4.5, 1.5), x.at(19.5, 1.5), x.at(19.5, 11.0));
            p.cubic_to(c1.0, c1.1, c2.0, c2.1, e.0, e.1);
            for q in [(19.5, 20.5), (16.2, 17.5), (12.0, 20.5), (7.8, 17.5)] {
                let a = x.at(q.0, q.1);
                p.line_to(a.0, a.1);
            }
            p.close();
            x.fill(&p, true, 0.8);
            let e1 = x.circ(9.2, 11.0, 1.7);
            x.cut(&e1);
            let e2 = x.circ(14.8, 11.0, 1.7);
            x.cut(&e2);
        }
        Glyph::Magnet => {
            let mut pts = vec![(6.0f32, 4.5f32), (6.0, 13.0)];
            // cubic (6,13) (6,21) (18,21) (18,13)
            for k in 1..=16 {
                let t = k as f32 / 16.0;
                let u = 1.0 - t;
                let px = u * u * u * 6.0
                    + 3.0 * u * u * t * 6.0
                    + 3.0 * u * t * t * 18.0
                    + t * t * t * 18.0;
                let py = u * u * u * 13.0
                    + 3.0 * u * u * t * 21.0
                    + 3.0 * u * t * t * 21.0
                    + t * t * t * 13.0;
                pts.push((px, py));
            }
            pts.push((18.0, 4.5));
            let body = x.thick(&pts, 4.0, false);
            x.fill(&body, false, 1.0);
            let l = x.rr(4.0, 3.0, 4.0, 4.5, 0.8);
            x.fill(&l, true, 1.0);
            let r = x.rr(16.0, 3.0, 4.0, 4.5, 0.8);
            x.fill(&r, true, 1.0);
        }
        Glyph::Quantize => {
            for i in 0..4 {
                let b = x.rr(3.5 + i as f32 * 5.0, 4.0, 1.6, 16.0, 0.6);
                x.fill(&b, false, 0.4);
            }
            let a = x.rr(3.5, 9.5, 8.0, 5.5, 1.4);
            x.fill(&a, true, 1.0);
            let b = x.rr(13.5, 15.5, 7.0, 4.0, 1.2);
            x.fill(&b, false, 0.8);
        }
        Glyph::Gain => {
            let a = x.rr(3.5, 14.0, 4.2, 6.0, 1.0);
            x.fill(&a, false, 0.8);
            let b = x.rr(9.9, 9.0, 4.2, 11.0, 1.0);
            x.fill(&b, false, 0.8);
            let c2 = x.rr(16.3, 3.5, 4.2, 16.5, 1.0);
            x.fill(&c2, true, 0.8);
        }
        Glyph::Search => {
            let ring: Vec<(f32, f32)> = (0..40)
                .map(|k| {
                    let a = k as f32 / 40.0 * std::f32::consts::TAU;
                    (10.0 + 6.2 * a.cos(), 10.0 + 6.2 * a.sin())
                })
                .collect();
            let r = x.thick(&ring, 2.4, true);
            x.fill(&r, false, 1.0);
            let h = x.thick(&[(14.8, 14.8), (20.5, 20.5)], 3.0, false);
            x.fill(&h, true, 1.0);
        }
        Glyph::Plus => {
            x.plus_badge(12.0, 12.0);
            let a = x.thick(&[(4.0, 12.0), (20.0, 12.0)], 3.0, false);
            x.fill(&a, true, 0.6);
            let b = x.thick(&[(12.0, 4.0), (12.0, 20.0)], 3.0, false);
            x.fill(&b, true, 0.6);
        }
        Glyph::Duplicate => {
            let a = x.rr(3.5, 3.5, 11.5, 11.5, 2.0);
            x.fill(&a, false, 0.8);
            let b = x.rr(9.0, 9.0, 11.5, 11.5, 2.0);
            x.fill(&b, true, 0.9);
        }
        Glyph::Full => {
            for pts in [
                [(4.0, 9.0), (4.0, 4.0), (9.0, 4.0)],
                [(15.0, 4.0), (20.0, 4.0), (20.0, 9.0)],
                [(20.0, 15.0), (20.0, 20.0), (15.0, 20.0)],
                [(9.0, 20.0), (4.0, 20.0), (4.0, 15.0)],
            ] {
                let l = x.thick(&pts, 2.4, false);
                x.fill(&l, false, 1.0);
            }
        }
        Glyph::Detach => {
            let sq = x.rr(3.5, 7.5, 13.0, 13.0, 2.0);
            x.fill(&sq, false, 0.8);
            let ln = x.thick(&[(12.0, 12.0), (19.5, 4.5)], 2.2, false);
            x.fill(&ln, true, 1.0);
            let h = x.head(21.0, 3.0, std::f32::consts::PI * 0.75, 5.0);
            x.fill(&h, true, 1.0);
        }
        Glyph::Cut => {
            for pts in [[(7.0, 16.0), (17.0, 3.5)], [(17.0, 16.0), (7.0, 3.5)]] {
                let l = x.thick(&pts, 2.2, false);
                x.fill(&l, false, 1.0);
            }
            for cx in [7.0f32, 17.0] {
                let ring: Vec<(f32, f32)> = (0..24)
                    .map(|k| {
                        let a = k as f32 / 24.0 * std::f32::consts::TAU;
                        (cx + 3.0 * a.cos(), 18.0 + 3.0 * a.sin())
                    })
                    .collect();
                let r = x.thick(&ring, 1.8, true);
                x.fill(&r, true, 1.0);
            }
        }
        Glyph::Copy => {
            let a = x.rr(3.5, 3.5, 11.0, 13.0, 2.0);
            x.fill(&a, false, 0.8);
            let b = x.rr(9.5, 8.5, 11.0, 13.0, 2.0);
            x.fill(&b, true, 0.9);
        }
        Glyph::Paste => {
            let a = x.rr(4.5, 4.5, 15.0, 17.0, 2.0);
            x.fill(&a, false, 0.8);
            let clip = x.rr(8.5, 2.5, 7.0, 4.0, 1.2);
            x.fill(&clip, false, 0.6);
            let b = x.rr(8.0, 11.0, 11.5, 10.0, 1.6);
            x.fill(&b, true, 0.9);
        }
        Glyph::Fade => {
            let t = x.poly(&[(3.0, 19.0), (3.0, 5.0), (21.0, 19.0)]);
            x.fill(&t, true, 0.8);
            let top = x.thick(&[(3.0, 5.0), (21.0, 5.0)], 1.6, false);
            x.fill(&top, false, 0.6);
            let l = x.thick(&[(3.0, 5.0), (3.0, 19.0)], 2.0, false);
            x.fill(&l, false, 0.7);
        }
        Glyph::Marker => {
            let pole = x.rr(5.2, 3.0, 2.2, 18.5, 0.9);
            x.fill(&pole, false, 1.0);
            let flag = x.poly(&[
                (7.4, 4.0),
                (19.5, 4.0),
                (16.0, 8.6),
                (19.5, 13.2),
                (7.4, 13.2),
            ]);
            x.fill(&flag, true, 1.0);
        }
        Glyph::Info => {
            let d = x.circ(12.0, 12.0, 9.0);
            x.fill(&d, false, 1.0);
            let dot = x.circ(12.0, 7.6, 1.6);
            x.fill(&dot, true, 0.6);
            let bar = x.rr(10.6, 10.5, 2.8, 7.5, 1.0);
            x.fill(&bar, true, 0.6);
        }
        Glyph::Fit => {
            for px in [3.5f32, 20.5] {
                let l = x.thick(&[(px, 5.0), (px, 19.0)], 2.2, false);
                x.fill(&l, false, 1.0);
            }
            let m = x.thick(&[(7.0, 12.0), (17.0, 12.0)], 2.0, false);
            x.fill(&m, true, 1.0);
            let h1 = x.head(8.5, 12.0, -std::f32::consts::FRAC_PI_2, 4.2);
            x.fill(&h1, true, 1.0);
            let h2 = x.head(15.5, 12.0, std::f32::consts::FRAC_PI_2, 4.2);
            x.fill(&h2, true, 1.0);
        }
        Glyph::Inspector => {
            let a = x.rr(3.0, 4.0, 18.0, 16.0, 2.4);
            x.fill(&a, false, 0.8);
            let b = x.rr(14.0, 4.0, 7.0, 16.0, 2.0);
            x.fill(&b, true, 0.8);
            for (y, w) in [(7.5f32, 6.5f32), (11.0, 6.5), (14.5, 4.5)] {
                let cut = x.rr(5.5, y, w, 1.3, 0.5);
                x.cut(&cut);
            }
        }
        Glyph::Spectrum => {
            for (i, hgt) in [7.0f32, 14.0, 10.0, 17.0, 9.0].iter().enumerate() {
                let b = x.rr(3.5 + i as f32 * 3.8, 20.0 - hgt, 2.8, *hgt, 0.8);
                x.fill(&b, i == 3, 1.0);
            }
        }
        Glyph::AutoWrite => {
            let mut pts = vec![(3.0, 17.0)];
            cubic_pts((3.0, 17.0), (7.0, 17.0), (7.0, 6.0), (12.0, 8.5), &mut pts);
            pts.push((14.0, 7.0));
            let curve = x.thick(&pts, 2.2, false);
            x.fill(&curve, false, 1.0);
            let d = x.circ(18.2, 15.5, 3.8);
            x.fill(&d, true, 1.0);
        }
        Glyph::Preroll => {
            let ring: Vec<(f32, f32)> = (0..40)
                .map(|k| {
                    let a = k as f32 / 40.0 * std::f32::consts::TAU;
                    (12.0 + 7.5 * a.cos(), 13.0 + 7.5 * a.sin())
                })
                .collect();
            let r = x.thick(&ring, 2.2, true);
            x.fill(&r, false, 1.0);
            let h1 = x.thick(&[(12.0, 13.0), (12.0, 8.5)], 2.0, false);
            x.fill(&h1, true, 1.0);
            let h2 = x.thick(&[(12.0, 13.0), (15.5, 15.0)], 2.0, false);
            x.fill(&h2, true, 1.0);
            let cap = x.rr(9.5, 2.0, 5.0, 2.2, 1.0);
            x.fill(&cap, false, 0.7);
        }
        Glyph::Close => {
            for pts in [[(6.0, 6.0), (18.0, 18.0)], [(18.0, 6.0), (6.0, 18.0)]] {
                let l = x.thick(&pts, 2.8, false);
                x.fill(&l, false, 1.0);
            }
        }
        Glyph::Up => {
            let l = x.thick(&[(5.5, 15.5), (12.0, 8.5), (18.5, 15.5)], 3.0, false);
            x.fill(&l, false, 1.0);
        }
        Glyph::Down => {
            let l = x.thick(&[(5.5, 8.5), (12.0, 15.5), (18.5, 8.5)], 3.0, false);
            x.fill(&l, false, 1.0);
        }
        Glyph::Left => {
            let l = x.thick(&[(15.5, 5.5), (8.5, 12.0), (15.5, 18.5)], 3.0, false);
            x.fill(&l, false, 1.0);
        }
        Glyph::Right => {
            let l = x.thick(&[(8.5, 5.5), (15.5, 12.0), (8.5, 18.5)], 3.0, false);
            x.fill(&l, false, 1.0);
        }
        Glyph::Power => {
            let a = x.arc_pts(12.0, 13.0, 7.5, 0.75, 2.0 * std::f32::consts::PI - 0.75);
            let arc = x.thick(&a, 2.6, false);
            x.fill(&arc, false, 1.0);
            let l = x.thick(&[(12.0, 3.0), (12.0, 12.0)], 2.8, false);
            x.fill(&l, true, 1.0);
        }
        Glyph::Bypass => {
            let b = x.rr(8.0, 11.5, 8.0, 8.0, 1.8);
            x.fill(&b, false, 0.7);
            let mut pts = vec![(2.5, 15.5), (5.5, 15.5)];
            cubic_pts((5.5, 15.5), (5.5, 5.5), (18.5, 5.5), (18.5, 15.5), &mut pts);
            pts.push((17.0, 15.5));
            let curve = x.thick(&pts, 2.2, false);
            x.fill(&curve, true, 1.0);
            let h = x.head(21.6, 15.5, std::f32::consts::FRAC_PI_2, 4.2);
            x.fill(&h, true, 1.0);
        }
        Glyph::Menu => {
            for cy in [5.5f32, 12.0, 18.5] {
                let d = x.circ(12.0, cy, 2.2);
                x.fill(&d, false, 1.0);
            }
        }
        Glyph::Dock => {
            let a = x.rr(7.5, 3.5, 13.0, 13.0, 2.0);
            x.fill(&a, false, 0.8);
            let l = x.thick(&[(12.0, 12.0), (4.5, 19.5)], 2.2, false);
            x.fill(&l, true, 1.0);
            let h = x.head(3.0, 21.0, -std::f32::consts::FRAC_PI_4, 5.0);
            x.fill(&h, true, 1.0);
        }
        Glyph::Restore => {
            for pts in [
                [(4.0, 9.0), (9.0, 9.0), (9.0, 4.0)],
                [(15.0, 4.0), (15.0, 9.0), (20.0, 9.0)],
                [(20.0, 15.0), (15.0, 15.0), (15.0, 20.0)],
                [(9.0, 20.0), (9.0, 15.0), (4.0, 15.0)],
            ] {
                let l = x.thick(&pts, 2.4, false);
                x.fill(&l, false, 1.0);
            }
        }
        Glyph::Master => {
            let c1 = x.rr(10.6, 3.5, 2.8, 17.0, 1.2);
            x.cut(&c1);
            let b = x.rr(6.5, 8.5, 11.0, 5.5, 1.8);
            x.fill(&b, true, 1.0);
            let c2 = x.rr(8.5, 10.7, 7.0, 1.0, 0.4);
            x.cut(&c2);
        }
        Glyph::Settings => {
            let mut gear = Path::new();
            let ctr = x.at(12.0, 12.0);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (sa, ca) = a.sin_cos();
                let tooth: Vec<(f32, f32)> =
                    [(-1.7f32, -10.2f32), (1.7, -10.2), (1.7, -5.6), (-1.7, -5.6)]
                        .iter()
                        .map(|&(tx, ty)| {
                            (
                                ctr.0 + (tx * ca - ty * sa) * x.u,
                                ctr.1 + (tx * sa + ty * ca) * x.u,
                            )
                        })
                        .collect();
                push_poly(&mut gear, &tooth);
            }
            let disc: Vec<(f32, f32)> = (0..32)
                .map(|k| {
                    let a = k as f32 / 32.0 * std::f32::consts::TAU;
                    (ctr.0 + 7.2 * x.u * a.cos(), ctr.1 + 7.2 * x.u * a.sin())
                })
                .collect();
            push_poly(&mut gear, &disc);
            x.fill(&gear, false, 1.0);
            let hole = x.circ(12.0, 12.0, 3.4);
            x.cut(&hole);
        }
        Glyph::Save => {
            let p = x.poly(&[
                (4.0, 4.0),
                (17.0, 4.0),
                (20.0, 7.0),
                (20.0, 20.0),
                (4.0, 20.0),
            ]);
            x.fill(&p, false, 0.8);
            let top = x.rr(7.0, 4.0, 8.5, 5.2, 0.8);
            x.fill(&top, true, 0.6);
            let slot = x.rr(7.0, 12.5, 10.0, 7.5, 1.0);
            x.cut(&slot);
        }
    }
}

/// Where icons are painted, for the layout tests. The square of the icon is noted as it is handed to the painter, so it does not
/// depend on colours, contrast or soft edges.
#[cfg(feature = "layout-trace")]
pub mod trace {
    use yamaar_gfx::{Canvas, Rect};

    thread_local! {
        static NOTED: std::cell::RefCell<Option<Vec<(String, Rect)>>> = const { std::cell::RefCell::new(None) };
    }

    /// The visible icons that `paint` draws on this thread, with their squares in device pixels.
    pub fn during(paint: impl FnOnce()) -> Vec<(String, Rect)> {
        NOTED.with(|n| *n.borrow_mut() = Some(Vec::new()));
        paint();
        NOTED.with(|n| n.borrow_mut().take()).unwrap_or_default()
    }

    pub(crate) fn note(c: &Canvas, name: String, square: Rect) {
        if c.is_visible(square) {
            NOTED.with(|n| {
                if let Some(v) = n.borrow_mut().as_mut() {
                    v.push((name, c.to_device(square)));
                }
            });
        }
    }
}

/// Draws `glyph` centred in `area` (a square of its smaller side), as the original does.
pub fn draw(c: &mut Canvas, p: &Palette, glyph: Glyph, area: Rect, look: Look) {
    let side = area.w.min(area.h);
    if side < 1.0 {
        return;
    }
    let u = side / 24.0;
    let cen = area.center();
    let o = Point::new(cen.x - side * 0.5, cen.y - side * 0.5);
    #[cfg(feature = "layout-trace")]
    trace::note(c, format!("{glyph:?}"), Rect::new(o.x, o.y, side, side));
    let rest = p.text_soft();
    let hue = look.hue.unwrap_or(match (glyph, look.style.selected) {
        // red is for recording only, on or off
        (Glyph::Record, _) => p.danger,
        (_, true) => p.accent,
        (_, false) => rest,
    });
    let coloured = look.style.selected || look.hue.is_some() || glyph == Glyph::Record;
    let tone = |c: Color| material::flat_tone(c, look.style.enabled);
    let mut body = tone(if coloured {
        if glyph == Glyph::Record && !look.style.selected {
            hue
        } else {
            p.readable(hue)
        }
    } else {
        rest
    });
    // the second part of a form (the plus of "add", the arrow of "export") stands out a little
    let mut acc = tone(if coloured {
        hue
    } else {
        rest.interpolated_with(p.text, 0.7)
    });
    if let Some(m) = look.mono {
        body = tone(m);
        acc = body;
    }
    let recess = p.panel_sunken;
    let mut x = Ctx {
        c,
        o,
        u,
        body,
        acc,
        recess,
        depth: look.depth,
    };
    draw24(&mut x, glyph);
}

/// Whether `hover_pos` (window-space, as read from `StudioState::hover_pos`) lies inside `r`. Every "painter"
/// function that draws a button-like control (icon buttons, text buttons, tabs, track header controls, ...) uses
/// this one test, against the very same `Rect` it paints with, so a button's hover highlight can never show for a
/// pixel its click handler would not also accept, or the other way round. `enabled` gates it directly (rather than
/// leaving a disabled control's dimming to merely look less bright under a hover fill it should never have had):
/// a disabled control is never hovered, whatever the pointer sits on top of.
pub fn point_hovers(hover_pos: Option<(f32, f32)>, r: Rect, enabled: bool) -> bool {
    enabled && hover_pos.is_some_and(|(x, y)| r.contains(Point::new(x, y)))
}

/// State of an icon button.
#[derive(Clone, Copy, Debug, Default)]
pub struct IconButtonState {
    pub on: bool,
    pub enabled: bool,
    pub hover: bool,
    pub down: bool,
    /// Flat buttons show their plate only when on, hovered or pressed (the original's file-group buttons).
    pub flat: bool,
    /// Role hue of the button when on (a record button that is on glows red).
    pub on_hue: Option<Color>,
}

/// The original's icon button: raised surface (unless flat and idle) plus the glyph at `max(min(s, 14), 0.74 s)`.
pub fn draw_icon_button(c: &mut Canvas, p: &Palette, b: Rect, glyph: Glyph, st: IconButtonState) {
    let side = b.w.min(b.h);
    let depth = material::Depth::for_size(side);
    if !st.flat || st.on || st.hover || st.down {
        c.save();
        if !st.enabled {
            c.multiply_opacity(0.55);
        }
        material::draw_surface(
            c,
            p,
            b,
            Style {
                selected: st.on,
                enabled: st.enabled,
            },
            depth,
            material::Surface {
                hover: st.hover,
                pressed: st.down,
                flat: false,
                hue: st.on_hue,
                corner: None,
            },
        );
        c.restore();
    }
    let inner = b.inflate(-1.0);
    let s = inner.w.min(inner.h);
    let g = s.min(14.0).max(s * 0.74);
    let nudge = if st.down { 1.0 } else { 0.0 };
    let cen = inner.center();
    let area = Rect::new(cen.x - g * 0.5, cen.y - g * 0.5 + nudge, g, g);
    draw(
        c,
        p,
        glyph,
        area,
        Look {
            style: Style {
                selected: st.on,
                enabled: st.enabled,
            },
            hue: if st.on { st.on_hue } else { None },
            mono: None,
            depth: depth.glyph_depth,
        },
    );
}
