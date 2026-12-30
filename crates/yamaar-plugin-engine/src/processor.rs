//! The processor abstraction: what the mixer-side code needs from "a running plug-in", independent of where it runs.
//!
//! Two implementations: in-process ([`LocalProcessor`], an `Instance` of the host crate) and out-of-process
//! ([`crate::RemoteProcessor`], which talks to a `yamaar-plugin-worker` over shared memory).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::ThreadId;
use yamaar_engine::ParamPoint;
use yamaar_plugin_host::hosted::{open_class, HostedInstance, Layout};
use yamaar_plugin_host::midi::{MidiEvent, MidiKind};
use yamaar_plugin_host::state::PluginState;
use yamaar_plugin_host::vst3::instance::Instance;
use yamaar_plugin_host::vst3::module::Module;
use yamaar_plugin_host::vst3::params::{ParamHandle, ParameterDesc};
use yamaar_plugin_host::vst3::prepare::ProcessSettings;
use yamaar_plugin_host::vst3::process::{Block, Transport};

/// A running plug-in instance. `process` is called on the audio thread by whoever holds the entry lock; everything else is
/// control-thread work.
pub trait PluginProcessor: Send {
    /// Processes the stereo buffer in place. Must not allocate or block. `Err` = the block was replaced by silence.
    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        transport: Transport,
        events: &[MidiEvent],
        points: &[ParamPoint],
    ) -> Result<(), String>;
    /// `process` with the side-chain key (left, right; as long as the block) when the host has one. A plug-in without an
    /// active key input ignores it; the default is exactly `process`.
    fn process_keyed(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        _key: Option<(&[f32], &[f32])>,
        transport: Transport,
        events: &[MidiEvent],
        points: &[ParamPoint],
    ) -> Result<(), String> {
        self.process(l, r, transport, events, points)
    }
    /// Channels of the plug-in's active side-chain (auxiliary) input; 0 = it has none or none was asked for.
    fn key_channels(&self) -> u32 {
        0
    }
    /// True when the plug-in has a side-chain input that could be activated (it may not be, see `key_channels`).
    fn key_capable(&self) -> bool {
        false
    }
    fn latency(&self) -> u32;
    /// Asks the plug-in for its latency again; `None` when it cannot say.
    fn refresh_latency(&mut self) -> Option<u32>;
    fn tail_frames(&self) -> u32;
    /// Stops processing and releases held notes (the next block restarts the plug-in). Called on the audio thread at a
    /// transport stop or jump, so it must not wait.
    fn reset(&mut self);
    fn parameters(&self) -> &[ParameterDesc];
    fn get_normalized(&self, id: u32) -> Option<f64>;
    /// Control thread: tells the plug-in's edit controller a value the host has sent to the processor (a lock-free
    /// `set_parameter` reaches the processor only), so the plug-in's own editor and `get_normalized` show it too.
    fn sync_controller(&mut self, _id: u32, _value: f64) -> Result<(), String> {
        Ok(())
    }
    /// The plug-in's own text for a normalised value of parameter `id` (`IEditController::getParamStringByValue`: "-6 dB", or
    /// a program's name). `None` when the plug-in gives none - the caller must not make a text up. Control thread.
    fn value_text(&self, _id: u32, _normalized: f64) -> Option<String> {
        None
    }
    fn save_state(&mut self) -> Result<PluginState, String>;
    fn load_state(&mut self, state: &PluginState) -> Result<(), String>;
    fn param_handle(&self) -> ParamHandle;
    /// True once if a block had to be replaced because the plug-in failed or produced NaN / infinity.
    fn take_problem(&mut self) -> bool;
    /// Events the plug-in could not take since the last call (queue full / no event input).
    fn take_dropped_events(&mut self) -> u32;
    /// Controller / pressure events the plug-in has no mapping for, since the last call to `take_dropped_events` (which
    /// refreshes it). 0 by default.
    fn take_unmapped_events(&mut self) -> u32 {
        0
    }
    /// The notes the plug-in produced in the last block (valid until the next `process`). Empty by default.
    fn output_events(&self) -> &[MidiEvent] {
        &[]
    }
    fn sounding_notes(&self) -> usize;
    fn is_instrument(&self) -> bool;
    fn name(&self) -> &str;
    /// Where the plug-in code runs ("in-process").
    fn isolation(&self) -> &'static str;
    /// Control thread (CP09f): notices a lost or wedged out-of-process backend; the text is returned once. In-process: `None`.
    fn poll_health(&mut self) -> Option<String> {
        None
    }
    /// Control thread: collects what the plug-in changed itself since the last call, for [`ParamHandle::poll_plugin_edits`]
    /// to read. Needed out of process, where nothing else does it while no block is processed.
    fn pump(&mut self) {}
    /// Why the backend is lost, for as long as it is (`poll_health` says it once). In-process: `None`.
    fn lost(&self) -> Option<String> {
        None
    }
    /// The settings as last read from or given to the plug-in, kept on this side, and whether something changed after them.
    /// Asks the plug-in nothing, so it works for a lost one. `None` when none are known.
    fn last_known_state(&self) -> Option<(PluginState, bool)> {
        None
    }
    /// The parameter values that changed after [`last_known_state`](Self::last_known_state) of a lost backend.
    fn unsaved_values(&mut self) -> Vec<(u32, f64)> {
        Vec::new()
    }
    /// Control thread: gives up a running backend, so that `restart` makes a new one. In-process: nothing to do.
    fn retire(&mut self, _why: &str) {}
    /// The control side of a backend that can be used while the instance is processing. `None`: there is none, control work
    /// needs the instance itself.
    fn control(&self) -> Option<Box<dyn PluginProcessor>> {
        None
    }
    /// Control thread (CP09f): brings a lost backend back (new worker, last saved state). In-process: nothing to do.
    fn restart(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// How often saving had to hand waiting parameter values to the plug-in itself, each costing it one frame of silence.
    /// 0 while blocks are flowing: a block takes the values first.
    fn parameter_flushes(&self) -> u64 {
        0
    }
    /// Counters of an out-of-process backend; `None` for the in-process one.
    fn backend_stats(&self) -> Option<BackendStats> {
        None
    }
    /// Control thread (CP09i): opens the plug-in's own editor window (X11) titled `title`; already open is not an error.
    fn open_editor(&mut self, _title: &str) -> Result<(), String> {
        Err("this plug-in backend has no editor".into())
    }
    /// Closes the editor window if it is open.
    fn close_editor(&mut self) {}
    /// True while the editor window is open (false once the user closed it).
    fn editor_open(&mut self) -> bool {
        false
    }
}

