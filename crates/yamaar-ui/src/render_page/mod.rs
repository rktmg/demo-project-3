//! The Render window (original `Components/RenderDialog.*`, `RenderPanel`), a centred dialog opened from the header, the menu or the rail.
//! Status: IMPLEMENTED for WAV and AIFF; see `docs/RENDER_EXPORT_TRACEABILITY.md` for what is not ported (stems, native
//! folder chooser, lossy formats). This module knows nothing about files or audio: it holds the form, checks it the way
//! `RenderPanel::buildRequest` does and hands a plain `RenderForm` to the host, which runs the export.

pub mod draw;
pub mod layout;
pub mod state;
pub mod textfield;

pub use layout::{compute as compute_layout, Item, RCtl, RenderLayout};
pub use state::{
    Field, RangeKind, RenderContext, RenderForm, RenderRequest, RenderState, FORMATS, MAX_TAILS,
    RANGE_NAMES, RATES,
};
pub use textfield::TextField;
