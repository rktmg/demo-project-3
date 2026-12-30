//! Vector paths (move/line/quadratic/cubic/close) and their flattening into device-space polylines.

use crate::geometry::{Point, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathCmd {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Close,
}

#[derive(Clone, Debug, Default)]
pub struct Path {
    cmds: Vec<PathCmd>,
}

/// Flattened path: device-space points plus `(start index, closed)` per contour. Reusable to avoid allocation.
#[derive(Clone, Debug, Default)]
pub struct Flattened {
    pub pts: Vec<(f32, f32)>,
    pub contours: Vec<(usize, bool)>,
}

impl Path {
    pub fn new() -> Self {
        Path { cmds: Vec::new() }
    }
    pub fn clear(&mut self) {
        self.cmds.clear();
    }
    pub fn commands(&self) -> &[PathCmd] {
        &self.cmds
    }
    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.cmds.push(PathCmd::Move(Point::new(x, y)));
        self
    }
    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.cmds.push(PathCmd::Line(Point::new(x, y)));
        self
    }
    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) -> &mut Self {
        self.cmds
            .push(PathCmd::Quad(Point::new(cx, cy), Point::new(x, y)));
        self
    }
    pub fn cubic_to(
        &mut self,
        c1x: f32,
        c1y: f32,
        c2x: f32,
        c2y: f32,
        x: f32,
        y: f32,
    ) -> &mut Self {
        self.cmds.push(PathCmd::Cubic(
            Point::new(c1x, c1y),
            Point::new(c2x, c2y),
            Point::new(x, y),
        ));
        self
    }
    pub fn close(&mut self) -> &mut Self {
        self.cmds.push(PathCmd::Close);
        self
    }
    pub fn add_rect(&mut self, r: Rect) -> &mut Self {
        self.move_to(r.x, r.y)
            .line_to(r.right(), r.y)
            .line_to(r.right(), r.bottom())
            .line_to(r.x, r.bottom())
            .close()
    }
    pub fn add_ellipse(&mut self, r: Rect) -> &mut Self {
        const K: f32 = 0.552_284_8;
        let c = r.center();
        let (rx, ry) = (r.w * 0.5, r.h * 0.5);
        self.move_to(c.x + rx, c.y)
            .cubic_to(
                c.x + rx,
                c.y + ry * K,
                c.x + rx * K,
                c.y + ry,
                c.x,
                c.y + ry,
            )
            .cubic_to(
                c.x - rx * K,
                c.y + ry,
                c.x - rx,
                c.y + ry * K,
                c.x - rx,
                c.y,
            )
            .cubic_to(
                c.x - rx,
                c.y - ry * K,
                c.x - rx * K,
                c.y - ry,
                c.x,
                c.y - ry,
            )
            .cubic_to(
                c.x + rx * K,
                c.y - ry,
                c.x + rx,
                c.y - ry * K,
                c.x + rx,
                c.y,
            )
            .close()
    }
    pub fn add_rounded_rect(&mut self, r: Rect, radius: f32) -> &mut Self {
        let k = radius.min(r.w * 0.5).min(r.h * 0.5).max(0.0);
        if k <= 0.0 {
            return self.add_rect(r);
        }
        let c = 0.552_284_8 * k;
        let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
        self.move_to(x0 + k, y0)
            .line_to(x1 - k, y0)
            .cubic_to(x1 - k + c, y0, x1, y0 + k - c, x1, y0 + k)
            .line_to(x1, y1 - k)
            .cubic_to(x1, y1 - k + c, x1 - k + c, y1, x1 - k, y1)
            .line_to(x0 + k, y1)
            .cubic_to(x0 + k - c, y1, x0, y1 - k + c, x0, y1 - k)
            .line_to(x0, y0 + k)
            .cubic_to(x0, y0 + k - c, x0 + k - c, y0, x0 + k, y0)
            .close()
    }

    /// Flatten into device space: `device = (p + (tx,ty)) * scale`.
    pub fn flatten(&self, tx: f32, ty: f32, scale: f32, out: &mut Flattened) {
        out.pts.clear();
        out.contours.clear();
        let map = |p: Point| ((p.x + tx) * scale, (p.y + ty) * scale);
        let mut cur = (0.0f32, 0.0f32);
        let mut start = (0.0f32, 0.0f32);
        let mut open = false;
        let finish = |out: &mut Flattened, closed: bool| {
            if let Some(last) = out.contours.last_mut() {
                last.1 = closed;
            }
        };
        for c in &self.cmds {
            match *c {
                PathCmd::Move(p) => {
                    if open {
                        finish(out, false);
                    }
                    cur = map(p);
                    start = cur;
                    out.contours.push((out.pts.len(), false));
                    out.pts.push(cur);
                    open = true;
                }
                PathCmd::Line(p) => {
                    if !open {
                        out.contours.push((out.pts.len(), false));
                        out.pts.push(cur);
                        open = true;
                    }
                    cur = map(p);
                    out.pts.push(cur);
                }
                PathCmd::Quad(c1, p) => {
                    if !open {
                        out.contours.push((out.pts.len(), false));
                        out.pts.push(cur);
                        open = true;
                    }
                    let (c1, p) = (map(c1), map(p));
                    let len = dist(cur, c1) + dist(c1, p);
                    let n = ((len.sqrt() * 1.2).ceil() as usize).clamp(3, 40);
                    for i in 1..=n {
                        let t = i as f32 / n as f32;
                        let u = 1.0 - t;
                        out.pts.push((
                            u * u * cur.0 + 2.0 * u * t * c1.0 + t * t * p.0,
                            u * u * cur.1 + 2.0 * u * t * c1.1 + t * t * p.1,
                        ));
                    }
                    cur = p;
                }
                PathCmd::Cubic(c1, c2, p) => {
                    if !open {
                        out.contours.push((out.pts.len(), false));
                        out.pts.push(cur);
                        open = true;
                    }
                    let (c1, c2, p) = (map(c1), map(c2), map(p));
                    let len = dist(cur, c1) + dist(c1, c2) + dist(c2, p);
                    let n = ((len.sqrt() * 1.4).ceil() as usize).clamp(4, 48);
                    for i in 1..=n {
                        let t = i as f32 / n as f32;
                        let u = 1.0 - t;
                        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                        out.pts.push((
                            a * cur.0 + b * c1.0 + c * c2.0 + d * p.0,
                            a * cur.1 + b * c1.1 + c * c2.1 + d * p.1,
                        ));
                    }
                    cur = p;
                }
                PathCmd::Close => {
                    if open {
                        finish(out, true);
                        cur = start;
                        open = false;
                    }
                }
            }
        }
    }
}

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}
