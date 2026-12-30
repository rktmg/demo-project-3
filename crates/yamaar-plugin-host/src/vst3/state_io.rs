//! CP09b step 5: saving and loading a plug-in's state through `IBStream` (component `getState`/`setState`, controller
//! `setComponentState`/`getState`/`setState`). Control-thread work: it needs `&mut Instance`, so it cannot overlap `process`.
//! Unsafe: calls through the plug-in's tables.
#![allow(unsafe_code)]

use super::abi::*;
use super::instance::Instance;
use super::stream::{new_stream, stream_bytes};
use crate::state::PluginState;

impl Instance {
    /// The class this instance was created from.
    pub fn class_id(&self) -> &Tuid {
        &self.cid
    }

    /// Asks the plug-in for its state. A plug-in that has no state (`kNotImplemented`) gives an empty one; any other
    /// failure is an error. Nothing is stored in the instance.
    pub fn save_state(&mut self) -> Result<PluginState, String> {
        self.flush_parameters()?;
        let stream = new_stream(Vec::new());
        // SAFETY: live component; the stream is a live IBStream owned here.
        let r = unsafe {
            (self.component.ptr.vtbl().get_state)(self.component.ptr.as_ptr(), stream.as_ptr())
        };
        let component = match r {
            RESULT_OK => stream_bytes(&stream),
            NOT_IMPLEMENTED => Vec::new(),
            r => return Err(format!("component getState failed (result {r})")),
        };
        let controller = match self.controller_ptr() {
            None => None,
            Some(c) => {
                let s = new_stream(Vec::new());
                // SAFETY: live controller, live stream.
                let r = unsafe { (c.vtbl().get_state)(c.as_ptr(), s.as_ptr()) };
                match r {
                    RESULT_OK => Some(stream_bytes(&s)),
                    NOT_IMPLEMENTED | RESULT_FALSE => None,
                    r => return Err(format!("controller getState failed (result {r})")),
                }
            }
        };
        Ok(PluginState {
            class_id: self.cid,
            component,
            controller,
        })
    }

    /// Gives a saved state back to the plug-in: component `setState`, then the controller's `setComponentState` (so its
    /// copies of the parameters follow) and `setState`. Refused when the state belongs to another class. A plug-in that
    /// rejects part of it leaves the instance in whatever state it chose; the error says which step failed.
    pub fn load_state(&mut self, state: &PluginState) -> Result<(), String> {
        if state.class_id != self.cid {
            return Err("the saved settings belong to a different plug-in".into());
        }
        if !state.component.is_empty() {
            let s = new_stream(state.component.clone());
            // SAFETY: live component, live stream.
            let r = unsafe {
                (self.component.ptr.vtbl().set_state)(self.component.ptr.as_ptr(), s.as_ptr())
            };
            if r != RESULT_OK && !is_blank(&state.component) {
                return Err(format!("component setState failed (result {r})"));
            }
        }
        if let Some(c) = self.controller_ptr() {
            if !state.component.is_empty() {
                let s = new_stream(state.component.clone());
                // SAFETY: live controller, live stream.
                let r = unsafe { (c.vtbl().set_component_state)(c.as_ptr(), s.as_ptr()) };
                if r != RESULT_OK && r != NOT_IMPLEMENTED && !is_blank(&state.component) {
                    return Err(format!("controller setComponentState failed (result {r})"));
                }
            }
            if let Some(bytes) = &state.controller {
                let s = new_stream(bytes.clone());
                // SAFETY: live controller, live stream.
                let r = unsafe { (c.vtbl().set_state)(c.as_ptr(), s.as_ptr()) };
                if r != RESULT_OK {
                    return Err(format!("controller setState failed (result {r})"));
                }
            }
        }
        self.shared.discard_pending_to_plugin();
        self.refresh_latency();
        Ok(())
    }
}

/// A component state of exactly one zero byte: what DPF plug-ins with nothing to save write, and then refuse to read back
/// (they assert that more than zero bytes follow the terminator). It carries no setting, so a refusal of it loses nothing.
/// Any other refused state is still an error.
fn is_blank(component: &[u8]) -> bool {
    component == [0]
}
