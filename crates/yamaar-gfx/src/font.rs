//! "YamAar Stroke" — an original single-line (stroke) vector font drawn for this project. 95 printable ASCII glyphs.
//!
//! Glyphs are polylines in font units (baseline 0, x-height 6, cap height 9, descender -3, y up). They are smoothed once
//! (Chaikin corner cutting) when the font is first used and rasterised as anti-aliased round-capped strokes at any size,
//! so text scales cleanly with the display scale factor. It is a deliberately simple foundation font: no kerning, no
//! hinting, no non-ASCII glyphs (unknown characters draw as an empty box).

use std::sync::OnceLock;

/// Stroke weight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Weight {
    Light,
    #[default]
    Regular,
    Bold,
}

impl Weight {
    /// Stroke width as a fraction of the font size.
    pub fn stroke(self) -> f32 {
        match self {
            Weight::Light => 0.075,
            Weight::Regular => 0.095,
            Weight::Bold => 0.14,
        }
    }
}

/// Font units per em (font size 12 px → 1 unit = 1 px).
pub const UNITS_PER_EM: f32 = 12.0;
const TRACKING: f32 = 0.0;

/// One glyph: advance (font units) and its stroke polylines.
#[derive(Clone, Debug)]
pub struct Glyph {
    pub advance: f32,
    pub strokes: Vec<Vec<(f32, f32)>>,
}

pub struct Font {
    glyphs: Vec<Glyph>, // index = ch - 32
    fallback: Glyph,
}

