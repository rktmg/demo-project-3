//! One persistent plug-in instance and the rules for sharing it between the control thread and the audio thread.
//!
//! OWNERSHIP / QUIESCENCE PROTOCOL (phase A)
//! * The instance lives in `Mutex<Option<Box<dyn PluginProcessor>>>`.
//! * The audio thread only ever `try_lock`s. If the control thread holds the lock (saving state, refreshing latency,
//!   installing or removing) the block is passed through dry (effect) or silent (instrument) and `busy_skips` is counted:
//!   the host never assumes `getState` and `process` may overlap, and the audio thread never waits.
//! * An out-of-process plug-in has a control side of its own ([`PluginEntry::with_control`]): saving, reading a value, opening
//!   the editor or watching the worker never takes the instance away from the audio thread.
//! * In-process every control operation that needs `&mut Instance` takes the lock (blocking). Parameter edits and plug-in
//!   notifications use the lock-free [`ParamHandle`] in both cases.
//! * Removal is `Option::take` on the control thread; the audio thread then sees `None`. The instance is dropped where the
//!   control thread dropped it. If the last `Arc<PluginEntry>` is somehow released on the audio thread while an instance is
//!   still inside, the instance is handed to the reaper thread instead of being destroyed there.

use crate::processor::PluginProcessor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
use yamaar_engine::probe::MemoryCell;
use yamaar_plugin_host::vst3::abi::Tuid;
use yamaar_plugin_host::vst3::params::{ParamHandle, ParameterDesc};

/// `(track id, effect id)` — stable across renderer rebuilds and project edits.
pub type Key = (i64, i64);

/// After this many blocks in a row that failed, the instance is taken out of the signal path until reactivated.
pub const MAX_CONSECUTIVE_ERRORS: u32 = 16;

#[derive(Default)]
pub struct Status {
    pub blocks: AtomicU64,
    /// Blocks passed dry/silent because the control side held the instance.
    pub busy_skips: AtomicU64,
    /// Blocks the plug-in failed (error, panic, NaN / infinity).
    pub errors: AtomicU64,
    pub dropped_events: AtomicU64,
    /// Controller / pressure events the plug-in has no mapping for (dropped).
    pub unmapped_events: AtomicU64,
    pub consecutive_errors: AtomicU32,
    /// Out of the signal path until [`crate::PluginRegistry::reactivate`].
    pub faulted: AtomicBool,
    /// Taken out of the chain, it has rung out: the control thread may release it.
    pub tail_done: AtomicBool,
    /// Latency the mixer was told (frames).
    pub latency: AtomicU32,
    /// Tail the plug-in reports (frames), read where the latency is: asking it then would hold the audio thread off.
    pub tail: AtomicU32,
    /// The audio side is done with what an instance in this process holds: the control thread is to clear it. Until then it
    /// is not run.
    pub clear_due: AtomicBool,
    /// Messages for the faulted / skipped counters were already issued.
    pub(crate) reported_fault: AtomicBool,
    pub(crate) reported_skips: AtomicU64,
    /// Service passes left in which to re-read the latency: a parameter changed, and some plug-ins change their latency with it without saying so (the audio thread applies the value a block later, so one pass is not enough).
    pub(crate) latency_watch: AtomicU32,
    /// How long the instance remembers its input, once measured (instances made for a new order only).
    pub memory: MemoryCell,
}

#[derive(Clone, Debug)]
pub struct EntryInfo {
    pub class_id: Tuid,
    pub name: String,
    pub identifier: String,
    pub manufacturer: String,
    pub instrument: bool,
    pub bundle: PathBuf,
    pub sample_rate: u32,
    pub offline: bool,
    /// The side-chain input was asked for when this instance was made (the project effect had a key source).
    pub key_requested: bool,
    /// Channels of the side-chain input the plug-in activated; 0 = it has none (or none was asked for).
    pub key_channels: u32,
    /// The plug-in has a side-chain input (so the UI can offer to choose its key), active or not.
    pub key_capable: bool,
}

pub struct PluginEntry {
    pub key: Key,
    pub info: EntryInfo,
    pub(crate) proc: Mutex<Option<Box<dyn PluginProcessor>>>,
    /// The control side of an out-of-process backend; `None` in-process and once the instance is removed.
    control: Mutex<Option<Box<dyn PluginProcessor>>>,
    pub handle: ParamHandle,
    /// Parameter list captured at creation (control-side queries need no lock).
    pub params: Vec<ParameterDesc>,
    pub status: Status,
    pub(crate) epoch: AtomicU64,
    /// The bundle was replaced on disk (or its instance has to be made anew for another reason): the next renderer build
    /// makes a new instance with the same settings before this one is let go.
    pub(crate) replace: AtomicBool,
    /// Its place in its chain changes: the next renderer build makes a second instance with its settings, which is warmed
    /// beside this one (see [`yamaar_engine::Renderer::mark_warm`]).
    pub(crate) renew: AtomicBool,
    /// The instance this one is warming beside: it is heard until then, so a setting goes to both.
    pub(crate) heard: Mutex<std::sync::Weak<PluginEntry>>,
    /// This instance counts in the scan list's `in use` mark (cleared exactly once).
    pub(crate) marked: AtomicBool,
    /// Something the user or the plug-in changed is not in the project yet.
    pub(crate) touched: AtomicBool,
    /// The files this instance was loaded from, as the scan list described them.
    pub(crate) loaded: Option<yamaar_plugin_sandbox::store::Fingerprint>,
    /// Which project it belongs to (`PluginRegistry::new_project`).
    pub(crate) generation: u64,
    installed: AtomicBool,
}

