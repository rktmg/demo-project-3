//! Icon keys as the project file stores them.

/// The icon keys a track or lane header stores in the project file (the original's `TrackIcons` keys).
const ICON_KEYS: [(crate::glyphs::Glyph, &str); 6] = [
    (crate::glyphs::Glyph::Audio, "audio"),
    (crate::glyphs::Glyph::Midi, "midi"),
    (crate::glyphs::Glyph::Instruments, "instrument"),
    (crate::glyphs::Glyph::Samples, "samples"),
    (crate::glyphs::Glyph::Effects, "effects"),
    (crate::glyphs::Glyph::Master, "master"),
];

/// File key of an icon.
pub fn icon_key(g: crate::glyphs::Glyph) -> Option<&'static str> {
    ICON_KEYS.iter().find(|(x, _)| *x == g).map(|(_, k)| *k)
}

/// Icon of a stored key (unknown keys give no icon, the file keeps them untouched).
pub fn icon_from_key(k: &str) -> Option<crate::glyphs::Glyph> {
    ICON_KEYS.iter().find(|(_, x)| *x == k).map(|(g, _)| *g)
}

#[cfg(test)]
mod icon_key_tests {
    #[test]
    fn the_interface_icon_keys_are_the_models() {
        let ui: Vec<&str> = super::ICON_KEYS.iter().map(|(_, k)| *k).collect();
        assert_eq!(ui, yamaar_model::lanes::LANE_ICON_KEYS);
    }
}
