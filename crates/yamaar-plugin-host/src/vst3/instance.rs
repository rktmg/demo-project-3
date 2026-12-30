//! A plug-in instance: the component, its audio processor and its edit controller, created from a class of a loaded module,
//! initialised with our host object, connected, and shut down in the order the interface requires.
//! CP09b step 1: creation, initialisation, controller discovery, connection, activation, shutdown. Buses, processing,
//! parameters, state and events follow in later steps.
//! Threads: everything here belongs to the thread that manages plug-ins (the original's message thread). The audio thread
//! only ever gets the processing handle of a later step.
//! Unsafe: calls through the plug-in's tables.
#![allow(unsafe_code)]

use super::abi::*;
use super::com::ComPtr;
use super::host_objects::new_host_application;
use super::module::Module;
use crate::editor::EditorSource;
use crate::hosted::{
    Block, EventStats, HostedInstance, Layout, ParamHandle, ParameterDesc, ProcessError,
    ProcessSettings,
};
use crate::midi::MidiEvent;
use crate::state::PluginState;
use std::sync::Arc;

/// Interfaces that derive from `IPluginBase` (their tables start with its members).
pub(super) trait PluginBase {}
impl PluginBase for ComponentVtbl {}
impl PluginBase for EditControllerVtbl {}

/// An object that `initialize` succeeded on; `terminate` is called when it is dropped, then the reference is released.
pub(super) struct Initialized<V: PluginBase> {
    pub(super) ptr: ComPtr<V>,
}

impl<V: PluginBase> Initialized<V> {
    fn new(ptr: ComPtr<V>, host: *mut std::ffi::c_void, what: &str) -> Result<Self, String> {
        // SAFETY: every table of a PluginBase interface starts with the PluginBaseVtbl members.
        let base = unsafe { &*(ptr.vtbl() as *const V).cast::<PluginBaseVtbl>() };
        // SAFETY: live object; `host` is our IHostApplication.
        let r = unsafe { (base.initialize)(ptr.as_ptr(), host) };
        if r != RESULT_OK {
            return Err(format!("{what}: initialize failed (result {r})"));
        }
        Ok(Initialized { ptr })
    }
}

impl<V: PluginBase> Drop for Initialized<V> {
    fn drop(&mut self) {
        // SAFETY: as in `new`; terminate is the counterpart of the successful initialize.
        unsafe {
            let base = &*(self.ptr.vtbl() as *const V).cast::<PluginBaseVtbl>();
            (base.terminate)(self.ptr.as_ptr());
        }
    }
}

enum Controller {
    /// The component also is the controller (one object, shut down with the component).
    Shared(ComPtr<EditControllerVtbl>),
    /// A class of its own, created from the controller class id and initialised separately.
    Separate(Initialized<EditControllerVtbl>),
}

impl Controller {
    fn ptr(&self) -> &ComPtr<EditControllerVtbl> {
        match self {
            Controller::Shared(p) => p,
            Controller::Separate(i) => &i.ptr,
        }
    }
}

/// What the instance is doing (the interface's lifecycle: created, initialised, active; processing comes with step 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    Initialized,
    Active,
}

pub struct Instance {
    pub(super) state: Lifecycle,
    /// The class this instance was made from (a saved state names it).
    pub(super) cid: Tuid,
    /// What `prepare` negotiated; `None` until then.
    pub(super) prepared: Option<super::prepare::Prepared>,
    /// `prepare` also activates the first auxiliary audio input (the side-chain key) when the plug-in has one.
    pub(super) want_sidechain: bool,
    /// Buffers and tables `process` uses (made by `prepare`).
    pub(super) buffers: Option<super::process::ProcessBuffers>,
    pub(super) params: Vec<super::params::ParameterDesc>,
    pub(super) shared: Arc<super::params::ParamShared>,
    /// How often `save_state` had to hand waiting parameter values to the plug-in itself (see `flush_parameters`).
    pub(super) flushes: u64,
    /// Given to the controller; kept so that it is released with the instance.
    handler: Option<ComPtr<ComponentHandlerVtbl>>,
    /// Both ends of the component <-> controller connection, when one was made.
    connection: Option<(ComPtr<ConnectionPointVtbl>, ComPtr<ConnectionPointVtbl>)>,
    // Field order is the drop order: controller (terminate), processor (release), component (terminate, release), host, module.
    controller: Option<Controller>,
    pub(super) processor: ComPtr<AudioProcessorVtbl>,
    pub(super) component: Initialized<ComponentVtbl>,
    // Owns the host-application object the plug-in was given, so it lives (and is released, in field order) after the
    // component.
    host: ComPtr<HostApplicationVtbl>,
    module: Arc<Module>,
}

