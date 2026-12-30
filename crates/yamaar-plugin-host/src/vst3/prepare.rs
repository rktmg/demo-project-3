//! CP09b step 2: from an initialised instance to one that is ready to process: bus layout, sample size, `setupProcessing`,
//! bus activation, `setActive`, latency. Order is the interface's: arrangements, then setup, then activation.
//! Mono / stereo: the host asks for stereo on every audio bus; a plug-in that refuses is asked what it wants instead, and
//! anything with one or two channels per bus is accepted (the channel count is the number of set bits of the arrangement).
//! Unsafe: calls through the plug-in's tables.
#![allow(unsafe_code)]

use super::abi::*;
use super::instance::{Instance, Lifecycle};

/// What the engine asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProcessSettings {
    pub sample_rate: f64,
    /// The largest block that will be passed to `process`.
    pub max_block: u32,
    /// An offline render (faster than real time) tells the plug-in so.
    pub offline: bool,
}

/// One audio bus as negotiated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusDesc {
    pub name: String,
    pub channels: u32,
    pub main: bool,
    /// Only active buses carry audio; the host activates the main bus and leaves auxiliary buses (side chains) off.
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prepared {
    pub settings: ProcessSettings,
    pub inputs: Vec<BusDesc>,
    pub outputs: Vec<BusDesc>,
    /// Event input buses (an instrument has one for its notes).
    pub event_inputs: u32,
    /// Latency the plug-in reports, in frames.
    pub latency: u32,
}

impl Prepared {
    /// Channels of the main input bus (0 for an instrument).
    pub fn main_in_channels(&self) -> u32 {
        self.inputs
            .iter()
            .find(|b| b.main)
            .map_or(0, |b| b.channels)
    }
    /// True when the plug-in has an auxiliary audio input at all (whether or not the host activated it).
    pub fn key_capable(&self) -> bool {
        self.inputs.iter().any(|b| !b.main)
    }
    /// Channels of the active auxiliary (side-chain key) input bus; 0 when there is none.
    pub fn key_channels(&self) -> u32 {
        self.inputs
            .iter()
            .find(|b| !b.main && b.active)
            .map_or(0, |b| b.channels)
    }
    /// Position (in the plug-in's input bus list) of the active auxiliary input bus.
    pub fn key_bus(&self) -> Option<usize> {
        self.inputs.iter().position(|b| !b.main && b.active)
    }
    pub fn main_out_channels(&self) -> u32 {
        self.outputs
            .iter()
            .find(|b| b.main)
            .map_or(0, |b| b.channels)
    }
}

const MAX_BLOCK: u32 = 1 << 16;

fn check(r: TResult, what: &str) -> Result<(), String> {
    if r == RESULT_OK {
        Ok(())
    } else {
        Err(format!("{what} failed (result {r})"))
    }
}

impl Instance {
    fn bus_count(&self, media: i32, dir: i32) -> u32 {
        // SAFETY: live component.
        let n = unsafe {
            (self.component.ptr.vtbl().get_bus_count)(self.component.ptr.as_ptr(), media, dir)
        };
        n.clamp(0, 64) as u32
    }

    /// Negotiates buses and sample format, sets the plug-in up and activates it. Safe to call again with other settings
    /// (the instance is deactivated first). On failure the instance is left unprepared and inactive.
    pub fn prepare(&mut self, settings: &ProcessSettings) -> Result<&Prepared, String> {
        if !(settings.sample_rate.is_finite()
            && settings.sample_rate >= 1000.0
            && settings.sample_rate <= 768_000.0)
        {
            return Err(format!(
                "sample rate {} is not usable",
                settings.sample_rate
            ));
        }
        if settings.max_block == 0 || settings.max_block > MAX_BLOCK {
            return Err(format!("block size {} is not usable", settings.max_block));
        }
        self.unprepare()?;
        match self.prepare_inner(settings) {
            Ok(p) => {
                let mut buffers = super::process::ProcessBuffers::new(&p, &self.shared);
                buffers.set_midi_map(self.read_midi_mapping());
                buffers.set_program_param(self.parameters().iter().find_map(|d| {
                    (d.is_program_change() && d.step_count > 0 && !d.read_only())
                        .then(|| {
                            self.shared
                                .position_of(d.id)
                                .map(|p| (p as u32, d.step_count))
                        })
                        .flatten()
                }));
                self.buffers = Some(buffers);
                self.prepared = Some(p);
                Ok(self.prepared.as_ref().expect("just stored"))
            }
            Err(e) => {
                let _ = self.set_active(false);
                Err(e)
            }
        }
    }

    /// Deactivates the instance and forgets the negotiated layout.
    pub fn unprepare(&mut self) -> Result<(), String> {
        self.stop_processing();
        self.set_active(false)?;
        self.prepared = None;
        self.buffers = None;
        Ok(())
    }

