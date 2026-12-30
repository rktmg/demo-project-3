//! One plug-in instance, whatever its format: what the worker process (and the opt-in in-process backend) drives. VST3, LV2
//! and Audio Units each implement [`HostedInstance`]; nothing above it knows a format's own interface.
//!
//! Common rules, which every implementation keeps:
//! * A class is named by 16 bytes ([`Tuid`]) that are the same on every system and in every session. VST3 has them; LV2 names
//!   plug-ins by URI ([`crate::lv2::class_id`] hashes it); an Audio Unit's type, subtype and manufacturer fill twelve.
//! * Parameter values are normalised to 0..=1 and travel through the lock-free mailboxes of [`ParamHandle`].
//! * `process_with_key` neither allocates nor blocks in this crate's code, never hands the caller's buffers to the plug-in, and
//!   turns a failure or a sample that is not a number into silence and an error.
//! * Everything else is control work and may take as long as the plug-in needs.
use crate::editor::EditorSource;
use crate::midi::MidiEvent;
use crate::state::PluginState;
use crate::vst3::abi::Tuid;
use std::path::Path;
use yamaar_core::plugin_formats::{cannot_load, Format, Os};

pub use crate::vst3::params::{ParamHandle, ParameterDesc};
pub use crate::vst3::prepare::ProcessSettings;
pub use crate::vst3::process::{Block, EventStats, ProcessError, Transport};

/// What `prepare` settled on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// Channels of the main input; 0 for an instrument.
    pub in_channels: u32,
    pub out_channels: u32,
    /// Channels of the active side-chain input; 0 when there is none or it was not asked for.
    pub key_channels: u32,
    /// There is a side-chain input, active or not.
    pub key_capable: bool,
    /// The plug-in takes notes.
    pub takes_events: bool,
    pub latency: u32,
}

pub trait HostedInstance: Send {
    /// Asks the next `prepare` to activate the side-chain input.
    fn set_sidechain(&mut self, on: bool);
    fn prepare(&mut self, s: &ProcessSettings) -> Result<Layout, String>;
    fn unprepare(&mut self) -> Result<(), String>;

    fn parameters(&self) -> &[ParameterDesc];
    fn param_handle(&self) -> ParamHandle;
    fn get_normalized(&self, id: u32) -> Option<f64>;
    /// Control side: the plug-in's own copy (what its window shows) and the processor get the value.
    fn set_normalized(&mut self, id: u32, value: f64) -> Result<(), String>;
    fn value_string(&self, id: u32, normalized: f64) -> Option<String>;
    /// Audio thread: a point of automation for the next block, in order per parameter.
    fn queue_param_point(&mut self, id: u32, offset: u32, normalized: f64) -> bool;

    fn process_with_key(
        &mut self,
        block: &mut Block<'_, '_>,
        events: &[MidiEvent],
        key: &[&[f32]],
    ) -> Result<(), ProcessError>;
    /// What the plug-in played in the last block.
    fn output_events(&self) -> &[MidiEvent];
    /// Clears what sounds; the next block starts afresh.
    fn stop_processing(&mut self);

    fn save_state(&mut self) -> Result<PluginState, String>;
    fn load_state(&mut self, s: &PluginState) -> Result<(), String>;

    fn refresh_latency(&mut self) -> Option<u32>;
    /// `u32::MAX` = it never ends.
    fn tail_samples(&self) -> u32;
    fn parameter_flushes(&self) -> u64;
    fn take_problem(&mut self) -> bool;
    fn take_event_stats(&mut self) -> EventStats;
    fn sounding_notes(&self) -> usize;

    /// The plug-in's own window; `None` when it has none.
    fn editor_source(&self) -> Option<Box<dyn EditorSource>>;
}

/// The format of a bundle this system can load, or a sentence saying why not.
pub fn loadable_format(bundle: &Path) -> Result<Format, String> {
    let f = Format::of_bundle(bundle)
        .ok_or_else(|| format!("{}: not a plug-in bundle", bundle.display()))?;
    match cannot_load(Os::current(), f) {
        Some(why) => Err(format!("{}: {why}", bundle.display())),
        None => Ok(f),
    }
}

/// A plug-in just made, and what its bundle says about it.
pub struct Opened {
    pub name: String,
    pub is_instrument: bool,
    pub instance: Box<dyn HostedInstance>,
}

/// Where opening failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenError {
    /// The bundle: missing, damaged, of another system or processor.
    Load(String),
    /// The plug-in in it: not there, refused by this host, or it did not start.
    Create(String),
}
impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::Load(e) => write!(f, "cannot load the module: {e}"),
            OpenError::Create(e) => write!(f, "cannot create the plug-in: {e}"),
        }
    }
}

/// Loads the bundle and makes an instance of one of its classes.
pub fn open_class(bundle: &Path, class: &Tuid) -> Result<Opened, OpenError> {
    match loadable_format(bundle).map_err(OpenError::Load)? {
        Format::Vst3 => {
            let m = crate::vst3::module::Module::load(bundle).map_err(OpenError::Load)?;
            let info = m
                .classes()
                .into_iter()
                .find(|c| c.cid == *class)
                .ok_or_else(|| OpenError::Create("no class with that id".into()))?;
            let i = crate::vst3::instance::Instance::create(&std::sync::Arc::new(m), class)
                .map_err(OpenError::Create)?;
            Ok(Opened {
                name: info.name,
                is_instrument: info.sub_categories.split('|').any(|s| s == "Instrument"),
                instance: Box::new(i),
            })
        }
        Format::Lv2 => crate::lv2::open(bundle, class),
        Format::Au => crate::au::open(bundle, class),
    }
}

/// As [`open_class`], with one sentence for whatever went wrong.
pub fn open(bundle: &Path, class: &Tuid) -> Result<Box<dyn HostedInstance>, String> {
    open_class(bundle, class)
        .map(|o| o.instance)
        .map_err(|e| e.to_string())
}
