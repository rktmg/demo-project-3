//! The software rasteriser: a [`Canvas`] owns the frame buffer and draws in *logical* pixels that it maps to device
//! pixels with a uniform scale factor (HiDPI). Everything is anti-aliased; nothing allocates in steady state
//! (scratch buffers are kept and reused between frames).

use crate::font::{Font, Weight, UNITS_PER_EM};
use crate::geometry::{mul255, Color, IRect, Point, Rect};
use crate::path::{Flattened, Path};
use crate::pixmap::{over, Pixmap};

#[derive(Clone, Copy, Debug)]
struct State {
    tx: f32,
    ty: f32,
    clip: IRect,
    opacity: u32,
}

struct Layer {
    pix: Pixmap,
    ox: i32,
    oy: i32,
    saved: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HAlign {
    Left,
    Center,
    Right,
}

/// Drop-shadow description (all in logical px).
#[derive(Clone, Copy, Debug)]
pub struct Shadow {
    pub dx: f32,
    pub dy: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
}

pub struct Canvas {
    fb: Pixmap,
    scale: f32,
    state: State,
    saved: Vec<State>,
    layers: Vec<Layer>,
    pool: Vec<Pixmap>,
    // scratch (reused every frame)
    acc: Vec<f32>,
    mask: Vec<u8>,
    mask_box: IRect,
    flat: Flattened,
    /// When set, mask/path fills take their colour from this gradient (see `fill_path_linear`).
    grad: Option<LinearGradient>,
}

#[inline(always)]
fn scale_px(p: u32, f: u32) -> u32 {
    if f >= 255 {
        return p;
    }
    (mul255(p >> 24, f) << 24)
        | (mul255((p >> 16) & 255, f) << 16)
        | (mul255((p >> 8) & 255, f) << 8)
        | mul255(p & 255, f)
}

impl Canvas {
    /// `width`/`height` are device pixels; `scale` is device pixels per logical pixel.
    pub fn new(width: u32, height: u32, scale: f32) -> Self {
        let fb = Pixmap::new(width, height);
        let clip = fb.bounds();
        Canvas {
            fb,
            scale: scale.max(0.25),
            state: State {
                tx: 0.0,
                ty: 0.0,
                clip,
                opacity: 255,
            },
            saved: Vec::with_capacity(16),
            layers: Vec::with_capacity(4),
            pool: Vec::new(),
            acc: Vec::new(),
            mask: Vec::new(),
            mask_box: IRect::EMPTY,
            flat: Flattened::default(),
            grad: None,
        }
    }

    pub fn resize(&mut self, width: u32, height: u32, scale: f32) {
        self.fb.resize(width, height);
        self.scale = scale.max(0.25);
        self.reset_state(None);
    }
    pub fn scale(&self) -> f32 {
        self.scale
    }
    /// Temporarily changes the logical-to-device scale (for a fixed-design surface drawn smaller than the window).
    /// Restore the previous value with another call; the clip and translation of the current state are kept.
    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale.max(0.1);
    }
    pub fn device_size(&self) -> (u32, u32) {
        (self.fb.width(), self.fb.height())
    }
    pub fn logical_size(&self) -> (f32, f32) {
        (
            self.fb.width() as f32 / self.scale,
            self.fb.height() as f32 / self.scale,
        )
    }
    pub fn pixmap(&self) -> &Pixmap {
        &self.fb
    }
    pub fn pixels(&self) -> &[u32] {
        self.fb.pixels()
    }

    fn reset_state(&mut self, clip: Option<IRect>) {
        // Return any unbalanced layers to the pool.
        while let Some(l) = self.layers.pop() {
            self.pool.push(l.pix);
        }
        self.saved.clear();
        let full = self.fb.bounds();
        self.state = State {
            tx: 0.0,
            ty: 0.0,
            clip: clip.map_or(full, |c| c.intersect(&full)),
            opacity: 255,
        };
    }

    /// Start a frame. `dirty` (device px) restricts all drawing; `None` = whole frame.
    pub fn begin_frame(&mut self, dirty: Option<IRect>) {
        self.reset_state(dirty);
    }

    // ---- state -------------------------------------------------------------------------------------------------

    pub fn save(&mut self) {
        self.saved.push(self.state);
    }
    pub fn restore(&mut self) {
        if let Some(s) = self.saved.pop() {
            self.state = s;
        }
    }
    pub fn translate(&mut self, dx: f32, dy: f32) {
        self.state.tx += dx;
        self.state.ty += dy;
    }
    /// Intersect the clip with `r` (logical).
    pub fn clip_rect(&mut self, r: Rect) {
        let d = self.dev_rect_round(r);
        self.state.clip = self.state.clip.intersect(&d);
    }
    pub fn clip_is_empty(&self) -> bool {
        self.state.clip.is_empty()
    }
    /// The clip as a logical rectangle in the current (translated) coordinate system.
    pub fn clip_bounds(&self) -> Rect {
        let c = self.state.clip;
        Rect::new(
            c.x0 as f32 / self.scale - self.state.tx,
            c.y0 as f32 / self.scale - self.state.ty,
            c.width() as f32 / self.scale,
            c.height() as f32 / self.scale,
        )
    }
    /// `r` (logical) in device pixels, before the clip.
    pub fn to_device(&self, r: Rect) -> Rect {
        let r = r.translate(self.state.tx, self.state.ty);
        Rect::new(
            r.x * self.scale,
            r.y * self.scale,
            r.w * self.scale,
            r.h * self.scale,
        )
    }
    /// True if `r` (logical) could produce visible pixels.
    pub fn is_visible(&self, r: Rect) -> bool {
        let d = self.dev_rect_out(r);
        !d.intersect(&self.state.clip).is_empty()
    }
    pub fn multiply_opacity(&mut self, f: f32) {
        self.state.opacity = mul255(
            self.state.opacity,
            (f.clamp(0.0, 1.0) * 255.0).round() as u32,
        );
    }

    fn dev_rect_round(&self, r: Rect) -> IRect {
        let s = self.scale;
        IRect::new(
            ((r.x + self.state.tx) * s).round() as i32,
            ((r.y + self.state.ty) * s).round() as i32,
            ((r.right() + self.state.tx) * s).round() as i32,
            ((r.bottom() + self.state.ty) * s).round() as i32,
        )
    }
    fn dev_rect_out(&self, r: Rect) -> IRect {
        let s = self.scale;
        IRect::new(
            ((r.x + self.state.tx) * s).floor() as i32,
            ((r.y + self.state.ty) * s).floor() as i32,
            ((r.right() + self.state.tx) * s).ceil() as i32,
            ((r.bottom() + self.state.ty) * s).ceil() as i32,
        )
    }

