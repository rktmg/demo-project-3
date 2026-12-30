//! Numeric constants of the engine. Campaign 9: the old element-count limits (tracks, sends per track, effects per track,
//! strips, buses) are GONE; growth is bounded only by memory (see `capacity.rs`).

/// Frames the mixer renders per internal chunk.
pub const CHUNK_FRAMES: usize = 1024;
pub const MAX_UNDO_STEPS: usize = 60;
/// Fader range: linear gain, 1.0 = 0 dB; the UI fader reaches 1.25, the model accepts up to 2.0.
pub const MAX_VOLUME: f32 = 2.0;