// SAFETY: see `ComPtr`: one thread at a time; the module is Sync.
unsafe impl Send for Instance {}

impl Instance {
    /// Creates and initialises the plug-in class `cid` of `module`. Any failure leaves nothing behind (what was initialised
    /// is terminated, every reference released).
    pub fn create(module: &Arc<Module>, cid: &Tuid) -> Result<Instance, String> {
        let host = new_host_application();
        let component: ComPtr<ComponentVtbl> = module.create_instance(cid, &COMPONENT_IID)?;
        let component = Initialized::new(component, host.as_ptr(), "component")?;
        let processor: ComPtr<AudioProcessorVtbl> = component
            .ptr
            .query(&AUDIO_PROCESSOR_IID)
            .ok_or("the component has no audio processor interface")?;

        let (controller, connection) = Self::find_controller(module, &component.ptr, &host)?;
        let params = Self::discover_parameters(controller.as_ref().map(Controller::ptr));
        let shared = Arc::new(super::params::ParamShared::new(
            params.iter().map(|p| p.id).collect(),
        ));
        let handler = controller.as_ref().map(|c| {
            let h = super::host_objects::new_component_handler(Arc::clone(&shared));
            // SAFETY: live controller; the handler stays alive as long as this instance (the field below).
            unsafe { (c.ptr().vtbl().set_component_handler)(c.ptr().as_ptr(), h.as_ptr()) };
            h
        });
        Ok(Instance {
            state: Lifecycle::Initialized,
            cid: *cid,
            prepared: None,
            want_sidechain: false,
            buffers: None,
            params,
            shared,
            flushes: 0,
            handler,
            connection,
            controller,
            processor,
            component,
            host,
            module: Arc::clone(module),
        })
    }

    // The result type (controller, connection-point pair) is spelled out once here; an alias would hide the COM types.
    #[allow(clippy::type_complexity)]
    fn find_controller(
        module: &Module,
        component: &ComPtr<ComponentVtbl>,
        host: &ComPtr<HostApplicationVtbl>,
    ) -> Result<
        (
            Option<Controller>,
            Option<(ComPtr<ConnectionPointVtbl>, ComPtr<ConnectionPointVtbl>)>,
        ),
        String,
    > {
        if let Some(c) = component.query::<EditControllerVtbl>(&EDIT_CONTROLLER_IID) {
            return Ok((Some(Controller::Shared(c)), None));
        }
        let mut cid: Tuid = [0; 16];
        // SAFETY: live component; `cid` has the 16 bytes of a TUID.
        let r = unsafe {
            (component.vtbl().get_controller_class_id)(component.as_ptr(), cid.as_mut_ptr())
        };
        if r != RESULT_OK {
            return Ok((None, None)); // a plug-in without a controller: no parameters, no editor
        }
        // `cid` came from the plug-in itself, in its own byte order
        let obj: ComPtr<EditControllerVtbl> =
            module.create_instance(&canonical(&cid), &EDIT_CONTROLLER_IID)?;
        let ctrl = Initialized::new(obj, host.as_ptr(), "controller")?;
        let connection = match (
            component.query::<ConnectionPointVtbl>(&CONNECTION_POINT_IID),
            ctrl.ptr.query::<ConnectionPointVtbl>(&CONNECTION_POINT_IID),
        ) {
            (Some(a), Some(b)) => {
                // SAFETY: live objects; each is handed the other.
                let ra = unsafe { (a.vtbl().connect)(a.as_ptr(), b.as_ptr()) };
                let rb = unsafe { (b.vtbl().connect)(b.as_ptr(), a.as_ptr()) };
                (ra == RESULT_OK && rb == RESULT_OK).then_some((a, b))
            }
            _ => None,
        };
        Ok((Some(Controller::Separate(ctrl)), connection))
    }