    // ---- layers ------------------------------------------------------------------------------------------------

    /// Begin an off-screen group covering `r` (logical). Drawing goes to the group until [`Canvas::end_layer`], which
    /// composites it with the given group opacity.
    pub fn begin_layer(&mut self, r: Rect) {
        let b = self.dev_rect_out(r).intersect(&self.state.clip);
        let mut pix = self.pool.pop().unwrap_or_else(|| Pixmap::new(0, 0));
        pix.resize(b.width() as u32, b.height() as u32);
        let saved = self.state;
        self.layers.push(Layer {
            pix,
            ox: b.x0,
            oy: b.y0,
            saved,
        });
        self.state.clip = b;
        self.state.opacity = 255;
    }
    pub fn end_layer(&mut self, opacity: f32) {
        let Some(layer) = self.layers.pop() else {
            return;
        };
        self.state = layer.saved;
        let f = ((opacity.clamp(0.0, 1.0) * 255.0).round() as u32 * self.state.opacity + 127) / 255;
        let area = IRect::new(
            layer.ox,
            layer.oy,
            layer.ox + layer.pix.width() as i32,
            layer.oy + layer.pix.height() as i32,
        )
        .intersect(&self.state.clip);
        if !area.is_empty() {
            let (pix, ox, oy) = self.target_parts();
            let w = pix.width() as usize;
            let lw = layer.pix.width() as usize;
            let data = pix.pixels_mut();
            let src = layer.pix.pixels();
            for y in area.y0..area.y1 {
                let drow = (y - oy) as usize * w;
                let srow = (y - layer.oy) as usize * lw;
                for x in area.x0..area.x1 {
                    let s = scale_px(src[srow + (x - layer.ox) as usize], f);
                    let di = drow + (x - ox) as usize;
                    data[di] = over(data[di], s);
                }
            }
        }
        self.pool.push(layer.pix);
    }

    fn target_parts(&mut self) -> (&mut Pixmap, i32, i32) {
        match self.layers.last_mut() {
            Some(l) => (&mut l.pix, l.ox, l.oy),
            None => (&mut self.fb, 0, 0),
        }
    }

    // ---- core painting -----------------------------------------------------------------------------------------

    fn paint<R, C>(&mut self, bbox: IRect, mut row_color: R, mut cov: C)
    where
        R: FnMut(i32) -> Color,
        C: FnMut(i32, i32) -> u32,
    {
        let st = self.state;
        let area = bbox.intersect(&st.clip);
        if area.is_empty() {
            return;
        }
        let (pix, ox, oy) = self.target_parts();
        let w = pix.width() as usize;
        let data = pix.pixels_mut();
        for y in area.y0..area.y1 {
            let base = row_color(y).premul(st.opacity);
            if base >> 24 == 0 {
                continue;
            }
            let off = (y - oy) as usize * w;
            for x in area.x0..area.x1 {
                let c = cov(x, y);
                if c == 0 {
                    continue;
                }
                let idx = off + (x - ox) as usize;
                let src = if c >= 255 { base } else { scale_px(base, c) };
                data[idx] = over(data[idx], src);
            }
        }
    }

    fn fill_irect(&mut self, r: IRect, color: Color) {
        let st = self.state;
        let area = r.intersect(&st.clip);
        if area.is_empty() {
            return;
        }
        let base = color.premul(st.opacity);
        if base >> 24 == 0 {
            return;
        }
        let (pix, ox, oy) = self.target_parts();
        let w = pix.width() as usize;
        let data = pix.pixels_mut();
        for y in area.y0..area.y1 {
            let off = (y - oy) as usize * w;
            let row = &mut data[off + (area.x0 - ox) as usize..off + (area.x1 - ox) as usize];
            if base >> 24 == 255 {
                row.fill(base);
            } else {
                for p in row {
                    *p = over(*p, base);
                }
            }
        }
    }

    // ---- rectangles ---------------------------------------------------------------------------------------------

    /// Replace everything in the clip with `color` (ignores opacity).
    pub fn clear(&mut self, color: Color) {
        let clip = self.state.clip;
        let base = color.premul(255);
        let (pix, ox, oy) = self.target_parts();
        let w = pix.width() as usize;
        let data = pix.pixels_mut();
        for y in clip.y0..clip.y1 {
            let off = (y - oy) as usize * w;
            data[off + (clip.x0 - ox) as usize..off + (clip.x1 - ox) as usize].fill(base);
        }
    }

    /// Fill a rectangle, edges snapped to device pixels (crisp).
    pub fn fill_rect(&mut self, r: Rect, color: Color) {
        let d = self.dev_rect_round(r);
        self.fill_irect(d, color);
    }

    /// Fill a rectangle with exact fractional edge coverage.
    pub fn fill_rect_aa(&mut self, r: Rect, color: Color) {
        let s = self.scale;
        let (x0, y0) = ((r.x + self.state.tx) * s, (r.y + self.state.ty) * s);
        let (x1, y1) = (
            (r.right() + self.state.tx) * s,
            (r.bottom() + self.state.ty) * s,
        );
        let bb = IRect::new(
            x0.floor() as i32,
            y0.floor() as i32,
            x1.ceil() as i32,
            y1.ceil() as i32,
        );
        self.paint(
            bb,
            |_| color,
            |x, y| {
                let cx = ((x + 1) as f32).min(x1) - (x as f32).max(x0);
                let cy = ((y + 1) as f32).min(y1) - (y as f32).max(y0);
                (cx.max(0.0) * cy.max(0.0) * 255.0 + 0.5) as u32
            },
        );
    }

    /// Vertical gradient (top → bottom), pixel-snapped.
    pub fn fill_rect_gradient(&mut self, r: Rect, top: Color, bottom: Color) {
        let d = self.dev_rect_round(r);
        let h = d.height().max(1) as f32;
        self.paint(d, |y| top.lerp(bottom, (y - d.y0) as f32 / h), |_, _| 255);
    }

