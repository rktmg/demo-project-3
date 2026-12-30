//! yamaar-engine — mixing and offline rendering of a project.
//!
//! Status: IMPLEMENTED for audio-clip playback, per-track insert chains (EQ, compressor, reverb, delay), faders, pan,
//! mute/solo, folder buses, return buses with pre/post-fader sends, master chain and master gain, deterministic
//! offline render in 1024-frame chunks.
//! IMPLEMENTED in CP08ad: Channel Rack playback (pattern clips -> built-in drum voices, volume/pan/mute/solo/routing).
//! IMPLEMENTED later (see docs/PROGRESS.md / PROGRESS.md): the live core, YamAar Tune, MIDI, and (CP09d) hosted plug-in effects/instruments through the `hosted::PluginProvider` boundary with graph-aware delay compensation (`pdc`). This crate knows no plug-in code.
//! NOT STARTED: fader smoothing across edits, clip tempo
//! sync/warp, pitch shift and time stretch. IMPLEMENTED in CP04: MIDI tracks rendered by the built-in note renderer (yamaar-engine::legacy_synth). IMPLEMENTED in CP03: automation of track volume/pan, send level and built-in effect parameters (yamaar-engine::automation). IMPLEMENTED in CP02: sample-rate conversion (HQ sinc) and clip segments/reverse/gain/fades. Anything unsupported is reported in `RenderResult::warnings`, never silently faked.
//! The renderer is built so that [`offline::Renderer::render_chunk`] performs no allocation.

pub mod automation;
pub mod clip_edit;
pub mod clip_edit_apply;
pub mod clip_edit_region;
pub mod disk_stream;
pub mod export;
pub mod hosted;
pub mod legacy_synth;
pub mod live_keys;
pub mod metronome;
pub mod midi_out;
pub mod midi_recorder;
pub mod monitor;
pub mod nebula;
pub mod offline;
pub mod param_lane;
pub mod pdc;
pub mod probe;
pub mod rack;
pub mod recorder;
pub mod sources;
pub mod synth_controls;
pub mod track_render;

pub use disk_stream::{
    channel as stream_channel, stream_pool_stats, FrameSource, StreamAsset, StreamConsumer,
    StreamProducer, StreamingSources, STREAM_THRESHOLD_FRAMES,
};
pub use hosted::{
    HostBlock, HostEvent, HostEventKind, HostedFx, HostedRequest, LiveNote, ParamPoint,
    PluginProvider,
};
pub use offline::{
    lane_fingerprint, prepared_cache_entries, render_project, render_project_with,
    structure_fingerprint, Ghost, RenderResult, RenderSettings, Renderer, Trails,
};
pub use param_lane::MixValues;
pub use sources::{MemorySources, SourceProvider};
