//! yamaar-dsp — effects written independently in Rust from the documented behaviour and standard DSP mathematics:
//! RBJ-cookbook biquads (4-band EQ), a feed-forward compressor, a Freeverb-topology reverb, a tempo-syncable delay.
//!
//! Real-time contract: `prepare` allocates; `process`/`reset` never allocate, lock or perform I/O.
//! Parameters are normalised 0..1 (as stored in project files) and mapped to real units in [`params`].
//! Status: IMPLEMENTED + unit-tested on Linux with synthetic signals. EQ, compressor, reverb and delay are compared sample-by-sample with the original JUCE v12 Effect classes (tests/effects_reference.rs, bit-identical on x86 Linux); tune, drums and resample are NOT compared.

pub mod common;
pub mod compressor;
pub mod delay;
pub mod drums;
pub mod eq;
pub mod kit;
pub mod loudness;
pub mod params;
pub mod resample;
pub mod reverb;
pub mod spectrogram;
pub mod spectrum;
pub mod tune;

pub use common::{Effect, ProcessContext};
pub use compressor::Compressor;
pub use delay::Delay;
pub use eq::ParametricEq;
pub use reverb::Reverb;

/// Create the processor for a project effect tag (the five below and those of `yamaar_fxparams::kit`); `None` for kinds not
/// implemented here.
pub fn make_effect(tag: &str) -> Option<Box<dyn Effect>> {
    match tag {
        "eq" => Some(Box::new(ParametricEq::new())),
        "compressor" => Some(Box::new(Compressor::new())),
        "reverb" => Some(Box::new(Reverb::new())),
        "delay" => Some(Box::new(Delay::new())),
        "tune" => Some(Box::new(tune::TuneEffect::new())),
        _ => kit::make(tag),
    }
}