    pub fn state(&self) -> Lifecycle {
        self.state
    }
    pub fn is_active(&self) -> bool {
        self.state == Lifecycle::Active
    }
    /// Asks the controller's `IMidiMapping` (when it has one) which parameter each MIDI controller drives, for the 16 channels
    /// on bus 0. Control thread, at `prepare`. A plug-in without the interface, or a controller it does not map, gives
    /// `u32::MAX` (the host then counts the event as unmapped; it never guesses a mapping).
    pub(super) fn read_midi_mapping(&self) -> Box<[u32]> {
        let Some(c) = self.controller.as_ref() else {
            return Box::new([]);
        };
        let Some(m) = c.ptr().query::<MidiMappingVtbl>(&MIDI_MAPPING_IID) else {
            return Box::new([]);
        };
        let mut map = vec![u32::MAX; 16 * MIDI_CONTROLLERS];
        for ch in 0..16usize {
            for ctrl in 0..MIDI_CONTROLLERS {
                let mut id = 0u32;
                // SAFETY: live `IMidiMapping` of the controller (`m` holds a reference); `id` is a valid out pointer.
                let r = unsafe {
                    (m.vtbl().get_midi_controller_assignment)(
                        m.as_ptr(),
                        0,
                        ch as i16,
                        ctrl as i16,
                        &mut id,
                    )
                };
                if r == RESULT_OK {
                    if let Some(pos) = self.shared.position_of(id) {
                        map[ch * MIDI_CONTROLLERS + ctrl] = pos as u32;
                    }
                }
            }
        }
        map.into_boxed_slice()
    }

    /// True when the plug-in has an edit controller (parameters, editor).
    pub fn has_controller(&self) -> bool {
        self.controller.is_some()
    }
    /// True when the controller is a separate object from the component.
    pub fn has_separate_controller(&self) -> bool {
        matches!(self.controller, Some(Controller::Separate(_)))
    }
    /// Asks `prepare` to activate the plug-in's first auxiliary audio input (its side-chain key). Takes effect at the next
    /// `prepare`; the answer is `prepared().key_channels()` (0 = the plug-in has no such input, or the host did not ask).
    pub fn set_sidechain(&mut self, on: bool) {
        self.want_sidechain = on;
    }
    /// What `prepare` negotiated, while the instance is prepared.
    pub fn prepared(&self) -> Option<&super::prepare::Prepared> {
        self.prepared.as_ref()
    }
    /// True when component and controller were connected with `IConnectionPoint`.
    pub fn is_connected(&self) -> bool {
        self.connection.is_some()
    }
    pub fn module(&self) -> &Arc<Module> {
        &self.module
    }

    /// `setActive`. Public code goes through `prepare` / `unprepare` (setupProcessing must come before activation).
    pub(super) fn set_active(&mut self, on: bool) -> Result<(), String> {
        if on == self.is_active() {
            return Ok(());
        }
        // SAFETY: live component.
        let r = unsafe {
            (self.component.ptr.vtbl().set_active)(self.component.ptr.as_ptr(), on as TBool)
        };
        if r != RESULT_OK {
            return Err(format!("setActive({on}) failed (result {r})"));
        }
        self.state = if on {
            Lifecycle::Active
        } else {
            Lifecycle::Initialized
        };
        Ok(())
    }