impl PluginEntry {
    pub fn new(key: Key, info: EntryInfo, p: Box<dyn PluginProcessor>) -> PluginEntry {
        let handle = p.param_handle();
        let params = p.parameters().to_vec();
        let lat = p.latency();
        let control = p.control();
        let tail = p.tail_frames();
        let e = PluginEntry {
            key,
            info,
            handle,
            params,
            proc: Mutex::new(Some(p)),
            control: Mutex::new(control),
            status: Status::default(),
            epoch: AtomicU64::new(0),
            replace: AtomicBool::new(false),
            renew: AtomicBool::new(false),
            heard: Mutex::new(std::sync::Weak::new()),
            marked: AtomicBool::new(false),
            touched: AtomicBool::new(false),
            loaded: None,
            generation: 0,
            installed: AtomicBool::new(true),
        };
        e.status.latency.store(lat, Ordering::Relaxed);
        e.status.tail.store(tail, Ordering::Relaxed);
        e
    }

    /// Control thread: runs `f` on the instance while the audio thread is held off. `None` once removed.
    pub fn with_processor<R>(&self, f: impl FnOnce(&mut dyn PluginProcessor) -> R) -> Option<R> {
        let mut g = self.proc.lock().unwrap_or_else(|e| e.into_inner());
        g.as_mut().map(|p| f(p.as_mut()))
    }

    /// Control thread: runs `f` on the side of the plug-in that control work belongs to. Out of process that is the control
    /// half, and the audio thread goes on processing; in-process it is the instance itself, held off for the time. `None`
    /// once removed.
    pub fn with_control<R>(&self, f: impl FnOnce(&mut dyn PluginProcessor) -> R) -> Option<R> {
        {
            let mut c = self.control.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(c) = c.as_mut() {
                return Some(f(c.as_mut()));
            }
        }
        self.with_processor(f)
    }

    /// Control thread: takes the instance out (the audio side then passes audio through). The caller drops it.
    pub fn take_processor(&self) -> Option<Box<dyn PluginProcessor>> {
        self.installed.store(false, Ordering::SeqCst);
        *self.control.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.proc.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    /// Control thread: clears what the instance holds, if the audio side asked for that.
    pub(crate) fn clear_if_due(&self) {
        if self.status.clear_due.load(Ordering::Acquire) {
            self.with_processor(|p| p.reset());
            self.status.clear_due.store(false, Ordering::Release);
        }
    }

    /// Never takes the instance from the audio thread: this is asked for every insert on every screen refresh.
    pub fn is_installed(&self) -> bool {
        self.installed.load(Ordering::SeqCst)
    }

    /// Whether control work goes on beside the audio (out of process).
    pub(crate) fn has_control(&self) -> bool {
        self.control
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    pub fn is_faulted(&self) -> bool {
        self.status.faulted.load(Ordering::Relaxed)
    }
}

impl Drop for PluginEntry {
    fn drop(&mut self) {
        let slot = self.proc.get_mut().unwrap_or_else(|e| e.into_inner());
        if let Some(p) = slot.take() {
            // Never destroy plug-in code on a thread that may be the audio thread: hand it to the reaper if there is one.
            match (self.info.offline, reaper().get()) {
                // an offline instance is never touched by the audio thread: it is destroyed right here
                (false, Some(tx)) => {
                    if let Err(e) = tx.send(p) {
                        drop(e.0);
                    }
                }
                _ => drop(p),
            }
        }
    }
}

fn reaper() -> &'static OnceLock<Sender<Box<dyn PluginProcessor>>> {
    static R: OnceLock<Sender<Box<dyn PluginProcessor>>> = OnceLock::new();
    &R
}

/// Starts the reaper thread (idempotent). Called when a registry is created, never from the audio thread.
pub fn start_reaper() {
    reaper().get_or_init(|| {
        let (tx, rx) = channel::<Box<dyn PluginProcessor>>();
        let _ = std::thread::Builder::new()
            .name("yamaar-plugin-reaper".into())
            .spawn(move || {
                while let Ok(p) = rx.recv() {
                    drop(p);
                }
            });
        tx
    });
}
