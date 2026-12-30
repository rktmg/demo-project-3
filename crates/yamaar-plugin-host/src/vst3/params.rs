//! CP09b step 4: parameters. Discovery through the edit controller, value conversion, and the two lock-free lanes between the
//! threads:
//!   * host -> processor ("to plug-in"): `ParamSender::set_normalized` (any thread) or `Instance::set_normalized` (control
//!     thread, which also tells the controller). The newest value per parameter wins; `process` turns what is pending into
//!     `IParameterChanges`. Explicit points (`Instance::queue_param_point`, the hook for sample-accurate automation) go
//!     first; for a parameter that has such points this block, a pending value is dropped (automation wins).
//!   * plug-in -> host: the plug-in calls our `IComponentHandler::performEdit` (from its editor, any thread) and may write
//!     output parameter changes during `process`; the newest value per parameter is kept for `poll_plugin_edits`.
//!     `performEdit` also feeds the processor, as the interface's flow requires.
//!
//! Slots are atomics indexed by parameter position; ids map to positions through a table that never changes after discovery,
//! so nothing here allocates or locks after `Instance::create`.
//! Unsafe: calls through the controller's table.
#![allow(unsafe_code)]

use super::abi::*;
use super::instance::Instance;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

/// Parameter descriptions are read for at most this many parameters (queues for process are made for the same).
pub const MAX_PARAMETERS: usize = 4096;

#[derive(Clone, Debug, PartialEq)]
pub struct ParameterDesc {
    /// The plug-in's stable id (what saved automation and state refer to).
    pub id: u32,
    pub title: String,
    pub short_title: String,
    pub units: String,
    /// 0 = continuous; n = n+1 discrete values (1 = a switch).
    pub step_count: i32,
    pub default_normalized: f64,
    pub flags: i32,
}

impl ParameterDesc {
    pub fn can_automate(&self) -> bool {
        self.flags & PARAM_CAN_AUTOMATE != 0 && !self.read_only()
    }
    pub fn read_only(&self) -> bool {
        self.flags & PARAM_IS_READ_ONLY != 0
    }
    /// The plug-in's own bypass switch (the host's bypass is used instead; see the original's `editableParameters`).
    pub fn is_bypass(&self) -> bool {
        self.flags & PARAM_IS_BYPASS != 0
    }
    pub fn is_program_change(&self) -> bool {
        self.flags & PARAM_IS_PROGRAM_CHANGE != 0
    }
}

struct Slot {
    value: AtomicU64,
    pending: AtomicBool,
}

impl Slot {
    fn new() -> Slot {
        Slot {
            value: AtomicU64::new(0),
            pending: AtomicBool::new(false),
        }
    }
    fn post(&self, v: f64) {
        self.value.store(v.to_bits(), Ordering::Relaxed);
        self.pending.store(true, Ordering::Release);
    }
    fn take(&self) -> Option<f64> {
        self.pending
            .swap(false, Ordering::Acquire)
            .then(|| f64::from_bits(self.value.load(Ordering::Relaxed)))
    }
}

/// The state the threads share (see the module comment).
pub struct ParamShared {
    /// `(id, position)` sorted by id.
    by_id: Box<[(u32, u32)]>,
    ids: Box<[u32]>,
    to_plugin: Box<[Slot]>,
    from_plugin: Box<[Slot]>,
    any_to_plugin: AtomicBool,
    any_from_plugin: AtomicBool,
    restart: AtomicU32,
}

impl ParamShared {
    pub(crate) fn new(ids: Vec<u32>) -> ParamShared {
        let mut by_id: Vec<(u32, u32)> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, i as u32))
            .collect();
        by_id.sort_unstable();
        by_id.dedup_by_key(|e| e.0);
        ParamShared {
            by_id: by_id.into_boxed_slice(),
            to_plugin: ids.iter().map(|_| Slot::new()).collect(),
            from_plugin: ids.iter().map(|_| Slot::new()).collect(),
            ids: ids.into_boxed_slice(),
            any_to_plugin: AtomicBool::new(false),
            any_from_plugin: AtomicBool::new(false),
            restart: AtomicU32::new(0),
        }
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
    pub fn id_at(&self, position: usize) -> u32 {
        self.ids[position]
    }
    /// Position of a parameter id (binary search, no allocation).
    pub fn position_of(&self, id: u32) -> Option<usize> {
        self.by_id
            .binary_search_by_key(&id, |e| e.0)
            .ok()
            .map(|i| self.by_id[i].1 as usize)
    }

    pub(crate) fn post_to_plugin(&self, position: usize, v: f64) {
        self.to_plugin[position].post(v);
        self.any_to_plugin.store(true, Ordering::Release);
    }
    pub(crate) fn post_from_plugin(&self, position: usize, v: f64) {
        self.from_plugin[position].post(v);
        self.any_from_plugin.store(true, Ordering::Release);
    }
    /// Audio thread: every pending host value, once. Cheap when nothing is pending.
    pub(crate) fn has_pending_to_plugin(&self) -> bool {
        self.any_to_plugin.load(Ordering::Acquire)
    }
    pub(crate) fn drain_to_plugin(&self, mut f: impl FnMut(usize, f64)) {
        if self.any_to_plugin.swap(false, Ordering::Acquire) {
            for (i, s) in self.to_plugin.iter().enumerate() {
                if let Some(v) = s.take() {
                    f(i, v);
                }
            }
        }
    }
    pub(crate) fn drain_from_plugin(&self, mut f: impl FnMut(usize, f64)) {
        if self.any_from_plugin.swap(false, Ordering::Acquire) {
            for (i, s) in self.from_plugin.iter().enumerate() {
                if let Some(v) = s.take() {
                    f(i, v);
                }
            }
        }
    }
    /// Forgets values posted by the host that the plug-in has not taken yet (after its state was replaced, an older
    /// pending value must not overwrite what was just loaded). Control side, with no `process` running.
    pub(crate) fn discard_pending_to_plugin(&self) {
        self.any_to_plugin.store(false, Ordering::Release);
        for s in self.to_plugin.iter() {
            let _ = s.take();
        }
    }
    pub(crate) fn add_restart(&self, flags: i32) {
        self.restart.fetch_or(flags as u32, Ordering::AcqRel);
    }
}