// Format: strokes separated by '|'; points "x,y" separated by spaces; prefix '~' = smooth open stroke, '@' = smooth closed ring.
#[rustfmt::skip]
const SPEC: &[(char, f32, &str)] = &[
    (' ', 4.0, ""),
    ('!', 4.0, "1,9 1,3|1,0 1,0.4"),
    ('"', 6.0, "0.8,9 0.8,6.5|3,9 3,6.5"),
    ('#', 8.0, "1.8,0 2.8,8|4.2,0 5.2,8|0,2.5 6,2.5|0,5.8 6,5.8"),
    ('$', 7.0, "~4.8,7.5 4,8.6 1.5,8.6 0.4,7.6 0.5,6.5 1.6,5.5 3.3,4.7 4.7,3.5 4.5,1.6 3.4,0.5 1,0.5 0,2|2.5,-0.8 2.5,9.8"),
    ('%', 8.0, "0.3,0 5.7,9|@1.3,9 2.4,8.1 1.3,7 0.2,8.1|@4.7,2.2 5.8,1.1 4.7,0 3.6,1.1"),
    ('&', 8.0, "~5.8,0 1.2,5 0.8,7 1.6,8.7 3,9 4.3,8.2 4.3,6.6 0.9,3.6 0.2,1.8 1.2,0.3 2.8,0 4.2,0.8 5.8,3.2"),
    ('\'', 3.0, "1,9 1,6.5"),
    ('(', 5.0, "~3,10.5 1.2,8 0.6,4.5 1.2,1 3,-1.5"),
    (')', 5.0, "~0,10.5 1.8,8 2.4,4.5 1.8,1 0,-1.5"),
    ('*', 7.0, "2.5,9 2.5,5.5|0.6,8 4.4,6.5|4.4,8 0.6,6.5"),
    ('+', 8.0, "0.5,4.5 5.5,4.5|3,2 3,7"),
    (',', 3.0, "1.2,0.6 1,-0.3 0.2,-1.8"),
    ('-', 6.0, "0.5,3.5 4,3.5"),
    ('.', 3.0, "1,0 1,0.3"),
    ('/', 6.0, "0,-1 4.5,9.5"),
    ('0', 7.0, "@2.5,9 4.3,8.3 5,6.3 5,2.7 4.3,0.7 2.5,0 0.7,0.7 0,2.7 0,6.3 0.7,8.3"),
    ('1', 7.0, "0.5,7.3 2.5,9 2.5,0"),
    ('2', 7.0, "~0.2,7 0.8,8.5 2.5,9 4.2,8.5 4.9,7 4.3,5.3 0,0|0,0 5,0"),
    ('3', 7.0, "~0,8 1.2,9 3.5,9 4.8,8 4.8,6.6 3.6,5.2 2,4.8|~2,4.8 3.8,4.6 5,3.3 5,1.6 3.7,0.2 1.4,0 0,1"),
    ('4', 7.0, "3.8,0 3.8,9 0,2.8 5.2,2.8"),
    ('5', 7.0, "4.7,9 0.8,9 0.4,5|~0.4,5 1.6,5.7 3.2,5.7 4.7,4.7 5,3 4.5,1 3,0 1.2,0 0,1"),
    ('6', 7.0, "~4.2,9 2,8 0.6,6 0,3 0.5,1 2.4,0 4.3,0.8 5,2.6 4.3,4.4 2.5,5.2 0.8,4.5 0,3"),
    ('7', 7.0, "0,9 5,9 1.8,0"),
    ('8', 7.0, "@2.5,4.8 4.2,5.8 4.5,7.2 3.8,8.5 2.5,9 1.2,8.5 0.5,7.2 0.8,5.8|@2.5,4.8 4.5,3.8 5,2.2 4.4,0.8 2.5,0 0.6,0.8 0,2.2 0.5,3.8"),
    ('9', 7.0, "~0.8,0 3,1 4.4,3 5,6 4.5,8 2.6,9 0.7,8.2 0,6.4 0.7,4.6 2.5,3.8 4.2,4.5 5,6"),
    (':', 3.0, "1,0 1,0.3|1,5 1,5.3"),
    (';', 3.0, "1,5 1,5.3|1.2,0.6 1,-0.3 0.2,-1.8"),
    ('<', 7.0, "5,7 0.5,4 5,1"),
    ('=', 8.0, "0.5,2.8 5.5,2.8|0.5,5.8 5.5,5.8"),
    ('>', 7.0, "0.5,7 5,4 0.5,1"),
    ('?', 7.0, "~0.2,7.5 0.8,8.8 2.4,9 4,8.6 4.6,7.4 4.2,6 2.6,4.8 2.5,3.2|2.5,0 2.5,0.4"),
    ('@', 9.0, "@3.5,5.4 4.7,4.8 4.7,3.3 3.5,2.7 2.3,3.3 2.3,4.8|~4.7,5.4 4.7,3 5.3,2.5 6.2,3 6.5,4.5 6,7 4,8.7 2,8.3 0.5,6.5 0.2,3.5 1.5,0.8 3.5,0 5.5,0.5"),
    ('A', 8.0, "0,0 3,9 6,0|1.2,3 4.8,3"),
    ('B', 8.0, "0,0 0,9|~0,9 4,9 5.5,8 5.5,5.5 4,4.5 0,4.5|~0,4.5 4.5,4.5 6,3.5 6,1.5 4.5,0 0,0"),
    ('C', 8.0, "~6,7 4.5,9 2,9 0,7 0,2 2,0 4.5,0 6,2"),
    ('D', 8.0, "0,0 0,9|~0,9 3,9 5.5,8 6,6.5 6,2.5 5.5,1 3,0 0,0"),
    ('E', 7.0, "6,9 0,9 0,0 6,0|0,4.5 4.5,4.5"),
    ('F', 7.0, "6,9 0,9 0,0|0,4.5 4.5,4.5"),
    ('G', 8.0, "~6,7 4.5,9 2,9 0,7 0,2 2,0 4.5,0 6,2 6,4|6,4 3.5,4"),
    ('H', 8.0, "0,0 0,9|6,0 6,9|0,4.5 6,4.5"),
    ('I', 5.0, "0,9 3,9|1.5,9 1.5,0|0,0 3,0"),
    ('J', 7.0, "~5,9 5,2 4,0.5 2.5,0 1,0.5 0,2"),
    ('K', 8.0, "0,0 0,9|6,9 0.5,3.8|2,5.2 6,0"),
    ('L', 7.0, "0,9 0,0 5.5,0"),
    ('M', 10.0, "0,0 0,9 4,3 8,9 8,0"),
    ('N', 8.0, "0,0 0,9 6,0 6,9"),
    ('O', 8.0, "@3,9 5.2,8.4 6,6.5 6,2.5 5.2,0.6 3,0 0.8,0.6 0,2.5 0,6.5 0.8,8.4"),
    ('P', 8.0, "0,0 0,9|~0,9 4,9 5.8,8 6,6.5 5.8,5 4,4 0,4"),
    ('Q', 8.0, "@3,9 5.2,8.4 6,6.5 6,2.5 5.2,0.6 3,0 0.8,0.6 0,2.5 0,6.5 0.8,8.4|3.8,2 6.2,-1"),
    ('R', 8.0, "0,0 0,9|~0,9 4,9 5.8,8 6,6.5 5.8,5 4,4 0,4|3,4 6,0"),
    ('S', 8.0, "~6,7.5 4.8,9 1.3,9 0,7.6 0.2,6 1.5,4.9 4.5,4.1 6,2.9 5.8,1.3 4.5,0 1.2,0 0,1.5"),
    ('T', 8.0, "0,9 6,9|3,9 3,0"),
    ('U', 8.0, "~0,9 0,2.5 1,0.7 3,0 5,0.7 6,2.5 6,9"),
    ('V', 8.0, "0,9 3,0 6,9"),
    ('W', 10.0, "0,9 2,0 4,6 6,0 8,9"),
    ('X', 8.0, "0,9 6,0|6,9 0,0"),
    ('Y', 8.0, "0,9 3,4.5 6,9|3,4.5 3,0"),
    ('Z', 8.0, "0,9 6,9 0,0 6,0"),
    ('[', 5.0, "3,10.5 0.8,10.5 0.8,-1.5 3,-1.5"),
    ('\\', 6.0, "0,9.5 4.5,-1"),
    (']', 5.0, "0,10.5 2.2,10.5 2.2,-1.5 0,-1.5"),
    ('^', 8.0, "0.5,5 3,9 5.5,5"),
    ('_', 8.0, "0,-1.2 6,-1.2"),
    ('`', 4.0, "0.5,9 2,7.2"),
    ('a', 7.0, "@2.5,6 4.3,5.3 5,3 4.3,0.7 2.5,0 0.8,0.7 0,3 0.8,5.3|5,6 5,0"),
    ('b', 7.0, "0,9 0,0|@2.5,6 4.3,5.3 5,3 4.3,0.7 2.5,0 0.8,0.7 0,3 0.8,5.3"),
    ('c', 6.0, "~5,5 4,6 2.5,6 0.8,5.3 0,3 0.8,0.7 2.5,0 4,0 5,1"),
    ('d', 7.0, "5,9 5,0|@2.5,6 4.3,5.3 5,3 4.3,0.7 2.5,0 0.8,0.7 0,3 0.8,5.3"),
    ('e', 7.0, "0,3 5,3|~5,3 5,4.2 4.3,5.5 2.5,6 0.8,5.3 0,3.5 0.2,1.2 2.5,0 4.3,0.5 5,1.3"),
    ('f', 6.0, "~5,8.5 4.3,9 3.3,8.8 2.5,8 2.5,0|0,6 4.5,6"),
    ('g', 7.0, "~5,6 5,-1 4.3,-2.4 2.5,-3 0.9,-2.5 0.3,-1.7|@2.5,6 4.3,5.3 5,3 4.3,0.7 2.5,0 0.8,0.7 0,3 0.8,5.3"),
    ('h', 7.0, "0,9 0,0|~0,4 1,5.5 2.5,6 4,5.5 5,4 5,0"),
    ('i', 3.0, "1,6 1,0|1,8 1,8.6"),
    ('j', 4.0, "~2,6 2,-1.5 1.5,-2.7 0,-3|2,8 2,8.6"),
    ('k', 7.0, "0,9 0,0|4.5,6 0,2.3|1.6,3.4 4.8,0"),
    ('l', 3.0, "1,9 1,0"),
    ('m', 9.0, "0,6 0,0|~0,4.5 0.8,5.6 2,6 3,5.5 3.5,4.5 3.5,0|~3.5,4.5 4.3,5.6 5.5,6 6.5,5.5 7,4.5 7,0"),
    ('n', 7.0, "0,6 0,0|~0,4 1,5.5 2.5,6 4,5.5 5,4 5,0"),
    ('o', 7.0, "@2.5,6 4.3,5.3 5,3 4.3,0.7 2.5,0 0.8,0.7 0,3 0.8,5.3"),
    ('p', 7.0, "0,6 0,-3|@2.5,6 4.3,5.3 5,3 4.3,0.7 2.5,0 0.8,0.7 0,3 0.8,5.3"),
    ('q', 7.0, "5,6 5,-3|@2.5,6 4.3,5.3 5,3 4.3,0.7 2.5,0 0.8,0.7 0,3 0.8,5.3"),
    ('r', 6.0, "0,6 0,0|~0,4 1,5.5 2.5,6 3.8,5.8"),
    ('s', 7.0, "~4.8,5 4,6 1.5,6 0.4,5.2 0.4,4.2 1.5,3.3 3.5,2.7 4.7,1.9 4.7,0.9 3.6,0 1.2,0 0,1"),
    ('t', 6.0, "~1.8,8.5 1.8,1.2 2.4,0.2 3.5,0 4.3,0.4|0,6 4.3,6"),
    ('u', 7.0, "~0,6 0,2 0.8,0.6 2.5,0 4.2,0.7 5,2|5,6 5,0"),
    ('v', 7.0, "0,6 2.5,0 5,6"),
    ('w', 9.0, "0,6 1.8,0 3.5,5 5.2,0 7,6"),
    ('x', 7.0, "0,6 5,0|5,6 0,0"),
    ('y', 7.0, "0,6 2.6,0.4|5,6 1.4,-3"),
    ('z', 7.0, "0,6 5,6 0,0 5,0"),
    ('{', 5.0, "~3,10.5 2,10 1.6,8.8 1.6,6 0.4,4.5 1.6,3 1.6,0.8 2,-0.7 3,-1.5"),
    ('|', 3.0, "1,10.5 1,-2"),
    ('}', 5.0, "~0,10.5 1,10 1.4,8.8 1.4,6 2.6,4.5 1.4,3 1.4,0.8 1,-0.7 0,-1.5"),
    ('~', 8.0, "~0,3.5 1.2,5 2.8,4.4 4.2,3.4 5.5,4.8"),
];

