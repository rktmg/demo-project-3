//! The interface font: Inter, embedded in the program so that every system draws the same letters, with the original
//! application's text metrics: a font of height `h` has `em = h / (ascent + descent)` (both from the face's hhea table,
//! normalised by units-per-em) and its baseline lies `h * ascent / (ascent + descent)` below the top of the line box.
//!
//! Inter Regular and Bold 4.0 are in `assets/fonts` with their licence (SIL Open Font License 1.1, `Inter-OFL-1.1.txt`);
//! see `docs/legal/THIRD_PARTY_NOTICES.md`. Nothing asks for a semibold but a probe; it gets the bold. If an embedded face could
//! not be read, the font files of the operating system are tried (no FFI): Linux — Inter, then DejaVu Sans; macOS — Lucida
//! Grande; Windows — Verdana. The macOS and Windows paths of that fallback are UNVERIFIED (never run).
//! Not implemented: kerning/shaping, font fallback for missing glyphs (they draw `.notdef`).

use crate::{path::Path, sfnt::Face};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontWeight {
    Regular,
    SemiBold,
    Bold,
}

pub struct SystemFont {
    face: Face,
    pub family: String,
}

const INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.otf");
const INTER_BOLD: &[u8] = include_bytes!("../assets/fonts/Inter-Bold.otf");

/// The font files of the operating system, for the case that the embedded font cannot be used.
fn candidates(weight: FontWeight) -> Vec<(String, u32, &'static str)> {
    // (path, ttc face index, family)
    let mut v: Vec<(String, u32, &'static str)> = Vec::new();
    let (inter, dejavu) = match weight {
        FontWeight::Regular => ("Inter-Regular.otf", "DejaVuSans.ttf"),
        FontWeight::SemiBold => ("Inter-SemiBold.otf", "DejaVuSans-Bold.ttf"),
        FontWeight::Bold => ("Inter-Bold.otf", "DejaVuSans-Bold.ttf"),
    };
    let bold = weight != FontWeight::Regular;
    if cfg!(target_os = "macos") {
        for dir in [
            "/System/Library/Fonts",
            "/System/Library/Fonts/Supplemental",
            "/Library/Fonts",
        ] {
            v.push((
                format!("{dir}/LucidaGrande.ttc"),
                bold as u32,
                "Lucida Grande",
            ));
            v.push((
                format!("{dir}/Lucida Grande.ttc"),
                bold as u32,
                "Lucida Grande",
            ));
        }
        v.push((
            "/System/Library/Fonts/Helvetica.ttc".into(),
            (bold as u32),
            "Helvetica",
        ));
    } else if cfg!(target_os = "windows") {
        let root = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        v.push((
            format!(
                "{root}\\Fonts\\{}",
                if bold { "verdanab.ttf" } else { "verdana.ttf" }
            ),
            0,
            "Verdana",
        ));
        v.push((
            format!(
                "{root}\\Fonts\\{}",
                if bold { "segoeuib.ttf" } else { "segoeui.ttf" }
            ),
            0,
            "Segoe UI",
        ));
    }
    for dir in [
        "/usr/share/fonts/opentype/inter",
        "/usr/share/fonts/truetype/inter",
        "/usr/share/fonts/inter",
    ] {
        v.push((format!("{dir}/{inter}"), 0, "Inter"));
    }
    for dir in [
        "/usr/share/fonts/truetype/dejavu",
        "/usr/share/fonts/dejavu",
        "/usr/share/fonts/TTF",
    ] {
        v.push((format!("{dir}/{dejavu}"), 0, "DejaVu Sans"));
    }
    v
}

impl SystemFont {
    /// The interface font in `weight`: the embedded Inter, else a font of the system; `None` when neither can be read.
    pub fn load(weight: FontWeight) -> Option<SystemFont> {
        SystemFont::embedded(weight).or_else(|| SystemFont::from_system(weight))
    }

    /// The Inter that is part of the program.
    pub fn embedded(weight: FontWeight) -> Option<SystemFont> {
        let bytes = match weight {
            FontWeight::Regular => INTER_REGULAR,
            FontWeight::SemiBold | FontWeight::Bold => INTER_BOLD,
        };
        Some(SystemFont {
            face: Face::parse(bytes.to_vec())?,
            family: "Inter".to_string(),
        })
    }

    fn from_system(weight: FontWeight) -> Option<SystemFont> {
        // semibold only exists in some families: fall back to bold as the original does
        for (path, idx, family) in candidates(weight) {
            if let Ok(bytes) = std::fs::read(&path) {
                if let Some(face) = Face::parse_index(bytes, idx) {
                    return Some(SystemFont {
                        face,
                        family: family.to_string(),
                    });
                }
            }
        }
        if weight == FontWeight::SemiBold {
            return SystemFont::from_system(FontWeight::Bold);
        }
        None
    }

    pub fn face(&self) -> &Face {
        &self.face
    }

    fn asc_desc(&self) -> (f32, f32) {
        let u = self.face.units_per_em as f32;
        (self.face.ascent as f32 / u, self.face.descent as f32 / u)
    }

    /// Em size in pixels of a font of line height `height`.
    pub fn em(&self, height: f32) -> f32 {
        let (a, d) = self.asc_desc();
        height / (a + d)
    }

    /// Distance from the top of the line box to the baseline.
    pub fn ascent(&self, height: f32) -> f32 {
        let (a, d) = self.asc_desc();
        height * a / (a + d)
    }

    pub fn text_width(&self, text: &str, height: f32) -> f32 {
        let s = self.em(height) / self.face.units_per_em as f32;
        text.chars()
            .map(|c| self.face.advance(self.face.glyph_index(c)) * s)
            .sum()
    }

    /// Appends the outlines of `text` with the top-left of its line box at `(x, y)`; returns the advance width.
    pub fn text_path(&self, text: &str, x: f32, y: f32, height: f32, out: &mut Path) -> f32 {
        let s = self.em(height) / self.face.units_per_em as f32;
        let base = y + self.ascent(height);
        let mut pen = x;
        for c in text.chars() {
            let g = self.face.glyph_index(c);
            self.face.outline(g, pen, base, s, out);
            pen += self.face.advance(g) * s;
        }
        pen - x
    }
}