/// Sends parameter values to the processor from any thread (a UI, a MIDI controller, an automation reader). It does not
/// tell the controller; `Instance::set_normalized` does both.
#[derive(Clone)]
pub struct ParamSender(Arc<ParamShared>);

impl ParamSender {
    /// `false` for an unknown id or a value that is not a number. Values are limited to 0..=1.
    pub fn set_normalized(&self, id: u32, value: f64) -> bool {
        match (self.0.position_of(id), value.is_nan()) {
            (Some(p), false) => {
                self.0.post_to_plugin(p, value.clamp(0.0, 1.0));
                true
            }
            _ => false,
        }
    }
}

/// A cloneable handle on the lock-free parameter mailboxes of one instance. It lets the control side read plug-in
/// edits and restart requests (latency changed, ...) and post values **without touching the `Instance`**, so it is safe
/// to use while the audio thread owns the instance for `process`.
#[derive(Clone)]
pub struct ParamHandle(pub(crate) Arc<ParamShared>);

impl ParamHandle {
    pub fn set_normalized(&self, id: u32, value: f64) -> bool {
        ParamSender(Arc::clone(&self.0)).set_normalized(id, value)
    }
    /// Calls `f(id, normalized)` for every value the plug-in changed since the last call (newest of each).
    pub fn poll_plugin_edits(&self, mut f: impl FnMut(u32, f64)) {
        self.0.drain_from_plugin(|i, v| f(self.0.id_at(i), v));
    }
    /// True while the host has posted values the plug-in has not taken yet. Readable from any thread without the instance.
    pub fn has_pending(&self) -> bool {
        self.0.has_pending_to_plugin()
    }
    /// `restartComponent` flags raised by the plug-in, cleared by the call.
    pub fn take_restart_flags(&self) -> u32 {
        self.0.restart.swap(0, Ordering::AcqRel)
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// CP09f: the engine side of an out-of-process plug-in has no `Instance`, but the rest of the host talks to a
/// [`ParamHandle`]. `detached` makes a handle whose mailboxes are served by a [`ParamBridge`] (which moves the values over the
/// process boundary) instead of by an in-process plug-in. Safe code only.
pub struct ParamBridge(Arc<ParamShared>);

impl ParamHandle {
    pub fn detached(ids: Vec<u32>) -> (ParamHandle, ParamBridge) {
        let s = Arc::new(ParamShared::new(ids));
        (ParamHandle(Arc::clone(&s)), ParamBridge(s))
    }
}

impl ParamBridge {
    /// Audio thread: every value the host posted since the last call, as `(id, normalized)`.
    pub fn drain_to_plugin(&self, mut f: impl FnMut(u32, f64)) {
        self.0.drain_to_plugin(|i, v| f(self.0.id_at(i), v));
    }
    /// Records a value the remote plug-in changed (what `performEdit` does in-process). `false` for an unknown id.
    pub fn post_from_plugin(&self, id: u32, v: f64) -> bool {
        match self.0.position_of(id) {
            Some(p) => {
                self.0.post_from_plugin(p, v);
                true
            }
            None => false,
        }
    }
    pub fn add_restart(&self, flags: i32) {
        self.0.add_restart(flags);
    }
}

impl ParameterDesc {
    /// One line of text (tab separated, no tabs or line breaks inside the strings) for handing the list to another process.
    pub fn encode_line(&self) -> String {
        let c = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.id,
            c(&self.title),
            c(&self.short_title),
            c(&self.units),
            self.step_count,
            self.default_normalized.to_bits(),
            self.flags
        )
    }
    pub fn decode_line(line: &str) -> Option<ParameterDesc> {
        let mut it = line.split('\t');
        Some(ParameterDesc {
            id: it.next()?.parse().ok()?,
            title: it.next()?.to_string(),
            short_title: it.next()?.to_string(),
            units: it.next()?.to_string(),
            step_count: it.next()?.parse().ok()?,
            default_normalized: f64::from_bits(it.next()?.parse().ok()?),
            flags: it.next()?.parse().ok()?,
        })
    }
}

fn read_text(s: &String128) -> String {
    text16(s)
}

impl Instance {
    /// Reads the parameter list from the controller (called once by `create`).
    pub(crate) fn discover_parameters(
        controller: Option<&super::com::ComPtr<EditControllerVtbl>>,
    ) -> Vec<ParameterDesc> {
        let Some(c) = controller else {
            return Vec::new();
        };
        // SAFETY: live controller.
        let n =
            unsafe { (c.vtbl().get_parameter_count)(c.as_ptr()) }.clamp(0, MAX_PARAMETERS as i32);
        let mut v = Vec::new();
        for i in 0..n {
            // SAFETY: ParameterInfo is plain data; the plug-in fills it on kResultOk.
            let mut info: ParameterInfo = unsafe { std::mem::zeroed() };
            let r = unsafe {
                (c.vtbl().get_parameter_info)(
                    c.as_ptr(),
                    i,
                    (&mut info as *mut ParameterInfo).cast(),
                )
            };
            if r != RESULT_OK || v.iter().any(|p: &ParameterDesc| p.id == info.id) {
                continue; // a repeated id would make the id -> position table ambiguous
            }
            v.push(ParameterDesc {
                id: info.id,
                title: read_text(&info.title),
                short_title: read_text(&info.short_title),
                units: read_text(&info.units),
                step_count: info.step_count,
                default_normalized: info.default_normalized.clamp(0.0, 1.0),
                flags: info.flags,
            });
        }
        v
    }