    fn prepare_inner(&mut self, s: &ProcessSettings) -> Result<Prepared, String> {
        let comp = &self.component.ptr;
        let proc_ = &self.processor;
        let n_in = self.bus_count(MEDIA_AUDIO, DIR_INPUT) as usize;
        let n_out = self.bus_count(MEDIA_AUDIO, DIR_OUTPUT) as usize;
        if n_out == 0 {
            return Err("the plug-in has no audio output".into());
        }

        // Arrangements: ask for stereo everywhere; if refused, take what the plug-in reports.
        let mut want_in = vec![SPEAKERS_STEREO; n_in];
        let mut want_out = vec![SPEAKERS_STEREO; n_out];
        // SAFETY: live processor; the arrays have the stated lengths.
        let r = unsafe {
            (proc_.vtbl().set_bus_arrangements)(
                proc_.as_ptr(),
                want_in.as_mut_ptr(),
                n_in as i32,
                want_out.as_mut_ptr(),
                n_out as i32,
            )
        };
        let mut arr_in = vec![0u64; n_in];
        let mut arr_out = vec![0u64; n_out];
        for (dir, arrs) in [(DIR_INPUT, &mut arr_in), (DIR_OUTPUT, &mut arr_out)] {
            for (i, a) in arrs.iter_mut().enumerate() {
                // SAFETY: live processor; `a` is a valid out pointer.
                let r2 =
                    unsafe { (proc_.vtbl().get_bus_arrangement)(proc_.as_ptr(), dir, i as i32, a) };
                check(r2, "getBusArrangement")?;
            }
        }
        let _ = r; // a refusal is fine: what getBusArrangement reports is what counts
        let describe = |dir: i32, arrs: &[u64]| -> Result<Vec<BusDesc>, String> {
            let mut v = Vec::new();
            for (i, a) in arrs.iter().enumerate() {
                // SAFETY: BusInfo is plain data; the plug-in fills it on kResultOk.
                let mut info: BusInfo = unsafe { std::mem::zeroed() };
                let r = unsafe {
                    (comp.vtbl().get_bus_info)(
                        comp.as_ptr(),
                        MEDIA_AUDIO,
                        dir,
                        i as i32,
                        (&mut info as *mut BusInfo).cast(),
                    )
                };
                check(r, "getBusInfo")?;
                if info.channel_count != a.count_ones() as i32 {
                    return Err(
                        "getBusInfo and getBusArrangement disagree on the channel count".into(),
                    );
                }
                v.push(BusDesc {
                    name: text16(&info.name),
                    channels: info.channel_count as u32,
                    main: info.bus_type == BUS_TYPE_MAIN,
                    active: false,
                });
            }
            Ok(v)
        };
        let mut inputs = describe(DIR_INPUT, &arr_in)?;
        let mut outputs = describe(DIR_OUTPUT, &arr_out)?;
        if !outputs.iter().any(|b| b.main) {
            return Err("the plug-in has no main audio output".into());
        }
        // Only buses this host will carry audio on must be mono or stereo: the main buses always, and a side-chain input
        // only when it is activated (below). An auxiliary bus of another width (5.1 ...) stays off and does not matter.
        for bus in inputs.iter().chain(outputs.iter()).filter(|b| b.main) {
            if !(1..=2).contains(&bus.channels) {
                return Err(format!(
                    "unsupported bus layout ({} channels)",
                    bus.channels
                ));
            }
        }

        // SAFETY: live processor.
        check(
            unsafe { (proc_.vtbl().can_process_sample_size)(proc_.as_ptr(), SAMPLE_32) },
            "the plug-in cannot process 32-bit samples:",
        )?;
        let mut setup = ProcessSetup {
            process_mode: if s.offline {
                MODE_OFFLINE
            } else {
                MODE_REALTIME
            },
            symbolic_sample_size: SAMPLE_32,
            max_samples_per_block: s.max_block as i32,
            sample_rate: s.sample_rate,
        };
        // SAFETY: live processor; `setup` has the interface's layout.
        check(
            unsafe {
                (proc_.vtbl().setup_processing)(
                    proc_.as_ptr(),
                    (&mut setup as *mut ProcessSetup).cast(),
                )
            },
            "setupProcessing",
        )?;

        // Main buses on, event inputs on; auxiliary buses off, except the first auxiliary input when a key was asked for.
        let want_key = self.want_sidechain;
        for (dir, buses) in [(DIR_INPUT, &mut inputs), (DIR_OUTPUT, &mut outputs)] {
            let mut key_taken = false;
            for (i, b) in buses.iter_mut().enumerate() {
                b.active = b.main;
                if dir == DIR_INPUT
                    && !b.main
                    && want_key
                    && !key_taken
                    && (1..=2).contains(&b.channels)
                {
                    b.active = true;
                    key_taken = true;
                }
                // SAFETY: live component.
                let r = unsafe {
                    (comp.vtbl().activate_bus)(
                        comp.as_ptr(),
                        MEDIA_AUDIO,
                        dir,
                        i as i32,
                        b.active as TBool,
                    )
                };
                check(r, "activateBus")?;
            }
        }
        let event_inputs = self.bus_count(MEDIA_EVENT, DIR_INPUT);
        for i in 0..event_inputs {
            // SAFETY: live component.
            let r = unsafe {
                (comp.vtbl().activate_bus)(comp.as_ptr(), MEDIA_EVENT, DIR_INPUT, i as i32, 1)
            };
            check(r, "activateBus (events)")?;
        }

        self.set_active(true)?;
        debug_assert_eq!(self.state, Lifecycle::Active);
        // SAFETY: live processor.
        let latency =
            unsafe { (self.processor.vtbl().get_latency_samples)(self.processor.as_ptr()) };
        Ok(Prepared {
            settings: *s,
            inputs,
            outputs,
            event_inputs,
            latency,
        })
    }

    /// The tail the plug-in reports (`getTailSamples`): frames it keeps ringing after its input stops. `u32::MAX` means
    /// "infinite" in VST3; callers clamp it.
    pub fn tail_samples(&self) -> u32 {
        // SAFETY: live processor.
        unsafe { (self.processor.vtbl().get_tail_samples)(self.processor.as_ptr()) }
    }

    /// Asks the plug-in for its latency again (it may change with its settings); updates `prepared`.
    pub fn refresh_latency(&mut self) -> Option<u32> {
        let p = self.prepared.as_mut()?;
        // SAFETY: live processor.
        let l = unsafe { (self.processor.vtbl().get_latency_samples)(self.processor.as_ptr()) };
        p.latency = l;
        Some(l)
    }
}