fn chaikin(pts: &[(f32, f32)], closed: bool, iterations: u32) -> Vec<(f32, f32)> {
    let mut cur = pts.to_vec();
    for _ in 0..iterations {
        let n = cur.len();
        if n < 3 {
            break;
        }
        let mut next = Vec::with_capacity(n * 2);
        if closed {
            for i in 0..n {
                let a = cur[i];
                let b = cur[(i + 1) % n];
                next.push((0.75 * a.0 + 0.25 * b.0, 0.75 * a.1 + 0.25 * b.1));
                next.push((0.25 * a.0 + 0.75 * b.0, 0.25 * a.1 + 0.75 * b.1));
            }
        } else {
            next.push(cur[0]);
            for i in 0..n - 1 {
                let a = cur[i];
                let b = cur[i + 1];
                next.push((0.75 * a.0 + 0.25 * b.0, 0.75 * a.1 + 0.25 * b.1));
                next.push((0.25 * a.0 + 0.75 * b.0, 0.25 * a.1 + 0.75 * b.1));
            }
            next.push(cur[n - 1]);
        }
        cur = next;
    }
    if closed {
        let first = cur[0];
        cur.push(first);
    }
    cur
}

fn parse_glyph(advance: f32, spec: &str) -> Glyph {
    let mut strokes = Vec::new();
    for s in spec.split('|').filter(|s| !s.is_empty()) {
        let (smooth, closed, body) = match s.as_bytes()[0] {
            b'~' => (true, false, &s[1..]),
            b'@' => (true, true, &s[1..]),
            _ => (false, false, s),
        };
        let pts: Vec<(f32, f32)> = body
            .split(' ')
            .filter(|p| !p.is_empty())
            .map(|p| {
                let mut it = p.split(',');
                let x: f32 = it.next().and_then(|v| v.parse().ok()).expect("glyph x");
                let y: f32 = it.next().and_then(|v| v.parse().ok()).expect("glyph y");
                (x, y)
            })
            .collect();
        strokes.push(if smooth {
            chaikin(&pts, closed, 2)
        } else {
            pts
        });
    }
    Glyph { advance, strokes }
}