    pub fn parameters(&self) -> &[ParameterDesc] {
        &self.params
    }
    pub fn parameter(&self, id: u32) -> Option<&ParameterDesc> {
        self.params.iter().find(|p| p.id == id)
    }
    /// Handle for plug-in edits / restart flags that does not borrow the instance (see [`ParamHandle`]).
    pub fn param_handle(&self) -> ParamHandle {
        ParamHandle(Arc::clone(&self.shared))
    }
    pub fn param_sender(&self) -> ParamSender {
        ParamSender(Arc::clone(&self.shared))
    }

    fn controller_call<T>(
        &self,
        id: u32,
        f: impl FnOnce(&EditControllerVtbl, *mut std::ffi::c_void) -> T,
    ) -> Option<T> {
        self.parameter(id)?;
        let c = self.controller_ptr()?;
        Some(f(c.vtbl(), c.as_ptr()))
    }

    /// The controller's current value (0..1).
    pub fn get_normalized(&self, id: u32) -> Option<f64> {
        // SAFETY: live controller.
        self.controller_call(id, |t, p| unsafe { (t.get_param_normalized)(p, id) })
    }
    /// Control thread: sets the value on the controller and passes it to the processor.
    pub fn set_normalized(&mut self, id: u32, value: f64) -> Result<(), String> {
        if value.is_nan() {
            return Err("the value is not a number".into());
        }
        let v = value.clamp(0.0, 1.0);
        // SAFETY: live controller.
        let r = self
            .controller_call(id, |t, p| unsafe { (t.set_param_normalized)(p, id, v) })
            .ok_or_else(|| format!("no parameter {id}"))?;
        if r != RESULT_OK {
            return Err(format!("setParamNormalized failed (result {r})"));
        }
        self.param_sender().set_normalized(id, v);
        Ok(())
    }
    pub fn normalized_to_plain(&self, id: u32, normalized: f64) -> Option<f64> {
        // SAFETY: live controller.
        self.controller_call(id, |t, p| unsafe {
            (t.normalized_param_to_plain)(p, id, normalized)
        })
    }
    pub fn plain_to_normalized(&self, id: u32, plain: f64) -> Option<f64> {
        // SAFETY: live controller.
        self.controller_call(id, |t, p| unsafe {
            (t.plain_param_to_normalized)(p, id, plain)
        })
    }
    /// The plug-in's text for a value ("-6.0 dB").
    pub fn value_string(&self, id: u32, normalized: f64) -> Option<String> {
        let mut buf: String128 = [0; 128];
        // SAFETY: live controller; String128 out buffer.
        let r = self.controller_call(id, |t, p| unsafe {
            (t.get_param_string_by_value)(p, id, normalized, buf.as_mut_ptr())
        })?;
        (r == RESULT_OK).then(|| text16(&buf))
    }

    /// Control thread: calls `f(id, normalized)` for every parameter the plug-in changed since the last call (its editor, or
    /// output parameters written during processing); the newest value of each.
    pub fn poll_plugin_edits(&self, mut f: impl FnMut(u32, f64)) {
        self.shared
            .drain_from_plugin(|i, v| f(self.shared.id_at(i), v));
    }
    /// `restartComponent` flags the plug-in raised (`RESTART_*`), cleared by the call. The caller decides what to refresh
    /// (e.g. `RESTART_LATENCY_CHANGED` -> `refresh_latency`).
    pub fn take_restart_flags(&self) -> u32 {
        self.shared.restart.swap(0, Ordering::AcqRel)
    }
}
