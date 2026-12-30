//! Studio Mode composition at the original's 1480 x 900 layout: header, side browser, toolbar, clip bar, track list,
//! ruler, arrangement (with the pinned Master lane), lower-zone tab strip and footer, wired to one `StudioState`.
//! STATUS: this is the COMPOSITION (drawing) of the window. The lower zone pages (Mixer, Device, MIDI editor, Plugins,
//! Audio editor, Beat Station), the sidebar and every input live in `app/*.rs`; the demo project is only what an
//! app with no project open shows.

use crate::arrangement::{
    draw_arrangement, draw_arrangement_with, ArrClip, ArrRow, ArrView, ClipWaves, MidiNote, RowKind,
};
use crate::audioeditor::AudioEditorState;
use crate::beatstation::{BeatStationState, RackChannel};
use crate::clipbar::{draw_clip_bar, ClipBarState};
use crate::editorbar::draw_zone_controls_ex;
use crate::glyphs::Glyph;
use crate::header::{draw_header, HeaderState};
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::mixer::{draw_mixer_scroll, StripState};
use crate::navbar::{draw_nav_bar, draw_zoom_button, NAV_BAR_H, ZOOM_BTN_W};
use crate::palette::{Palette, ThemeState, TRACK_COLOURS};
use crate::pianoroll::{EdNote, PianoRollState};
use crate::sidebar::draw_side_browser_ex;
use crate::timeline::{draw_ruler, RulerView};
use crate::toolbar::draw_toolbar_row;
use crate::tracklist::{draw_track_header_ex, TrackHeaderState, HEADER_W};
use yamaar_gfx::{Canvas, Color, Rect};

mod demo;
mod draw;
mod editor_panel;
mod format;
mod layout;
mod model;
mod state;
mod views;
pub use demo::*;
pub use draw::*;
pub use editor_panel::*;
pub use format::*;
pub use layout::*;
pub use model::*;
pub use state::*;
pub use views::*;

#[cfg(test)]
mod latency_text_tests {
    use super::*;

    fn v(frames: Option<u32>, rate: u32) -> HostedView {
        HostedView {
            latency_frames: frames,
            latency_rate: rate,
            ..HostedView::default()
        }
    }

    #[test]
    fn the_latency_text_names_the_unit_and_never_invents_a_value() {
        assert_eq!(v(None, 48000).latency_text(), "latency not known yet");
        assert_eq!(v(Some(0), 48000).latency_text(), "no latency");
        assert_eq!(
            v(Some(64), 48000).latency_text(),
            "latency 64 samples (1.33 ms at 48 kHz)"
        );
        assert_eq!(
            v(Some(441), 44100).latency_text(),
            "latency 441 samples (10.00 ms at 44.1 kHz)"
        );
        // no rate known: only the figure that is known
        assert_eq!(v(Some(64), 0).latency_text(), "latency 64 samples");
        assert_eq!(capitalised("latency 1"), "Latency 1");
    }
}
