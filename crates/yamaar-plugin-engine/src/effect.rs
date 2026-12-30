//! `HostedEffect`: the audio-thread face of a persistent plug-in entry, as the mixer sees it ([`HostedFx`]).

use crate::entry::{PluginEntry, MAX_CONSECUTIVE_ERRORS};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use yamaar_engine::hosted::MAX_HOST_EVENTS;
use yamaar_engine::{HostBlock, HostEvent, HostEventKind, HostedFx};

/// Most plug-in output notes kept per block (the rest are counted as dropped).
const OUT_EVENTS: usize = 256;
use yamaar_plugin_host::midi::{MidiEvent, MidiKind};
use yamaar_plugin_host::vst3::process::Transport;

pub struct HostedEffect {
    entry: Arc<PluginEntry>,
    evs: Vec<MidiEvent>,
    /// The notes the plug-in played in the last block, as the mixer wants them (fixed capacity).
    out: Vec<HostEvent>,
    ids: Vec<u32>,
    /// A fault already told the output to let go of what the plug-in held (cleared when the plug-in is back).
    fault_released: bool,
    /// The instance runs in this process: clearing it is a call into the plug-in, left to the control thread.
    in_process: bool,
}

impl HostedEffect {
    pub fn new(entry: Arc<PluginEntry>) -> HostedEffect {
        let ids = entry.params.iter().map(|p| p.id).collect();
        let in_process = !entry.has_control();
        HostedEffect {
            in_process,
            entry,
            evs: Vec::with_capacity(MAX_HOST_EVENTS + 1),
            out: Vec::with_capacity(OUT_EVENTS),
            ids,
            fault_released: false,
        }
    }
    pub fn entry(&self) -> &Arc<PluginEntry> {
        &self.entry
    }
    fn fallback(&self, l: &mut [f32], r: &mut [f32]) {
        if self.entry.info.instrument {
            l.fill(0.0);
            r.fill(0.0);
        } // an effect passes its input through
    }
}