    // Accessor for the audio-processor interface; not called inside this crate today.
    #[allow(dead_code)]
    pub(crate) fn processor(&self) -> &ComPtr<AudioProcessorVtbl> {
        &self.processor
    }
    pub(super) fn controller_ptr(&self) -> Option<&ComPtr<EditControllerVtbl>> {
        self.controller.as_ref().map(Controller::ptr)
    }
    // Accessor for the host-application object handed to the plug-in; not called inside this crate today.
    #[allow(dead_code)]
    pub(crate) fn host(&self) -> &ComPtr<HostApplicationVtbl> {
        &self.host
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // The interface's order: stop, deactivate, disconnect, then the fields drop (controller, component terminate).
        self.stop_processing();
        let _ = self.set_active(false);
        if let (Some(c), Some(_)) = (self.controller.as_ref(), self.handler.as_ref()) {
            // SAFETY: live controller; the interface asks the host to take its handler back before shutdown.
            unsafe {
                (c.ptr().vtbl().set_component_handler)(c.ptr().as_ptr(), std::ptr::null_mut())
            };
        }
        if let Some((a, b)) = self.connection.take() {
            // SAFETY: live objects.
            unsafe {
                (a.vtbl().disconnect)(a.as_ptr(), b.as_ptr());
                (b.vtbl().disconnect)(b.as_ptr(), a.as_ptr());
            }
        }
    }
}

/// The format-neutral face of a VST3 instance.
impl HostedInstance for Instance {
    fn set_sidechain(&mut self, on: bool) {
        Instance::set_sidechain(self, on)
    }
    fn prepare(&mut self, s: &ProcessSettings) -> Result<Layout, String> {
        let p = Instance::prepare(self, s)?;
        Ok(Layout {
            in_channels: p.main_in_channels(),
            out_channels: p.main_out_channels(),
            key_channels: p.key_channels(),
            key_capable: p.key_capable(),
            takes_events: p.event_inputs > 0,
            latency: p.latency,
        })
    }
    fn unprepare(&mut self) -> Result<(), String> {
        Instance::unprepare(self)
    }
    fn parameters(&self) -> &[ParameterDesc] {
        Instance::parameters(self)
    }
    fn param_handle(&self) -> ParamHandle {
        Instance::param_handle(self)
    }
    fn get_normalized(&self, id: u32) -> Option<f64> {
        Instance::get_normalized(self, id)
    }
    fn set_normalized(&mut self, id: u32, value: f64) -> Result<(), String> {
        Instance::set_normalized(self, id, value)
    }
    fn value_string(&self, id: u32, normalized: f64) -> Option<String> {
        Instance::value_string(self, id, normalized)
    }
    fn queue_param_point(&mut self, id: u32, offset: u32, normalized: f64) -> bool {
        Instance::queue_param_point(self, id, offset, normalized)
    }
    fn process_with_key(
        &mut self,
        block: &mut Block<'_, '_>,
        events: &[MidiEvent],
        key: &[&[f32]],
    ) -> Result<(), ProcessError> {
        Instance::process_with_key(self, block, events, key)
    }
    fn output_events(&self) -> &[MidiEvent] {
        Instance::output_events(self)
    }
    fn stop_processing(&mut self) {
        Instance::stop_processing(self)
    }
    fn save_state(&mut self) -> Result<PluginState, String> {
        Instance::save_state(self)
    }
    fn load_state(&mut self, s: &PluginState) -> Result<(), String> {
        Instance::load_state(self, s)
    }
    fn refresh_latency(&mut self) -> Option<u32> {
        Instance::refresh_latency(self)
    }
    fn tail_samples(&self) -> u32 {
        Instance::tail_samples(self)
    }
    fn parameter_flushes(&self) -> u64 {
        Instance::parameter_flushes(self)
    }
    fn take_problem(&mut self) -> bool {
        Instance::take_problem(self)
    }
    fn take_event_stats(&mut self) -> EventStats {
        Instance::take_event_stats(self)
    }
    fn sounding_notes(&self) -> usize {
        Instance::sounding_notes(self)
    }
    fn editor_source(&self) -> Option<Box<dyn EditorSource>> {
        self.editor_factory().map(|f| Box::new(f) as _)
    }
}