/// What an out-of-process backend can say about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackendStats {
    pub worker_pid: u32,
    pub alive: bool,
    /// Blocks for which the worker's output was not ready in time (silence in its place).
    pub underruns: u64,
    /// Blocks not sent because the worker was too far behind.
    pub saturated: u64,
    pub restarts: u32,
    /// The constant pipeline delay, in frames (already part of `latency`).
    pub delay_frames: u32,
}

/// Records where plug-in processors are destroyed, so tests can prove it never happens on the audio thread.
pub mod droplog {
    use super::*;
    /// Where one plug-in instance was destroyed.
    #[derive(Clone, Debug)]
    pub struct DropRecord {
        pub plugin: String,
        pub thread: ThreadId,
        pub thread_name: Option<String>,
    }
    static ENABLED: AtomicBool = AtomicBool::new(false);
    static LOG: OnceLock<Mutex<Vec<DropRecord>>> = OnceLock::new();
    fn log() -> &'static Mutex<Vec<DropRecord>> {
        LOG.get_or_init(|| Mutex::new(Vec::new()))
    }
    pub fn enable(on: bool) {
        ENABLED.store(on, Ordering::SeqCst);
    }
    pub fn clear() {
        if let Ok(mut g) = log().lock() {
            g.clear();
        }
    }
    pub fn entries() -> Vec<DropRecord> {
        log().lock().map(|g| g.clone()).unwrap_or_default()
    }
    pub(crate) fn record(name: &str) {
        if ENABLED.load(Ordering::Relaxed) {
            if let Ok(mut g) = log().lock() {
                let t = std::thread::current();
                g.push(DropRecord {
                    plugin: name.to_string(),
                    thread: t.id(),
                    thread_name: t.name().map(|s| s.to_string()),
                });
            }
        }
    }
}

