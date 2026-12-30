//! Colour operations used by the YamAarStudio theme and material system: `brighter`, `darker`, `interpolated_with`,
//! HSB conversion and perceived brightness. The arithmetic follows the documented behaviour of the original application
//! (8-bit truncation, 16-bit lane tween) so that palettes derived from a background and an accent are identical to it.

use crate::geometry::{mul255, Color};

impl Color {
    /// Original-app `ARGB` literal, e.g. `0xff16171a`.
    pub const fn argb(v: u32) -> Self {
        Color {
            r: (v >> 16) as u8,
            g: (v >> 8) as u8,
            b: v as u8,
            a: (v >> 24) as u8,
        }
    }

    /// Moves every channel towards white: `255 - (255 - c) / (1 + amount)`, truncated.
    pub fn brighter(self, amount: f32) -> Color {
        let k = 1.0 / (1.0 + amount.max(0.0));
        let f = |c: u8| (255.0 - k * (255.0 - c as f32)) as u8;
        Color {
            r: f(self.r),
            g: f(self.g),
            b: f(self.b),
            a: self.a,
        }
    }

    /// Scales every channel by `1 / (1 + amount)`, truncated.
    pub fn darker(self, amount: f32) -> Color {
        let k = 1.0 / (1.0 + amount.max(0.0));
        let f = |c: u8| (k * c as f32) as u8;
        Color {
            r: f(self.r),
            g: f(self.g),
            b: f(self.b),
            a: self.a,
        }
    }

    /// Same colour with alpha `a` in 0..=1 (rounded to 8 bit).
    pub fn with_alpha_f(self, a: f32) -> Color {
        Color {
            a: (a.clamp(0.0, 1.0) * 255.0).round() as u8,
            ..self
        }
    }

    /// Blend towards `other` by `p` (0..=1) with the 16-bit lane arithmetic of the original (`(diff * amt) >> 8`).
    pub fn interpolated_with(self, other: Color, p: f32) -> Color {
        if p <= 0.0 {
            return self;
        }
        if p >= 1.0 {
            return other;
        }
        let amount = (p * 255.0).round() as u32;
        let pm = |c: Color| -> (u32, u32) {
            let a = c.a as u32;
            let (r, g, b) = if a == 255 {
                (c.r as u32, c.g as u32, c.b as u32)
            } else {
                (
                    mul255(c.r as u32, a),
                    mul255(c.g as u32, a),
                    mul255(c.b as u32, a),
                )
            };
            // even lanes: b | r << 16, odd lanes: a | g << 16
            (b | (r << 16), a | (g << 16))
        };
        let (de, dof) = pm(self);
        let (se, so) = pm(other);
        let mut e = de.wrapping_add((se.wrapping_sub(de).wrapping_mul(amount)) >> 8);
        e &= 0x00ff_00ff;
        let mut o = dof.wrapping_add((so.wrapping_sub(dof).wrapping_mul(amount)) >> 8);
        o &= 0x00ff_00ff;
        let (b, r) = (e & 0xff, e >> 16);
        let (a, g) = (o & 0xff, o >> 16);
        if a == 0 {
            return Color {
                r: 0,
                g: 0,
                b: 0,
                a: 0,
            };
        }
        let un = |c: u32| -> u8 {
            if a == 255 {
                c as u8
            } else {
                ((c * 255 + a / 2) / a).min(255) as u8
            }
        };
        Color {
            r: un(r),
            g: un(g),
            b: un(b),
            a: a as u8,
        }
    }

    /// `(hue, saturation, brightness)`, each in 0..=1 (HSB / HSV).
    pub fn hsb(self) -> (f32, f32, f32) {
        let (r, g, b) = (self.r as i32, self.g as i32, self.b as i32);
        let hi = r.max(g).max(b);
        let lo = r.min(g).min(b);
        if hi == 0 {
            return (0.0, 0.0, 0.0);
        }
        let sat = (hi - lo) as f32 / hi as f32;
        let mut hue = 0.0;
        if sat > 0.0 {
            let invd = 1.0 / (hi - lo) as f32;
            let (rr, gg, bb) = (
                (hi - r) as f32 * invd,
                (hi - g) as f32 * invd,
                (hi - b) as f32 * invd,
            );
            hue = if r == hi {
                bb - gg
            } else if g == hi {
                2.0 + rr - bb
            } else {
                4.0 + gg - rr
            };
            hue /= 6.0;
            if hue < 0.0 {
                hue += 1.0;
            }
        }
        (hue, sat, hi as f32 / 255.0)
    }

    /// HSB brightness (the maximum channel) in 0..=1.
    pub fn brightness(self) -> f32 {
        self.r.max(self.g).max(self.b) as f32 / 255.0
    }

    /// Opaque-or-alpha colour from HSB.
    pub fn from_hsv(h: f32, s: f32, v: f32, a: u8) -> Color {
        let v = (v * 255.0).clamp(0.0, 255.0);
        let iv = v.round() as u8;
        if s <= 0.0 {
            return Color {
                r: iv,
                g: iv,
                b: iv,
                a,
            };
        }
        let s = s.min(1.0);
        let h6 = ((h - h.floor()) * 360.0) / 60.0;
        let f = h6 - h6.floor();
        let x = (v * (1.0 - s)).round() as u8;
        let p = (v * (1.0 - s * (1.0 - f))).round() as u8;
        let q = (v * (1.0 - s * f)).round() as u8;
        let (r, g, b) = if h6 < 1.0 {
            (iv, p, x)
        } else if h6 < 2.0 {
            (q, iv, x)
        } else if h6 < 3.0 {
            (x, iv, p)
        } else if h6 < 4.0 {
            (x, q, iv)
        } else if h6 < 5.0 {
            (p, x, iv)
        } else {
            (iv, x, q)
        };
        Color { r, g, b, a }
    }

    /// `sqrt(0.241 r² + 0.691 g² + 0.068 b²)` with channels in 0..=1.
    pub fn perceived_brightness(self) -> f32 {
        let f = |c: u8| (c as f32 / 255.0) * (c as f32 / 255.0);
        (0.241 * f(self.r) + 0.691 * f(self.g) + 0.068 * f(self.b)).sqrt()
    }
}
