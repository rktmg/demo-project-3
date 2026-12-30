//! yamaar-gfx — the YamAarStudio software renderer: geometry, anti-aliased drawing (rect, rounded rect, line, arc, path),
//! clip and layer stacks, opacity, gradients, shadows and bevels, an original vector font, dirty-region tracking and a PNG writer.
//!
//! STATUS (Checkpoint 06): IMPLEMENTED and tested on Linux (headless). No GPU back-end. No image/bitmap decoding.
//! No dependency on any other YamAarStudio crate and no third-party crate: the GUI is independent of the audio engine.
#![forbid(unsafe_code)]

pub mod canvas;
pub mod colorops;
pub mod dirty;
pub mod font;
pub mod geometry;
pub mod path;
pub mod pixmap;
pub mod png;
pub mod sfnt;
pub mod sysfont;

pub use canvas::{Canvas, HAlign, LinearGradient, Shadow};
pub use dirty::DirtyRegion;
pub use font::{Font, Weight};
pub use geometry::{mul255, Color, IRect, Insets, Point, Rect, Size};
pub use path::{Flattened, Path, PathCmd};
pub use pixmap::Pixmap;
pub use sysfont::{FontWeight, SystemFont};