/// The in-process implementation, for any format. Only used when the user asked for it.
pub struct LocalProcessor {
    /// Declared before `inst`: the editor is closed before the controller is terminated.
    editor: Option<yamaar_plugin_host::editor::EditorHandle>,
    inst: Box<dyn HostedInstance>,
    layout: Layout,
    name: String,
    instrument: bool,
    max_block: usize,
    in_l: Vec<f32>,
    in_r: Vec<f32>,
    ev: Vec<MidiEvent>,
    release_pending: bool,
    unmapped: u32,
}

impl LocalProcessor {
    /// Creates the instance, activates its buses and prepares it. Control thread.
    pub fn create(
        module: &Arc<Module>,
        cid: &yamaar_plugin_host::vst3::abi::Tuid,
        name: &str,
        instrument: bool,
        settings: &ProcessSettings,
    ) -> Result<LocalProcessor, String> {
        Self::create_keyed(module, cid, name, instrument, settings, false)
    }
    /// `create`, also activating the plug-in's side-chain input when `sidechain` is set and it has one
    /// ([`PluginProcessor::key_channels`] says whether it did).
    pub fn create_keyed(
        module: &Arc<Module>,
        cid: &yamaar_plugin_host::vst3::abi::Tuid,
        name: &str,
        instrument: bool,
        settings: &ProcessSettings,
        sidechain: bool,
    ) -> Result<LocalProcessor, String> {
        let inst =
            Instance::create(module, cid).map_err(|e| format!("cannot create {name}: {e}"))?;
        Self::run(Box::new(inst), name, instrument, settings, sidechain)
    }
    /// A plug-in of any format, from its bundle.
    pub fn open(
        bundle: &std::path::Path,
        cid: &yamaar_plugin_host::vst3::abi::Tuid,
        name: &str,
        instrument: bool,
        settings: &ProcessSettings,
        sidechain: bool,
    ) -> Result<LocalProcessor, String> {
        let o = open_class(bundle, cid).map_err(|e| format!("cannot create {name}: {e}"))?;
        Self::run(o.instance, name, instrument, settings, sidechain)
    }
    fn run(
        mut inst: Box<dyn HostedInstance>,
        name: &str,
        instrument: bool,
        settings: &ProcessSettings,
        sidechain: bool,
    ) -> Result<LocalProcessor, String> {
        inst.set_sidechain(sidechain);
        let layout = inst
            .prepare(settings)
            .map_err(|e| format!("cannot prepare {name}: {e}"))?;
        let max_block = settings.max_block as usize;
        Ok(LocalProcessor {
            editor: None,
            unmapped: 0,
            inst,
            layout,
            name: name.to_string(),
            instrument,
            max_block,
            in_l: vec![0.0; max_block],
            in_r: vec![0.0; max_block],
            ev: Vec::with_capacity(yamaar_engine::hosted::MAX_HOST_EVENTS + 1),
            release_pending: false,
        })
    }
}

impl Drop for LocalProcessor {
    fn drop(&mut self) {
        droplog::record(&self.name);
    }
}