    fn rrect_dev(&self, r: Rect, radius: f32) -> (f32, f32, f32, f32, f32, IRect) {
        let d = self.dev_rect_round(r);
        let (x0, y0, x1, y1) = (d.x0 as f32, d.y0 as f32, d.x1 as f32, d.y1 as f32);
        let hx = (x1 - x0) * 0.5;
        let hy = (y1 - y0) * 0.5;
        let rad = (radius * self.scale).min(hx).min(hy).max(0.0);
        (
            x0 + hx,
            y0 + hy,
            hx,
            hy,
            rad,
            IRect::new(d.x0 - 1, d.y0 - 1, d.x1 + 1, d.y1 + 1),
        )
    }

    /// Fill a rounded rectangle (anti-aliased corners, snapped edges).
    pub fn fill_rounded_rect(&mut self, r: Rect, radius: f32, color: Color) {
        self.fill_rounded_rect_gradient(r, radius, color, color);
    }

    pub fn fill_rounded_rect_gradient(&mut self, r: Rect, radius: f32, top: Color, bottom: Color) {
        let (cx, cy, hx, hy, rad, bb) = self.rrect_dev(r, radius);
        if hx <= 0.0 || hy <= 0.0 {
            return;
        }
        let y_top = cy - hy;
        let h = (hy * 2.0).max(1.0);
        self.paint(
            bb,
            |y| {
                if top == bottom {
                    top
                } else {
                    top.lerp(bottom, (y as f32 + 0.5 - y_top) / h)
                }
            },
            |x, y| {
                let d = sd_rrect(x as f32 + 0.5 - cx, y as f32 + 0.5 - cy, hx, hy, rad);
                ((0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u32
            },
        );
    }

    /// Border drawn *inside* the rectangle.
    pub fn stroke_rounded_rect(&mut self, r: Rect, radius: f32, thickness: f32, color: Color) {
        let (cx, cy, hx, hy, rad, bb) = self.rrect_dev(r, radius);
        if hx <= 0.0 || hy <= 0.0 {
            return;
        }
        let t = (thickness * self.scale).max(1.0).round();
        self.paint(
            bb,
            |_| color,
            |x, y| {
                let d = sd_rrect(x as f32 + 0.5 - cx, y as f32 + 0.5 - cy, hx, hy, rad);
                let outer = (0.5 - d).clamp(0.0, 1.0);
                let inner = (0.5 - (d + t)).clamp(0.0, 1.0);
                ((outer - inner).max(0.0) * 255.0 + 0.5) as u32
            },
        );
    }

    /// Outline centred on the edge of `r` (half of it outside, half inside) at its exact, unsnapped position: what
    /// JUCE's `drawRoundedRectangle` draws. An integer `r` gives a thickness-1 line spread over two pixel rows /
    /// columns at half strength.
    pub fn stroke_rounded_rect_on_edge(
        &mut self,
        r: Rect,
        radius: f32,
        thickness: f32,
        color: Color,
    ) {
        let s = self.scale;
        let (x0, y0) = ((r.x + self.state.tx) * s, (r.y + self.state.ty) * s);
        let (hx, hy) = (r.w * s * 0.5, r.h * s * 0.5);
        if hx <= 0.0 || hy <= 0.0 {
            return;
        }
        let (cx, cy) = (x0 + hx, y0 + hy);
        let (rad, half) = ((radius * s).min(hx).min(hy).max(0.0), thickness * s * 0.5);
        let bb = IRect::new(
            (x0 - half).floor() as i32 - 1,
            (y0 - half).floor() as i32 - 1,
            (x0 + 2.0 * hx + half).ceil() as i32 + 1,
            (y0 + 2.0 * hy + half).ceil() as i32 + 1,
        );
        self.paint(
            bb,
            |_| color,
            |x, y| {
                let d = sd_rrect(x as f32 + 0.5 - cx, y as f32 + 0.5 - cy, hx, hy, rad);
                let outer = (0.5 - (d - half)).clamp(0.0, 1.0);
                let inner = (0.5 - (d + half)).clamp(0.0, 1.0);
                ((outer - inner).max(0.0) * 255.0 + 0.5) as u32
            },
        );
    }

    /// Soft drop shadow of a rounded rectangle (draw it *before* the shape).
    pub fn draw_shadow(&mut self, r: Rect, radius: f32, sh: Shadow) {
        let rr = Rect::new(
            r.x + sh.dx - sh.spread,
            r.y + sh.dy - sh.spread,
            r.w + 2.0 * sh.spread,
            r.h + 2.0 * sh.spread,
        );
        let (cx, cy, hx, hy, rad, _) = self.rrect_dev(rr, radius + sh.spread);
        if hx <= 0.0 || hy <= 0.0 {
            return;
        }
        let blur = (sh.blur * self.scale).max(1.0);
        let pad = blur.ceil() as i32 + 2;
        let bb = IRect::new(
            (cx - hx) as i32 - pad,
            (cy - hy) as i32 - pad,
            (cx + hx) as i32 + pad,
            (cy + hy) as i32 + pad,
        );
        let color = sh.color;
        self.paint_convex(
            bb,
            |_, _| color,
            |x, y| {
                let d = sd_rrect(x as f32 + 0.5 - cx, y as f32 + 0.5 - cy, hx, hy, rad);
                let t = ((d + blur * 0.5) / blur).clamp(0.0, 1.0);
                let s = t * t * (3.0 - 2.0 * t);
                ((1.0 - s) * 255.0 + 0.5) as u32
            },
        );
    }

    /// 1-device-pixel bevel inside `r`: `light` on top/left, `dark` on bottom/right.
    pub fn draw_bevel(&mut self, r: Rect, light: Color, dark: Color) {
        let d = self.dev_rect_round(r);
        let t = (self.scale.round() as i32).max(1);
        self.fill_irect(IRect::new(d.x0, d.y0, d.x1, d.y0 + t), light);
        self.fill_irect(IRect::new(d.x0, d.y0 + t, d.x0 + t, d.y1), light);
        self.fill_irect(IRect::new(d.x0, d.y1 - t, d.x1, d.y1), dark);
        self.fill_irect(IRect::new(d.x1 - t, d.y0 + t, d.x1, d.y1 - t), dark);
    }

    /// A 1-logical-pixel horizontal line (snapped).
    pub fn hline(&mut self, x0: f32, x1: f32, y: f32, color: Color) {
        let t = 1.0 / self.scale;
        self.fill_rect(Rect::new(x0, y, x1 - x0, t.max(1.0 / self.scale)), color);
    }
    pub fn vline(&mut self, x: f32, y0: f32, y1: f32, color: Color) {
        let t = 1.0 / self.scale;
        self.fill_rect(Rect::new(x, y0, t, y1 - y0), color);
    }

    // ---- circles ------------------------------------------------------------------------------------------------

    pub fn fill_circle(&mut self, c: Point, radius: f32, color: Color) {
        let s = self.scale;
        let (cx, cy, r) = (
            (c.x + self.state.tx) * s,
            (c.y + self.state.ty) * s,
            radius * s,
        );
        let bb = IRect::new(
            (cx - r) as i32 - 1,
            (cy - r) as i32 - 1,
            (cx + r) as i32 + 2,
            (cy + r) as i32 + 2,
        );
        self.paint(
            bb,
            |_| color,
            |x, y| {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                (((r + 0.5) - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0) * 255.0 + 0.5) as u32
            },
        );
    }
    pub fn stroke_circle(&mut self, c: Point, radius: f32, thickness: f32, color: Color) {
        let s = self.scale;
        let (cx, cy, r) = (
            (c.x + self.state.tx) * s,
            (c.y + self.state.ty) * s,
            radius * s,
        );
        let t = (thickness * s).max(1.0);
        let bb = IRect::new(
            (cx - r) as i32 - 2,
            (cy - r) as i32 - 2,
            (cx + r) as i32 + 3,
            (cy + r) as i32 + 3,
        );
        self.paint(
            bb,
            |_| color,
            |x, y| {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let d = (dx * dx + dy * dy).sqrt() - r; // distance to the outer edge, inside is negative
                let outer = (0.5 - d).clamp(0.0, 1.0);
                let inner = (0.5 - (d + t)).clamp(0.0, 1.0);
                ((outer - inner).max(0.0) * 255.0 + 0.5) as u32
            },
        );
    }

    // ---- strokes (mask based: overlapping segments never double-blend) ----------------------------------------

    fn begin_mask(&mut self, bbox: IRect) -> bool {
        let b = bbox.intersect(&self.state.clip);
        if b.is_empty() {
            return false;
        }
        self.mask_box = b;
        let n = b.width() as usize * b.height() as usize;
        self.mask.clear();
        self.mask.resize(n, 0);
        true
    }

    /// Add a round-capped segment (device coordinates) to the current mask.
    fn mask_segment(&mut self, p0: (f32, f32), p1: (f32, f32), hw: f32) {
        let mb = self.mask_box;
        let seg = IRect::new(
            (p0.0.min(p1.0) - hw - 1.0).floor() as i32,
            (p0.1.min(p1.1) - hw - 1.0).floor() as i32,
            (p0.0.max(p1.0) + hw + 1.0).ceil() as i32,
            (p0.1.max(p1.1) + hw + 1.0).ceil() as i32,
        )
        .intersect(&mb);
        if seg.is_empty() {
            return;
        }
        let (dx, dy) = (p1.0 - p0.0, p1.1 - p0.1);
        let len2 = dx * dx + dy * dy;
        let mw = mb.width() as usize;
        for y in seg.y0..seg.y1 {
            let row = (y - mb.y0) as usize * mw;
            let py = y as f32 + 0.5;
            for x in seg.x0..seg.x1 {
                let px = x as f32 + 0.5;
                let t = if len2 > 1e-6 {
                    (((px - p0.0) * dx + (py - p0.1) * dy) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let qx = p0.0 + dx * t - px;
                let qy = p0.1 + dy * t - py;
                let d = (qx * qx + qy * qy).sqrt();
                let c = ((hw + 0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                let m = &mut self.mask[row + (x - mb.x0) as usize];
                if c > *m {
                    *m = c;
                }
            }
        }
    }

    fn end_mask(&mut self, color: Color) {
        let mask = std::mem::take(&mut self.mask);
        let mb = self.mask_box;
        let mw = mb.width() as usize;
        self.paint_cov(mb, color, |x, y| {
            mask[(y - mb.y0) as usize * mw + (x - mb.x0) as usize] as u32
        });
        self.mask = mask;
    }

    /// Round-capped line from `a` to `b`.
    pub fn draw_line(&mut self, a: Point, b: Point, width: f32, color: Color) {
        let s = self.scale;
        let p0 = ((a.x + self.state.tx) * s, (a.y + self.state.ty) * s);
        let p1 = ((b.x + self.state.tx) * s, (b.y + self.state.ty) * s);
        let hw = (width * s * 0.5).max(0.5);
        let bb = IRect::new(
            (p0.0.min(p1.0) - hw - 1.0).floor() as i32,
            (p0.1.min(p1.1) - hw - 1.0).floor() as i32,
            (p0.0.max(p1.0) + hw + 1.0).ceil() as i32,
            (p0.1.max(p1.1) + hw + 1.0).ceil() as i32,
        );
        if self.begin_mask(bb) {
            self.mask_segment(p0, p1, hw);
            self.end_mask(color);
        }
    }

    /// Circular arc (angles in radians, 0 = +x, clockwise on screen).
    pub fn stroke_arc(
        &mut self,
        c: Point,
        radius: f32,
        a0: f32,
        a1: f32,
        width: f32,
        color: Color,
    ) {
        let s = self.scale;
        let (cx, cy, r) = (
            (c.x + self.state.tx) * s,
            (c.y + self.state.ty) * s,
            radius * s,
        );
        let hw = (width * s * 0.5).max(0.5);
        let bb = IRect::new(
            (cx - r - hw - 1.0) as i32,
            (cy - r - hw - 1.0) as i32,
            (cx + r + hw + 2.0) as i32,
            (cy + r + hw + 2.0) as i32,
        );
        if !self.begin_mask(bb) {
            return;
        }
        let n = (((a1 - a0).abs() * r / 2.5).ceil() as usize).clamp(2, 200);
        let mut prev = (cx + r * a0.cos(), cy + r * a0.sin());
        for i in 1..=n {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            let p = (cx + r * a.cos(), cy + r * a.sin());
            self.mask_segment(prev, p, hw);
            prev = p;
        }
        self.end_mask(color);
    }

    // ---- paths --------------------------------------------------------------------------------------------------

    fn fill_flat(&mut self, color: Color) {
        let flat = std::mem::take(&mut self.flat);
        if flat.pts.len() >= 3 {
            let (mut minx, mut miny, mut maxx, mut maxy) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for p in &flat.pts {
                minx = minx.min(p.0);
                miny = miny.min(p.1);
                maxx = maxx.max(p.0);
                maxy = maxy.max(p.1);
            }
            let bb = IRect::new(
                minx.floor() as i32,
                miny.floor() as i32,
                maxx.ceil() as i32 + 1,
                maxy.ceil() as i32 + 1,
            )
            .intersect(&self.state.clip);
            if !bb.is_empty() {
                let w = bb.width() as usize;
                let h = bb.height() as usize;
                let stride = w + 2;
                self.acc.clear();
                self.acc.resize(stride * h, 0.0);
                for (ci, &(start, _)) in flat.contours.iter().enumerate() {
                    let end = flat.contours.get(ci + 1).map_or(flat.pts.len(), |c| c.0);
                    let pts = &flat.pts[start..end];
                    if pts.len() < 2 {
                        continue;
                    }
                    for i in 0..pts.len() {
                        let a = pts[i];
                        let b = pts[(i + 1) % pts.len()]; // fills are implicitly closed
                        let a = (a.0 - bb.x0 as f32, a.1 - bb.y0 as f32);
                        let b = (b.0 - bb.x0 as f32, b.1 - bb.y0 as f32);
                        accumulate_line(&mut self.acc, stride, w, h, a, b);
                    }
                }
                let acc = std::mem::take(&mut self.acc);
                // Resolve row by row (running sum).
                let mut running = 0.0f32;
                let mut cur_row = usize::MAX;
                self.paint_cov(bb, color, |x, y| {
                    let ry = (y - bb.y0) as usize;
                    let rx = (x - bb.x0) as usize;
                    if ry != cur_row || rx == 0 {
                        cur_row = ry;
                        running = 0.0;
                    }
                    // paint() visits the clipped area, which equals bb, so rx increments by one per call.
                    running += acc[ry * stride + rx];
                    (running.abs().min(1.0) * 255.0 + 0.5) as u32
                });
                self.acc = acc;
            }
        }
        self.flat = flat;
    }

    /// Fill a path (non-zero approximation for overlapping contours; implicit close).
    pub fn fill_path(&mut self, p: &Path, color: Color) {
        let mut flat = std::mem::take(&mut self.flat);
        p.flatten(self.state.tx, self.state.ty, self.scale, &mut flat);
        self.flat = flat;
        self.fill_flat(color);
    }

    /// Fill a polygon given in logical coordinates (no heap allocation).
    pub fn fill_polygon(&mut self, pts: &[(f32, f32)], color: Color) {
        self.flat.pts.clear();
        self.flat.contours.clear();
        self.flat.contours.push((0, true));
        let (tx, ty, s) = (self.state.tx, self.state.ty, self.scale);
        for &(x, y) in pts {
            self.flat.pts.push(((x + tx) * s, (y + ty) * s));
        }
        self.fill_flat(color);
    }

    /// Stroke a path with round joins and caps.
    pub fn stroke_path(&mut self, p: &Path, width: f32, color: Color) {
        let mut flat = std::mem::take(&mut self.flat);
        p.flatten(self.state.tx, self.state.ty, self.scale, &mut flat);
        let hw = (width * self.scale * 0.5).max(0.5);
        let (mut minx, mut miny, mut maxx, mut maxy) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for q in &flat.pts {
            minx = minx.min(q.0);
            miny = miny.min(q.1);
            maxx = maxx.max(q.0);
            maxy = maxy.max(q.1);
        }
        if !flat.pts.is_empty() {
            let bb = IRect::new(
                (minx - hw - 1.0).floor() as i32,
                (miny - hw - 1.0).floor() as i32,
                (maxx + hw + 2.0).ceil() as i32,
                (maxy + hw + 2.0).ceil() as i32,
            );
            if self.begin_mask(bb) {
                for (ci, &(start, closed)) in flat.contours.iter().enumerate() {
                    let end = flat.contours.get(ci + 1).map_or(flat.pts.len(), |c| c.0);
                    let pts = &flat.pts[start..end];
                    for i in 0..pts.len().saturating_sub(1) {
                        self.mask_segment(pts[i], pts[i + 1], hw);
                    }
                    if closed && pts.len() > 2 {
                        self.mask_segment(pts[pts.len() - 1], pts[0], hw);
                    }
                    if pts.len() == 1 {
                        self.mask_segment(pts[0], pts[0], hw);
                    }
                }
                self.end_mask(color);
            }
        }
        self.flat = flat;
    }

    // ---- text ---------------------------------------------------------------------------------------------------

    /// Draw `text` with the *top of its line box* at `(x, y)`. Returns the ink width in logical px.
    pub fn draw_text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        weight: Weight,
        color: Color,
    ) -> f32 {
        let font = Font::global();
        let s = self.scale;
        let k = size * s / UNITS_PER_EM;
        let ox = ((x + self.state.tx) * s).round();
        let by = ((y + self.state.ty + font.baseline(size)) * s).round();
        let hw = (weight.stroke() * size * s * 0.5).max(0.45);
        let mut pen = 0.0f32;
        for ch in text.chars() {
            let g = font.glyph(ch);
            if !g.strokes.is_empty() {
                let gx0 = ox + pen * k;
                let bb = IRect::new(
                    (gx0 - hw - 1.0).floor() as i32,
                    (by - 10.8 * k - hw - 1.0).floor() as i32,
                    (gx0 + (g.advance + 1.0) * k + hw + 1.0).ceil() as i32,
                    (by + 3.2 * k + hw + 1.0).ceil() as i32,
                );
                if self.begin_mask(bb) {
                    for st in &g.strokes {
                        if st.len() == 1 {
                            let p = (gx0 + st[0].0 * k, by - st[0].1 * k);
                            self.mask_segment(p, p, hw);
                        }
                        for w in st.windows(2) {
                            self.mask_segment(
                                (gx0 + w[0].0 * k, by - w[0].1 * k),
                                (gx0 + w[1].0 * k, by - w[1].1 * k),
                                hw,
                            );
                        }
                    }
                    self.end_mask(color);
                }
            }
            pen += g.advance;
        }
        font.measure(text, size)
    }

    /// Draw text inside `r`, vertically centred and horizontally aligned; over-long text is cut and ends with "..".
    pub fn draw_text_in(
        &mut self,
        r: Rect,
        text: &str,
        size: f32,
        weight: Weight,
        color: Color,
        align: HAlign,
    ) {
        if text.is_empty() || r.w <= 0.0 {
            return;
        }
        let font = Font::global();
        let lh = font.line_height(size);
        let y = r.y + (r.h - lh) * 0.5;
        let full = font.measure(text, size);
        if full <= r.w {
            let x = match align {
                HAlign::Left => r.x,
                HAlign::Center => r.x + (r.w - full) * 0.5,
                HAlign::Right => r.right() - full,
            };
            self.draw_text(text, x, y, size, weight, color);
        } else {
            let dots = font.measure("..", size) + size * 0.1;
            let mut end = 0usize;
            for (i, c) in text.char_indices() {
                if font.measure(&text[..i + c.len_utf8()], size) + dots > r.w {
                    break;
                }
                end = i + c.len_utf8();
            }
            let w = self.draw_text(&text[..end], r.x, y, size, weight, color);
            self.draw_text("..", r.x + w + size * 0.25, y, size, weight, color);
        }
    }
}

/// `over` with one premultiplied colour on a run of pixels: two channels at a time, the same rounding as `mul255`.
fn over_run(run: &mut [u32], src: u32) {
    const LOW: u32 = 0x00ff_00ff;
    let inv = 255 - (src >> 24);
    let scale = |v: u32| {
        let t = v * inv + 0x0080_0080;
        ((t + ((t >> 8) & LOW)) >> 8) & LOW
    };
    for p in run {
        *p = (scale(*p & LOW) | scale((*p >> 8) & LOW) << 8) + src;
    }
}

/// Signed distance (device px) from the point `(px,py)` (relative to the centre) to a rounded box.
#[inline(always)]
fn sd_rrect(px: f32, py: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = px.abs() - (hx - r);
    let qy = py.abs() - (hy - r);
    if qx <= 0.0 || qy <= 0.0 {
        qx.max(qy) - r
    } else {
        (qx * qx + qy * qy).sqrt() - r
    }
}

/// Signed-area accumulation of one edge (exact horizontal and vertical coverage; after a running sum per row the value
/// is the pixel coverage). `w`/`h` are the buffer size, `stride = w + 2`.
fn accumulate_line(
    a: &mut [f32],
    stride: usize,
    w: usize,
    h: usize,
    p0: (f32, f32),
    p1: (f32, f32),
) {
    if p0.1 == p1.1 {
        return;
    }
    let (dir, p0, p1) = if p0.1 < p1.1 {
        (1.0f32, p0, p1)
    } else {
        (-1.0f32, p1, p0)
    };
    let dxdy = (p1.0 - p0.0) / (p1.1 - p0.1);
    let mut x = p0.0;
    let ystart = p0.1.max(0.0);
    if p0.1 < 0.0 {
        x -= p0.1 * dxdy;
    }
    let yend = p1.1.min(h as f32);
    if yend <= ystart {
        return;
    }
    let wf = w as f32;
    for y in ystart as usize..(yend.ceil() as usize).min(h) {
        let row = y * stride;
        let dy = ((y + 1) as f32).min(yend) - (y as f32).max(ystart);
        let xnext = x + dxdy * dy;
        let d = dy * dir;
        let (lo, hi) = if x < xnext { (x, xnext) } else { (xnext, x) };
        let (lo, hi) = (lo.clamp(0.0, wf), hi.clamp(0.0, wf));
        let lo_floor = lo.floor();
        let lo_i = lo_floor as usize;
        let hi_ceil = hi.ceil();
        let hi_i = hi_ceil as usize;
        if hi_i <= lo_i + 1 {
            let xmf = 0.5 * (lo + hi) - lo_floor;
            a[row + lo_i] += d - d * xmf;
            a[row + lo_i + 1] += d * xmf;
        } else {
            let s = 1.0 / (hi - lo);
            let lo_f = lo - lo_floor;
            let a0 = 0.5 * s * (1.0 - lo_f) * (1.0 - lo_f);
            let hi_f = hi - hi_ceil + 1.0;
            let am = 0.5 * s * hi_f * hi_f;
            a[row + lo_i] += d * a0;
            if hi_i == lo_i + 2 {
                a[row + lo_i + 1] += d * (1.0 - a0 - am);
            } else {
                let a1 = s * (1.5 - lo_f);
                a[row + lo_i + 1] += d * (a1 - a0);
                for xi in lo_i + 2..hi_i - 1 {
                    a[row + xi] += d * s;
                }
                let a2 = a1 + (hi_i - lo_i - 3) as f32 * s;
                a[row + hi_i - 1] += d * (1.0 - a2 - am);
            }
            a[row + hi_i] += d * am;
        }
        x = xnext;
    }
}

// ---- arbitrary-direction gradients (CP07) ----------------------------------------------------------------------------
//
// The original look is built from diagonal gradients (top-left → bottom-right) on plates, discs, rims and glyphs.
// Gradient end points are given in logical coordinates (same space as the shape) and the colour is evaluated per pixel.
// Colours are interpolated channel-wise in straight (non-premultiplied) sRGB, like the vertical gradient.

/// A linear gradient between two logical points.
#[derive(Clone, Copy, Debug)]
pub struct LinearGradient {
    pub a: Point,
    pub ca: Color,
    pub b: Point,
    pub cb: Color,
}

impl LinearGradient {
    pub fn new(a: Point, ca: Color, b: Point, cb: Color) -> Self {
        LinearGradient { a, ca, b, cb }
    }
    /// Corner-to-corner gradient of `r`: top-left → bottom-right.
    pub fn diagonal(r: Rect, from: Color, to: Color) -> Self {
        LinearGradient::new(
            Point::new(r.x, r.y),
            from,
            Point::new(r.right(), r.bottom()),
            to,
        )
    }
}

impl Canvas {
    fn grad_dev(&self, g: &LinearGradient) -> impl Fn(i32, i32) -> Color {
        let s = self.scale;
        let (ax, ay) = ((g.a.x + self.state.tx) * s, (g.a.y + self.state.ty) * s);
        let (bx, by) = ((g.b.x + self.state.tx) * s, (g.b.y + self.state.ty) * s);
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        let (ca, cb) = (g.ca, g.cb);
        move |x: i32, y: i32| {
            let t =
                (((x as f32 + 0.5 - ax) * dx + (y as f32 + 0.5 - ay) * dy) / len2).clamp(0.0, 1.0);
            ca.lerp(cb, t)
        }
    }

    fn paint_px<R, C>(&mut self, bbox: IRect, mut color_at: R, mut cov: C)
    where
        R: FnMut(i32, i32) -> Color,
        C: FnMut(i32, i32) -> u32,
    {
        let st = self.state;
        let area = bbox.intersect(&st.clip);
        if area.is_empty() {
            return;
        }
        let (pix, ox, oy) = self.target_parts();
        let w = pix.width() as usize;
        let data = pix.pixels_mut();
        for y in area.y0..area.y1 {
            let off = (y - oy) as usize * w;
            for x in area.x0..area.x1 {
                let c = cov(x, y);
                if c == 0 {
                    continue;
                }
                let base = color_at(x, y).premul(st.opacity);
                if base >> 24 == 0 {
                    continue;
                }
                let idx = off + (x - ox) as usize;
                let src = if c >= 255 { base } else { scale_px(base, c) };
                data[idx] = over(data[idx], src);
            }
        }
    }

    /// `paint_px` for large plain areas, with the same result to the bit. The shape is convex, so in a row its coverage rises
    /// from the left, is full and falls to the right: only the two ends are asked for pixel by pixel. `color_at` changes
    /// each channel in one direction along a row (a linear gradient): where two points have the same colour, all points
    /// between them have it.
    fn paint_convex<R, C>(&mut self, bbox: IRect, color_at: R, cov: C)
    where
        R: Fn(i32, i32) -> Color,
        C: Fn(i32, i32) -> u32,
    {
        let st = self.state;
        let area = bbox.intersect(&st.clip);
        if area.is_empty() {
            return;
        }
        let (pix, ox, oy) = self.target_parts();
        let w = pix.width() as usize;
        let data = pix.pixels_mut();
        for y in area.y0..area.y1 {
            let off = (y - oy) as usize * w;
            let row = &mut data[off + (area.x0 - ox) as usize..off + (area.x1 - ox) as usize];
            let mut edge = |x: i32, c: u32| {
                let base = color_at(x, y).premul(st.opacity);
                if c > 0 && base >> 24 > 0 {
                    let p = &mut row[(x - area.x0) as usize];
                    *p = over(*p, if c >= 255 { base } else { scale_px(base, c) });
                }
            };
            let (mut x0, mut x1) = (area.x0, area.x1);
            while x0 < x1 {
                let c = cov(x0, y);
                if c >= 255 {
                    break;
                }
                edge(x0, c);
                x0 += 1;
            }
            while x1 > x0 {
                let c = cov(x1 - 1, y);
                if c >= 255 {
                    break;
                }
                edge(x1 - 1, c);
                x1 -= 1;
            }
            // [x0, x1) is covered in full; the runs of a row are about as long as the one before
            let (mut x, mut step) = (x0, 8);
            while x < x1 {
                let color = color_at(x, y);
                let mut end = x + 1;
                while end < x1 {
                    let probe = (end + step - 1).min(x1 - 1);
                    if color_at(probe, y) == color {
                        end = probe + 1;
                        step = (step * 2).min(256);
                    } else {
                        // the change is before `probe`
                        let (mut same, mut other) = (end - 1, probe);
                        while other - same > 1 {
                            let mid = (same + other) / 2;
                            if color_at(mid, y) == color {
                                same = mid;
                            } else {
                                other = mid;
                            }
                        }
                        end = other;
                        break;
                    }
                }
                step = ((end - x) * 3 / 4).clamp(2, 256);
                let base = color.premul(st.opacity);
                let run = &mut row[(x - area.x0) as usize..(end - area.x0) as usize];
                if base >> 24 == 255 {
                    run.fill(base);
                } else if base >> 24 > 0 {
                    over_run(run, base);
                }
                x = end;
            }
        }
    }

    /// Rounded rectangle filled with a gradient in any direction.
    pub fn fill_rounded_rect_linear(&mut self, r: Rect, radius: f32, g: LinearGradient) {
        let (cx, cy, hx, hy, rad, bb) = self.rrect_dev(r, radius);
        if hx <= 0.0 || hy <= 0.0 {
            return;
        }
        let col = self.grad_dev(&g);
        self.paint_convex(bb, col, |x, y| {
            let d = sd_rrect(x as f32 + 0.5 - cx, y as f32 + 0.5 - cy, hx, hy, rad);
            ((0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u32
        });
    }

    /// Border drawn inside the rectangle with a gradient colour (the lit rim of a plate).
    pub fn stroke_rounded_rect_linear(
        &mut self,
        r: Rect,
        radius: f32,
        thickness: f32,
        g: LinearGradient,
    ) {
        let (cx, cy, hx, hy, rad, bb) = self.rrect_dev(r, radius);
        if hx <= 0.0 || hy <= 0.0 {
            return;
        }
        let t = (thickness * self.scale).max(1.0).round();
        let col = self.grad_dev(&g);
        self.paint_px(bb, col, |x, y| {
            let d = sd_rrect(x as f32 + 0.5 - cx, y as f32 + 0.5 - cy, hx, hy, rad);
            let outer = (0.5 - d).clamp(0.0, 1.0);
            let inner = (0.5 - (d + t)).clamp(0.0, 1.0);
            ((outer - inner).max(0.0) * 255.0 + 0.5) as u32
        });
    }

    /// Disc filled with a gradient in any direction (knob caps, lamps).
    pub fn fill_circle_linear(&mut self, c: Point, radius: f32, g: LinearGradient) {
        let s = self.scale;
        let (cx, cy, r) = (
            (c.x + self.state.tx) * s,
            (c.y + self.state.ty) * s,
            radius * s,
        );
        let bb = IRect::new(
            (cx - r) as i32 - 1,
            (cy - r) as i32 - 1,
            (cx + r) as i32 + 2,
            (cy + r) as i32 + 2,
        );
        let col = self.grad_dev(&g);
        self.paint_px(bb, col, |x, y| {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            (((r + 0.5) - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0) * 255.0 + 0.5) as u32
        });
    }

    /// Ring (circle outline, drawn inside `radius`) with a gradient colour.
    pub fn stroke_circle_linear(
        &mut self,
        c: Point,
        radius: f32,
        thickness: f32,
        g: LinearGradient,
    ) {
        let s = self.scale;
        let (cx, cy, r) = (
            (c.x + self.state.tx) * s,
            (c.y + self.state.ty) * s,
            radius * s,
        );
        let t = (thickness * s).max(1.0);
        let bb = IRect::new(
            (cx - r) as i32 - 1,
            (cy - r) as i32 - 1,
            (cx + r) as i32 + 2,
            (cy + r) as i32 + 2,
        );
        let col = self.grad_dev(&g);
        self.paint_px(bb, col, |x, y| {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let d = (dx * dx + dy * dy).sqrt();
            let outer = ((r + 0.5) - d).clamp(0.0, 1.0);
            let inner = ((r - t + 0.5) - d).clamp(0.0, 1.0);
            ((outer - inner).max(0.0) * 255.0 + 0.5) as u32
        });
    }
}

impl Canvas {
    /// Paint with coverage `cov`, colouring from the active gradient when one is set, else with `color`.
    fn paint_cov<C: FnMut(i32, i32) -> u32>(&mut self, bb: IRect, color: Color, cov: C) {
        match self.grad {
            Some(g) => {
                let col = self.grad_dev(&g);
                self.paint_px(bb, col, cov);
            }
            None => self.paint(bb, |_| color, cov),
        }
    }

    /// Fill a path with a gradient in any direction.
    pub fn fill_path_linear(&mut self, p: &Path, g: LinearGradient) {
        self.grad = Some(g);
        self.fill_path(p, g.ca);
        self.grad = None;
    }

    /// Stroke a path (round joins/caps) with a gradient colour.
    pub fn stroke_path_linear(&mut self, p: &Path, width: f32, g: LinearGradient) {
        self.grad = Some(g);
        self.stroke_path(p, width, g.ca);
        self.grad = None;
    }
}

impl Path {
    /// Bounding box of all control points (logical coordinates); empty path gives a zero rectangle.
    pub fn bounds(&self) -> Rect {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let mut add = |p: &Point| {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
        };
        for c in self.commands() {
            match c {
                crate::path::PathCmd::Move(a) | crate::path::PathCmd::Line(a) => add(a),
                crate::path::PathCmd::Quad(a, b) => {
                    add(a);
                    add(b)
                }
                crate::path::PathCmd::Cubic(a, b, c) => {
                    add(a);
                    add(b);
                    add(c)
                }
                crate::path::PathCmd::Close => {}
            }
        }
        if x0 > x1 {
            Rect::new(0.0, 0.0, 0.0, 0.0)
        } else {
            Rect::new(x0, y0, x1 - x0, y1 - y0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u32);
    impl Rng {
        fn next(&mut self, n: u32) -> u32 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (self.0 >> 8) % n
        }
        fn f(&mut self, lo: f32, hi: f32) -> f32 {
            lo + (hi - lo) * self.next(10_000) as f32 / 10_000.0
        }
        fn color(&mut self) -> Color {
            let v = [0; 4].map(|_: u8| self.next(256) as u8);
            Color {
                r: v[0],
                g: v[1],
                b: v[2],
                a: if self.next(3) == 0 { 255 } else { v[3] },
            }
        }
    }

    fn canvas(seed: u32) -> Canvas {
        let mut c = Canvas::new(211, 97, [1.0, 1.25, 2.0][seed as usize % 3]);
        c.begin_frame(None);
        let from = Point::new(0.0, 0.0);
        let r = Rect::new(0.0, 0.0, 211.0, 97.0);
        let g = LinearGradient::new(from, Color::rgb(9, 200, 40), Point::new(150.0, 60.0), {
            Color::rgb(240, 7, 128)
        });
        let col = c.grad_dev(&g);
        let bb = c.dev_rect_out(r);
        c.paint_px(bb, col, |_, _| 255);
        c
    }

    #[test]
    fn the_run_painter_gives_the_same_pixels_as_the_pixel_painter() {
        let mut rng = Rng(7);
        for seed in 0..400 {
            let (mut fast, mut slow) = (canvas(seed), canvas(seed));
            let r = Rect::new(
                rng.f(-20.0, 90.0),
                rng.f(-20.0, 50.0),
                rng.f(0.3, 180.0),
                rng.f(0.3, 90.0),
            );
            let radius = rng.f(0.0, 40.0);
            let g = LinearGradient::new(
                Point::new(rng.f(-50.0, 200.0), rng.f(-50.0, 100.0)),
                rng.color(),
                Point::new(rng.f(-50.0, 200.0), rng.f(-50.0, 100.0)),
                rng.color(),
            );
            let opacity = if seed % 4 == 0 { 0.4 } else { 1.0 };
            let clip = Rect::new(rng.f(0.0, 40.0), rng.f(0.0, 20.0), 120.0, 60.0);
            for c in [&mut fast, &mut slow] {
                c.multiply_opacity(opacity);
                if seed % 5 == 0 {
                    c.clip_rect(clip);
                }
            }
            fast.fill_rounded_rect_linear(r, radius, g);
            let (cx, cy, hx, hy, rad, bb) = slow.rrect_dev(r, radius);
            let col = slow.grad_dev(&g);
            slow.paint_px(bb, col, |x, y| {
                let d = sd_rrect(x as f32 + 0.5 - cx, y as f32 + 0.5 - cy, hx, hy, rad);
                ((0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u32
            });
            assert!(fast.pixels() == slow.pixels(), "case {seed}: {r:?} {g:?}");
        }
    }

    #[test]
    fn a_run_is_blended_like_single_pixels() {
        let mut rng = Rng(3);
        for _ in 0..3000 {
            let src = rng.color().premul(255);
            let dst: Vec<u32> = (0..9).map(|_| rng.color().premul(255)).collect();
            let mut run = dst.clone();
            over_run(&mut run, src);
            let one: Vec<u32> = dst.iter().map(|d| over(*d, src)).collect();
            assert_eq!(run, one, "{src:08x}");
        }
    }

    #[test]
    fn a_mixed_colour_is_rounded_to_the_nearest_value() {
        for (a, b) in [(0u8, 255u8), (255, 0), (3, 250), (17, 18), (90, 90)] {
            for i in 0..=4000 {
                let t = i as f32 / 4000.0;
                let want = (a as f32 + (b as f32 - a as f32) * t).round() as u8;
                let got = Color::rgb(a, 0, 0).lerp(Color::rgb(b, 0, 0), t).r;
                assert_eq!(got, want, "{a} {b} {t}");
            }
        }
    }
}