impl HostedFx for HostedEffect {
    fn has_key_input(&self) -> bool {
        self.entry.info.key_channels > 0
    }
    fn midi_out(&self) -> &[HostEvent] {
        &self.out
    }
    fn instance_id(&self) -> usize {
        Arc::as_ptr(&self.entry) as usize
    }
    fn ran_before(&self) -> bool {
        self.entry.status.blocks.load(Ordering::Relaxed) > 0
    }
    fn process_hosted(&mut self, l: &mut [f32], r: &mut [f32], block: &HostBlock) {
        self.out.clear();
        let st = &self.entry.status;
        st.blocks.fetch_add(1, Ordering::Relaxed);
        if st.faulted.load(Ordering::Relaxed) {
            if !self.fault_released {
                // a stopped plug-in can no longer end its notes: the output is told to (never silently left hanging)
                self.fault_released = true;
                self.out.push(HostEvent {
                    offset: 0,
                    channel: 0,
                    kind: HostEventKind::AllNotesOff,
                });
            }
            self.fallback(l, r);
            return;
        }
        self.fault_released = false;
        if st.clear_due.load(Ordering::Acquire) {
            // (what it still holds must not be heard: passed through until the control thread has cleared it)
            self.fallback(l, r);
            return;
        }
        let Ok(mut guard) = self.entry.proc.try_lock() else {
            st.busy_skips.fetch_add(1, Ordering::Relaxed);
            self.fallback(l, r);
            return;
        };
        let Some(p) = guard.as_mut() else {
            self.fallback(l, r);
            return;
        };
        self.evs.clear();
        for e in block.events {
            let kind = match e.kind {
                HostEventKind::NoteOn { pitch, velocity } => MidiKind::NoteOn {
                    pitch: pitch.min(127),
                    velocity: (velocity.clamp(0.0, 1.0) * 127.0).round().clamp(1.0, 127.0) as u8,
                },
                HostEventKind::NoteOff { pitch, velocity } => MidiKind::NoteOff {
                    pitch: pitch.min(127),
                    velocity: (velocity.clamp(0.0, 1.0) * 127.0).round() as u8,
                },
                HostEventKind::AllNotesOff => MidiKind::AllNotesOff,
                HostEventKind::ControlChange { cc, value } => MidiKind::ControlChange {
                    cc: cc.min(127),
                    value: value.min(127),
                },
                HostEventKind::PitchBend { value } => MidiKind::PitchBend {
                    value: value.min(16383),
                },
                HostEventKind::ChannelPressure { value } => MidiKind::ChannelPressure {
                    value: value.min(127),
                },
                HostEventKind::ProgramChange { program } => MidiKind::ProgramChange {
                    program: program.min(127),
                },
                HostEventKind::PolyPressure { pitch, value } => MidiKind::PolyPressure {
                    pitch: pitch.min(127),
                    value: value.min(127),
                },
            };
            if self.evs.len() < self.evs.capacity() {
                self.evs.push(MidiEvent {
                    offset: e.offset,
                    channel: e.channel.min(15),
                    kind,
                });
            } else {
                st.dropped_events.fetch_add(1, Ordering::Relaxed);
            }
        }
        let transport = Transport {
            playing: block.playing,
            tempo: if block.bpm.is_finite() && block.bpm > 0.0 {
                block.bpm
            } else {
                120.0
            },
            position_frames: block.position,
            beat: block.beat,
            numerator: 4,
            denominator: 4,
        };
        let evs = &self.evs;
        let result = catch_unwind(AssertUnwindSafe(|| {
            let r1 = p.process_keyed(l, r, block.key, transport, evs, block.params);
            let problem = p.take_problem();
            let dropped = p.take_dropped_events();
            let unmapped = p.take_unmapped_events();
            if r1.is_ok() {
                for e in p.output_events() {
                    let kind = match e.kind {
                        MidiKind::NoteOn { pitch, velocity } => HostEventKind::NoteOn {
                            pitch,
                            velocity: velocity as f32 / 127.0,
                        },
                        MidiKind::NoteOff { pitch, velocity } => HostEventKind::NoteOff {
                            pitch,
                            velocity: velocity as f32 / 127.0,
                        },
                        MidiKind::ControlChange { cc, value } => {
                            HostEventKind::ControlChange { cc, value }
                        }
                        MidiKind::PitchBend { value } => HostEventKind::PitchBend { value },
                        MidiKind::ChannelPressure { value } => {
                            HostEventKind::ChannelPressure { value }
                        }
                        MidiKind::ProgramChange { program } => {
                            HostEventKind::ProgramChange { program }
                        }
                        MidiKind::PolyPressure { pitch, value } => {
                            HostEventKind::PolyPressure { pitch, value }
                        }
                        MidiKind::AllNotesOff => HostEventKind::AllNotesOff,
                    };
                    if self.out.len() < self.out.capacity() {
                        self.out.push(HostEvent {
                            offset: e.offset,
                            channel: e.channel,
                            kind,
                        });
                    }
                }
            }
            (r1, problem, dropped, unmapped)
        }));
        match result {
            Ok((res, problem, dropped, unmapped)) => {
                if unmapped > 0 {
                    st.unmapped_events
                        .fetch_add(unmapped as u64, Ordering::Relaxed);
                }
                if dropped > 0 {
                    st.dropped_events
                        .fetch_add(dropped as u64, Ordering::Relaxed);
                }
                if res.is_err() || problem {
                    st.errors.fetch_add(1, Ordering::Relaxed);
                    let n = st.consecutive_errors.fetch_add(1, Ordering::Relaxed) + 1;
                    if res.is_err() && n == 1 && self.out.len() < self.out.capacity() {
                        self.out.push(HostEvent {
                            offset: 0,
                            channel: 0,
                            kind: HostEventKind::AllNotesOff,
                        });
                    }
                    if res.is_err() {
                        // an error that did not already silence the block
                        l.fill(0.0);
                        r.fill(0.0);
                    }
                    if n >= MAX_CONSECUTIVE_ERRORS {
                        st.faulted.store(true, Ordering::Relaxed);
                    }
                } else {
                    st.consecutive_errors.store(0, Ordering::Relaxed);
                }
            }
            Err(_) => {
                st.errors.fetch_add(1, Ordering::Relaxed);
                st.faulted.store(true, Ordering::Relaxed);
                self.fallback(l, r);
            }
        }
    }
    fn latency_frames(&self) -> u32 {
        self.entry.status.latency.load(Ordering::Relaxed)
    }
    /// Every plug-in is run on for its tail: many report none although they have one, and the engine itself notices when
    /// there is nothing to hear.
    fn keeps_tail(&self) -> bool {
        true
    }
    fn memory(&self) -> Option<yamaar_engine::probe::Memory> {
        self.entry.status.memory.get()
    }
    fn failed(&self) -> bool {
        self.entry.status.faulted.load(Ordering::Relaxed)
    }
    fn retire_done(&self) {
        self.entry.status.tail_done.store(true, Ordering::Relaxed);
    }
    fn clear_when_idle(&mut self) {
        self.reset();
    }
    fn tail_frames(&self) -> u32 {
        self.entry
            .proc
            .try_lock()
            .ok()
            .and_then(|g| g.as_ref().map(|p| p.tail_frames()))
            .unwrap_or(0)
    }
    /// Audio thread. Out of process this only marks what the worker is to do. A live instance in this process is not
    /// called into here: the control thread clears it, and until then the signal passes it by.
    fn reset(&mut self) {
        if self.in_process && !self.entry.info.offline {
            self.entry.status.clear_due.store(true, Ordering::Release);
        } else if let Ok(mut g) = self.entry.proc.try_lock() {
            if let Some(p) = g.as_mut() {
                p.reset();
            }
        }
    }
    fn is_instrument(&self) -> bool {
        self.entry.info.instrument
    }
    fn param_id_at(&self, index: usize) -> Option<u32> {
        self.ids.get(index).copied()
    }
    fn has_param(&self, id: u32) -> bool {
        self.ids.contains(&id)
    }
}