impl PluginProcessor for LocalProcessor {
    fn output_events(&self) -> &[MidiEvent] {
        self.inst.output_events()
    }
    fn open_editor(&mut self, title: &str) -> Result<(), String> {
        if self.editor_open() {
            return Ok(());
        }
        self.editor = None; // a window the user closed
        let factory = self
            .inst
            .editor_source()
            .ok_or("this plug-in has no edit controller, so no editor")?;
        self.editor = Some(yamaar_plugin_host::editor::EditorHandle::open(
            factory, title,
        )?);
        Ok(())
    }
    fn close_editor(&mut self) {
        self.editor = None;
    }
    fn editor_open(&mut self) -> bool {
        self.editor.as_ref().is_some_and(|e| e.is_open())
    }
    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        transport: Transport,
        events: &[MidiEvent],
        points: &[ParamPoint],
    ) -> Result<(), String> {
        self.process_keyed(l, r, None, transport, events, points)
    }
    fn key_channels(&self) -> u32 {
        self.layout.key_channels
    }
    fn key_capable(&self) -> bool {
        self.layout.key_capable
    }
    fn process_keyed(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        key: Option<(&[f32], &[f32])>,
        transport: Transport,
        events: &[MidiEvent],
        points: &[ParamPoint],
    ) -> Result<(), String> {
        let n = l.len().min(r.len());
        if n > self.max_block {
            return Err(format!(
                "block of {n} frames exceeds the prepared maximum {}",
                self.max_block
            ));
        }
        self.in_l[..n].copy_from_slice(&l[..n]);
        self.in_r[..n].copy_from_slice(&r[..n]);
        for p in points {
            self.inst.queue_param_point(p.id, p.offset, p.value);
        }
        let evs: &[MidiEvent] = if self.release_pending {
            self.release_pending = false;
            self.ev.clear();
            self.ev.push(MidiEvent {
                offset: 0,
                channel: 0,
                kind: MidiKind::AllNotesOff,
            });
            let room = self.ev.capacity() - 1;
            self.ev.extend(events.iter().take(room).copied());
            &self.ev
        } else {
            events
        };
        let input: [&[f32]; 2] = [&self.in_l[..n], &self.in_r[..n]];
        let mut out: [&mut [f32]; 2] = [&mut l[..n], &mut r[..n]];
        let mut block = Block {
            input: &input,
            output: &mut out,
            transport,
        };
        let key_slices: [&[f32]; 2];
        let keys: &[&[f32]] = match key {
            Some((kl, kr)) if kl.len() >= n && kr.len() >= n => {
                key_slices = [&kl[..n], &kr[..n]];
                &key_slices
            }
            _ => &[],
        };
        self.inst
            .process_with_key(&mut block, evs, keys)
            .map_err(|e| format!("{e:?}"))
    }
    fn latency(&self) -> u32 {
        self.layout.latency
    }
    fn refresh_latency(&mut self) -> Option<u32> {
        let l = self.inst.refresh_latency()?;
        self.layout.latency = l;
        Some(l)
    }
    fn tail_frames(&self) -> u32 {
        self.inst.tail_samples()
    }
    fn reset(&mut self) {
        self.inst.stop_processing();
        self.release_pending = true;
    }
    fn parameters(&self) -> &[ParameterDesc] {
        self.inst.parameters()
    }
    fn get_normalized(&self, id: u32) -> Option<f64> {
        self.inst.get_normalized(id)
    }
    fn sync_controller(&mut self, id: u32, value: f64) -> Result<(), String> {
        self.inst.set_normalized(id, value)
    }
    fn value_text(&self, id: u32, normalized: f64) -> Option<String> {
        self.inst
            .value_string(id, normalized)
            .filter(|t| !t.trim().is_empty())
    }
    fn save_state(&mut self) -> Result<PluginState, String> {
        self.inst.save_state()
    }
    fn load_state(&mut self, state: &PluginState) -> Result<(), String> {
        self.inst.load_state(state)
    }
    fn param_handle(&self) -> ParamHandle {
        self.inst.param_handle()
    }
    fn take_problem(&mut self) -> bool {
        self.inst.take_problem()
    }
    fn take_dropped_events(&mut self) -> u32 {
        let s = self.inst.take_event_stats();
        self.unmapped = s.unmapped;
        s.dropped_in
    }
    fn take_unmapped_events(&mut self) -> u32 {
        std::mem::take(&mut self.unmapped)
    }
    fn sounding_notes(&self) -> usize {
        self.inst.sounding_notes()
    }
    fn is_instrument(&self) -> bool {
        self.instrument
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn isolation(&self) -> &'static str {
        "in-process (a crash in the plug-in ends the application)"
    }
    fn parameter_flushes(&self) -> u64 {
        self.inst.parameter_flushes()
    }
}