impl Font {
    fn build() -> Font {
        let mut glyphs: Vec<Option<Glyph>> = vec![None; 95];
        for &(ch, adv, spec) in SPEC {
            glyphs[ch as usize - 32] = Some(parse_glyph(adv, spec));
        }
        let glyphs = glyphs
            .into_iter()
            .map(|g| g.expect("every printable ASCII glyph is defined"))
            .collect();
        let fallback = Glyph {
            advance: 8.0,
            strokes: vec![vec![
                (0.0, 0.0),
                (6.0, 0.0),
                (6.0, 9.0),
                (0.0, 9.0),
                (0.0, 0.0),
            ]],
        };
        Font { glyphs, fallback }
    }
    /// The process-wide font (built on first use).
    pub fn global() -> &'static Font {
        static F: OnceLock<Font> = OnceLock::new();
        F.get_or_init(Font::build)
    }
    pub fn glyph(&self, c: char) -> &Glyph {
        let i = c as u32;
        if (32..127).contains(&i) {
            &self.glyphs[(i - 32) as usize]
        } else {
            &self.fallback
        }
    }
    /// Width of `text` in pixels at `size` px.
    pub fn measure(&self, text: &str, size: f32) -> f32 {
        let k = size / UNITS_PER_EM;
        let mut w = 0.0;
        for c in text.chars() {
            w += self.glyph(c).advance + TRACKING;
        }
        // The last glyph's trailing gap is not part of the ink width.
        (w - 2.0).max(0.0) * k
    }
    /// Pixel offset of the caret before char index `n` (used by text editing).
    pub fn prefix_width(&self, text: &str, n: usize, size: f32) -> f32 {
        let k = size / UNITS_PER_EM;
        text.chars()
            .take(n)
            .map(|c| self.glyph(c).advance + TRACKING)
            .sum::<f32>()
            * k
    }
    /// Line height for `size`.
    pub fn line_height(&self, size: f32) -> f32 {
        size * 1.25
    }
    /// Distance from the top of the line box to the baseline.
    pub fn baseline(&self, size: f32) -> f32 {
        // Cap-height is 9/12 of the size; centre cap-height inside the line box.
        let lh = self.line_height(size);
        let cap = size * 9.0 / UNITS_PER_EM;
        (lh - cap) * 0.5 + cap
    }
}
