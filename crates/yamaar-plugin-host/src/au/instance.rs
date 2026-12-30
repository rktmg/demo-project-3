//! A running Audio Unit (version 2). The unit is made by `mod.rs` and handed over; everything here goes through the C
//! interface of `ffi.rs`. NOT RUN on a Mac: the unit tests drive this file against a stand-in for the framework (`fake.rs`),
//! which proves the host's own logic and nothing about Apple's or anybody's Audio Units.
//!
//! The unit pulls its input by a callback, takes values at once, and is told the transport when it asks. Automation cuts the
//! block into pieces as in the LV2 host.
//! Unsafe: calls on the unit this file owns, with structures and buffers this file owns.
#![allow(unsafe_code)]
use super::ffi::*;
use super::midi_out::{midi_out_cb, MidiOut, ROOM};
use crate::cf::{self, CfRef, Owned};
use crate::editor::EditorSource;
use crate::hosted::{
    Block, EventStats, HostedInstance, Layout, ParamHandle, ParameterDesc, ProcessError,
    ProcessSettings, Transport,
};
use crate::io::{Channels, Notes, Points};
use crate::midi::MidiEvent;
use crate::state::PluginState;
use crate::vst3::abi::{
    Tuid, PARAM_CAN_AUTOMATE, PARAM_IS_LIST, PARAM_IS_READ_ONLY, RESTART_LATENCY_CHANGED,
};
use crate::vst3::params::{ParamShared, MAX_PARAMETERS};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

/// The unit itself: disposed of when nobody holds it any more.
pub(super) struct Owner {
    pub unit: Unit,
    /// What must live as long as the unit (its bundle).
    _code: Box<dyn Send + Sync>,
}
// SAFETY: the interface allows control calls from any thread; rendering is done by one thread at a time (`&mut Instance`).
unsafe impl Send for Owner {}
// SAFETY: as above: parameters and properties may be read while it renders.
unsafe impl Sync for Owner {}
impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: made by the factory, disposed of once, before its code goes.
        unsafe {
            AudioComponentInstanceDispose(self.unit);
        }
    }
}

/// Reads a property of a fixed size.
fn get<T: Copy>(u: Unit, id: u32, scope: u32, element: u32, start: T) -> Option<T> {
    let mut v = start;
    let mut n = size_of::<T>() as u32;
    // SAFETY: a live unit; the buffer has the stated size and `T` is the C structure of the property.
    let r =
        unsafe { AudioUnitGetProperty(u, id, scope, element, (&mut v as *mut T).cast(), &mut n) };
    (r == 0 && n as usize == size_of::<T>()).then_some(v)
}
/// Reads a property that is a list.
fn list<T: Copy>(u: Unit, id: u32, scope: u32, zero: T) -> Vec<T> {
    let mut n = 0u32;
    // SAFETY: a live unit; valid out pointers, a buffer of the size the unit gave.
    unsafe {
        if AudioUnitGetPropertyInfo(u, id, scope, 0, &mut n, std::ptr::null_mut()) != 0 {
            return Vec::new();
        }
        let mut v = vec![zero; (n as usize / size_of::<T>()).min(1 << 16)];
        let mut n = (v.len() * size_of::<T>()) as u32;
        if v.is_empty() || AudioUnitGetProperty(u, id, scope, 0, v.as_mut_ptr().cast(), &mut n) != 0
        {
            return Vec::new();
        }
        v.truncate(n as usize / size_of::<T>());
        v
    }
}
fn set<T>(u: Unit, id: u32, scope: u32, element: u32, v: &T) -> Status {
    // SAFETY: a live unit; `T` is the C structure of the property.
    unsafe {
        AudioUnitSetProperty(
            u,
            id,
            scope,
            element,
            (v as *const T).cast(),
            size_of::<T>() as u32,
        )
    }
}

/// What a value of the parameter means.
struct Range {
    id: u32,
    min: f32,
    max: f32,
    steps: i32,
    log: bool,
    read_only: bool,
    unit: String,
}
impl Range {
    fn plain(&self, n: f64) -> f32 {
        let (a, b, n) = (f64::from(self.min), f64::from(self.max), n.clamp(0.0, 1.0));
        (if self.log {
            a * (b / a).powf(n)
        } else if self.steps > 0 {
            a + (n * f64::from(self.steps)).round()
        } else {
            a + (b - a) * n
        }) as f32
    }
    fn normal(&self, v: f32) -> f64 {
        let (a, b) = (f64::from(self.min), f64::from(self.max));
        let v = f64::from(v).clamp(a, b);
        if self.log {
            ((v / a).ln() / (b / a).ln()).clamp(0.0, 1.0)
        } else {
            (v - a) / (b - a)
        }
    }
}

fn unit_name(unit: u32) -> &'static str {
    match unit {
        3 => "%",
        4 => "s",
        5 => "samples",
        8 => "Hz",
        9 => "ct",
        10 => "semitones",
        13 => "dB",
        15 => "°",
        19 => "m",
        21 => "oct",
        22 => "BPM",
        23 => "beats",
        24 => "ms",
        _ => "",
    }
}

fn parameters(u: Unit) -> (Vec<ParameterDesc>, Vec<Range>) {
    let zero = ParameterInfo {
        name: [0; 52],
        unit_name: std::ptr::null(),
        clump: 0,
        cf_name: std::ptr::null(),
        unit: 0,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        flags: 0,
    };
    let (mut descs, mut ranges) = (Vec::new(), Vec::new());
    for id in list(u, P_PARAMETER_LIST, GLOBAL, 0u32)
        .into_iter()
        .take(MAX_PARAMETERS)
    {
        let Some(i) = get(u, P_PARAMETER_INFO, GLOBAL, id, zero) else {
            continue;
        };
        // SAFETY: strings the unit gave; the name is ours when it says so.
        let (cf_name, custom) = unsafe {
            let name = (i.flags & F_HAS_CF_NAME != 0)
                .then(|| cf::string(i.cf_name))
                .flatten();
            if i.flags & F_HAS_CF_NAME != 0 && i.flags & F_NAME_IS_OURS != 0 {
                drop(Owned::new(i.cf_name));
            }
            let custom = (i.unit == U_CUSTOM)
                .then(|| cf::string(i.unit_name))
                .flatten();
            (name, custom)
        };
        let n = i.name.iter().position(|b| *b == 0).unwrap_or(52);
        let title = cf_name.unwrap_or_else(|| String::from_utf8_lossy(&i.name[..n]).into_owned());
        let sane = i.min.is_finite() && i.max.is_finite() && i.max > i.min;
        let writable = i.flags & F_WRITABLE != 0;
        if !sane || i.flags & (F_WRITABLE | F_READABLE) == 0 {
            continue;
        }
        let span = f64::from(i.max) - f64::from(i.min);
        let steps = match i.unit {
            U_BOOLEAN => 1,
            U_INDEXED if span < 10_000.0 => span.round() as i32,
            _ => 0,
        };
        let r = Range {
            id,
            min: i.min,
            max: i.max,
            steps,
            log: steps == 0 && i.flags & F_LOGARITHMIC != 0 && i.min > 0.0,
            read_only: !writable,
            unit: custom.unwrap_or_else(|| unit_name(i.unit).into()),
        };
        descs.push(ParameterDesc {
            id,
            short_title: title.clone(),
            title,
            units: r.unit.clone(),
            step_count: steps,
            default_normalized: r.normal(i.default),
            flags: if !writable {
                PARAM_IS_READ_ONLY
            } else if i.flags & F_NOT_REAL_TIME != 0 {
                0
            } else {
                PARAM_CAN_AUTOMATE
            } | if steps > 1 { PARAM_IS_LIST } else { 0 },
        });
        ranges.push(r);
    }
    (descs, ranges)
}

/// Values and mailboxes, shared with the plug-in's window.
pub(super) struct Link {
    pub params: Arc<ParamShared>,
    ranges: Vec<Range>,
    /// The value of each parameter the application knows (`f32` bits), by position.
    known: Box<[AtomicU32]>,
}

impl Link {
    fn read(&self, u: Unit, pos: usize) -> Option<f32> {
        let mut v = 0.0f32;
        // SAFETY: a live unit; a valid out pointer.
        let r = unsafe { AudioUnitGetParameter(u, self.ranges[pos].id, GLOBAL, 0, &mut v) };
        (r == 0 && v.is_finite()).then_some(v)
    }
    fn write(&self, u: Unit, pos: usize, v: f32) -> bool {
        self.known[pos].store(v.to_bits(), Ordering::Relaxed);
        // SAFETY: a live unit.
        unsafe { AudioUnitSetParameter(u, self.ranges[pos].id, GLOBAL, 0, v, 0) == 0 }
    }
    /// Tells the application of every value the plug-in changed by itself: in its window, by a preset, a meter.
    pub fn look(&self, u: Unit, only_meters: bool) {
        for (pos, r) in self.ranges.iter().enumerate() {
            if only_meters && !r.read_only {
                continue;
            }
            if let Some(v) = self.read(u, pos) {
                if self.known[pos].swap(v.to_bits(), Ordering::Relaxed) != v.to_bits() {
                    self.params.post_from_plugin(pos, r.normal(v));
                }
            }
        }
    }
    /// Takes over what is true now, without reporting it.
    fn learn(&self, u: Unit) {
        for pos in 0..self.ranges.len() {
            if let Some(v) = self.read(u, pos) {
                self.known[pos].store(v.to_bits(), Ordering::Relaxed);
            }
        }
    }
}

/// What the unit's callbacks see. The audio thread writes it between renders; a unit may ask from its window's thread too.
struct Host {
    tempo: AtomicU64,
    beat: AtomicU64,
    bar: AtomicU64,
    sample: AtomicU64,
    /// Frames from the start of the render to the next beat.
    to_next: AtomicU32,
    signature: AtomicU32,
    playing: AtomicBool,
    changed: AtomicBool,
    params: Arc<ParamShared>,
    midi_out: MidiOut,
    /// Input buffers of the piece being rendered: base, channels and distance between channels, per bus.
    feed: [Feed; 2],
}
struct Feed {
    base: std::sync::atomic::AtomicPtr<f32>,
    channels: AtomicU32,
    stride: AtomicU32,
    /// Frames of the piece, and how many of them the unit has taken.
    frames: AtomicU32,
    taken: AtomicU32,
}
impl Feed {
    fn new() -> Feed {
        Feed {
            base: Default::default(),
            channels: AtomicU32::new(0),
            stride: AtomicU32::new(0),
            frames: AtomicU32::new(0),
            taken: AtomicU32::new(0),
        }
    }
    fn offer(&self, base: *mut f32, channels: usize, stride: usize, frames: u32) {
        self.base.store(base, Ordering::Relaxed);
        self.channels.store(channels as u32, Ordering::Relaxed);
        self.stride.store(stride as u32, Ordering::Relaxed);
        self.frames.store(frames, Ordering::Relaxed);
        self.taken.store(0, Ordering::Release);
    }
}

unsafe extern "C" fn input_cb(
    me: *mut c_void,
    _: *mut u32,
    _: *const TimeStamp,
    bus: u32,
    frames: u32,
    data: *mut BufferList,
) -> Status {
    // SAFETY: `me` is the `Host` of the unit that calls, during its render; the list has `count` buffers of at least the
    // frames asked for, or null pointers which stand for "give me yours".
    unsafe {
        let (Some(h), Some(count)) = ((me as *const Host).as_ref(), data.as_ref().map(|d| d.count))
        else {
            return NO_CONNECTION;
        };
        let Some(f) = h.feed.get(bus as usize) else {
            return NO_CONNECTION;
        };
        let base = f.base.load(Ordering::Relaxed);
        let ch = f.channels.load(Ordering::Relaxed);
        if base.is_null() || ch == 0 {
            return NO_CONNECTION;
        }
        let at = f.taken.fetch_add(frames, Ordering::AcqRel);
        let left = f.frames.load(Ordering::Relaxed).saturating_sub(at);
        let first = std::ptr::addr_of_mut!((*data).buffers).cast::<AudioBuffer>();
        for c in 0..count {
            let b = &mut *first.add(c as usize);
            let src = base.wrapping_add(
                (c.min(ch - 1) * f.stride.load(Ordering::Relaxed)) as usize + at as usize,
            );
            if b.data.is_null() {
                if left < frames {
                    return NO_CONNECTION; // more than there is, and no buffer to fill with silence
                }
                b.data = src.cast();
                b.bytes = frames * 4;
            } else {
                let room = frames.min(b.bytes / 4);
                let n = room.min(left) as usize;
                let dst = b.data.cast::<f32>();
                std::ptr::copy(src, dst, n);
                std::ptr::write_bytes(dst.add(n), 0, room as usize - n);
            }
        }
        0
    }
}
/// Writes to an out pointer a unit may leave null.
unsafe fn put<T>(p: *mut T, v: T) {
    if !p.is_null() {
        // SAFETY: valid by the interface.
        unsafe { p.write(v) }
    }
}
fn f64_of(a: &AtomicU64) -> f64 {
    f64::from_bits(a.load(Ordering::Relaxed))
}
unsafe extern "C" fn beat_cb(me: *mut c_void, beat: *mut f64, tempo: *mut f64) -> Status {
    // SAFETY: see `input_cb`.
    unsafe {
        let Some(h) = (me as *const Host).as_ref() else {
            return -1;
        };
        put(beat, f64_of(&h.beat));
        put(tempo, f64_of(&h.tempo));
        0
    }
}
unsafe extern "C" fn time_cb(
    me: *mut c_void,
    to_next_beat: *mut u32,
    num: *mut f32,
    den: *mut u32,
    bar: *mut f64,
) -> Status {
    // SAFETY: see `input_cb`.
    unsafe {
        let Some(h) = (me as *const Host).as_ref() else {
            return -1;
        };
        let s = h.signature.load(Ordering::Relaxed);
        put(to_next_beat, h.to_next.load(Ordering::Relaxed));
        put(num, (s >> 16) as f32);
        put(den, s & 0xFFFF);
        put(bar, f64_of(&h.bar));
        0
    }
}
unsafe extern "C" fn transport_cb(
    me: *mut c_void,
    playing: *mut u8,
    changed: *mut u8,
    sample: *mut f64,
    cycling: *mut u8,
    start: *mut f64,
    end: *mut f64,
) -> Status {
    // SAFETY: see `input_cb`.
    unsafe {
        let Some(h) = (me as *const Host).as_ref() else {
            return -1;
        };
        put(playing, u8::from(h.playing.load(Ordering::Relaxed)));
        put(changed, u8::from(h.changed.load(Ordering::Relaxed)));
        put(sample, f64_of(&h.sample));
        put(cycling, 0);
        put(start, 0.0);
        put(end, 0.0);
        0
    }
}
unsafe extern "C" fn latency_cb(me: *mut c_void, _: Unit, _: u32, _: u32, _: u32) {
    // SAFETY: the `Host` of the unit; the listener is removed before it goes.
    if let Some(h) = unsafe { (me as *const Host).as_ref() } {
        h.params.add_restart(RESTART_LATENCY_CHANGED);
    }
}

impl Host {
    fn tell(&self, t: &Transport, at: i64, rate: f64) {
        // the interface counts quarter notes
        let beats = |frames: i64| frames as f64 / rate * t.tempo / 60.0;
        let beat = match t.beat {
            Some(b) => b + beats(at - t.position_frames),
            None => beats(at),
        };
        let bar = f64::from(t.numerator.max(1)) * 4.0 / f64::from(t.denominator.max(1));
        let store = |a: &AtomicU64, v: f64| a.store(v.to_bits(), Ordering::Relaxed);
        store(&self.tempo, t.tempo);
        store(&self.beat, beat);
        store(&self.bar, (beat / bar).floor() * bar);
        store(&self.sample, at as f64);
        let next = (beat.ceil() - beat) * 60.0 / t.tempo * rate;
        // `as` takes a tempo of 0 or worse to a number too
        self.to_next.store(next.round() as u32, Ordering::Relaxed);
        let s = (t.numerator.clamp(1, 0xFFFF) as u32) << 16 | t.denominator.clamp(1, 0xFFFF) as u32;
        self.signature.store(s, Ordering::Relaxed);
        let was = self.playing.swap(t.playing, Ordering::Relaxed);
        self.changed.store(was != t.playing, Ordering::Relaxed);
    }
}

struct Ready {
    settings: ProcessSettings,
    layout: Layout,
    ch: Channels,
    points: Points,
    midi: Vec<(u32, [u8; 3])>,
    /// What the unit played in the last block.
    out: Vec<MidiEvent>,
    notes: Notes,
    /// Frames rendered since `prepare`: a unit wants a time that never jumps.
    clock: f64,
}

pub struct Instance {
    cid: Tuid,
    ty: u32,
    descs: Vec<ParameterDesc>,
    link: Arc<Link>,
    host: Box<Host>,
    ready: Option<Ready>,
    want_key: bool,
    stats: EventStats,
    problem: bool,
    /// Last: the callbacks refer to `host`, and stop when the unit is gone.
    owner: Arc<Owner>,
}

// SAFETY: `Host` is all atomics; the unit is used as `Owner` says.
unsafe impl Send for Instance {}

/// Does the unit take `i` channels in and give `o` out, by its list of layouts (Apple TN2112 / `AUChannelInfo`)?
fn allowed(list: &[ChannelInfo], i: i16, o: i16) -> bool {
    list.is_empty() && (i == o || i == 0)
        || list.iter().any(|c| {
            let one =
                |have: i16, want: i16| have == want || have == -1 || (have < -2 && want <= -have);
            match (c.input, c.output) {
                (-1, -1) => i == o,
                (-1, -2) | (-2, -1) => true,
                (a, b) => one(a, i) && one(b, o),
            }
        })
}

impl Instance {
    /// Takes over a unit that was just made. `code` is kept as long as the unit exists.
    pub(super) fn new(unit: Unit, ty: u32, cid: Tuid, code: Box<dyn Send + Sync>) -> Instance {
        let owner = Arc::new(Owner { unit, _code: code });
        let (descs, ranges) = parameters(unit);
        let params = Arc::new(ParamShared::new(descs.iter().map(|d| d.id).collect()));
        let link = Arc::new(Link {
            params: Arc::clone(&params),
            known: ranges.iter().map(|_| AtomicU32::new(0)).collect(),
            ranges,
        });
        link.learn(unit);
        let host = Box::new(Host {
            tempo: AtomicU64::new(120f64.to_bits()),
            beat: AtomicU64::new(0),
            bar: AtomicU64::new(0),
            sample: AtomicU64::new(0),
            to_next: AtomicU32::new(0),
            signature: AtomicU32::new(4 << 16 | 4),
            playing: AtomicBool::new(false),
            changed: AtomicBool::new(false),
            params,
            midi_out: MidiOut::new(),
            feed: [Feed::new(), Feed::new()],
        });
        let me = (&*host as *const Host) as *mut c_void;
        // a unit that does not ask for the transport or never changes its latency refuses these, which is fine
        set(
            unit,
            P_HOST_CALLBACKS,
            GLOBAL,
            0,
            &HostCallbacks {
                me,
                beat: Some(beat_cb),
                time: Some(time_cb),
                transport: Some(transport_cb),
                transport2: std::ptr::null(),
            },
        );
        // a unit that plays no notes does not know this property
        let out = std::ptr::from_ref(&host.midi_out).cast_mut().cast();
        set(
            unit,
            P_MIDI_OUT,
            GLOBAL,
            0,
            &MidiCallback {
                proc_: Some(midi_out_cb),
                me: out,
            },
        );
        // SAFETY: a live unit; the listener is removed in `drop`, before `host` goes.
        unsafe {
            AudioUnitAddPropertyListener(unit, P_LATENCY, latency_cb, me);
        }
        Instance {
            cid,
            ty,
            descs,
            link,
            host,
            ready: None,
            want_key: false,
            stats: EventStats::default(),
            problem: false,
            owner,
        }
    }

    fn unit(&self) -> Unit {
        self.owner.unit
    }
    fn latency(&self, rate: f64) -> u32 {
        get(self.unit(), P_LATENCY, GLOBAL, 0, 0.0f64)
            .filter(|s| s.is_finite())
            .map_or(0, |s| (s * rate).round().clamp(0.0, 1e7) as u32)
    }
    fn buses(&self, scope: u32) -> u32 {
        get(self.unit(), P_ELEMENT_COUNT, scope, 0, 0u32).unwrap_or(0)
    }
    fn takes_notes(&self) -> bool {
        matches!(self.ty, INSTRUMENT | MUSIC_EFFECT)
    }

    fn configure(&mut self, s: &ProcessSettings) -> Result<(u32, u32, u32), String> {
        let u = self.unit();
        let has_input = matches!(self.ty, EFFECT | MUSIC_EFFECT) && self.buses(INPUT) > 0;
        let layouts: &[(u32, u32)] = if has_input {
            &[(2, 2), (1, 1), (1, 2), (2, 1)]
        } else {
            &[(0, 2), (0, 1)]
        };
        let known = list(
            u,
            P_CHANNELS,
            GLOBAL,
            ChannelInfo {
                input: 0,
                output: 0,
            },
        );
        let format = |scope, bus, ch| {
            set(
                u,
                P_STREAM_FORMAT,
                scope,
                bus,
                &StreamFormat::float(s.sample_rate, ch),
            )
        };
        let mut why = 0;
        let (i, o) = *layouts
            .iter()
            .filter(|(i, o)| allowed(&known, *i as i16, *o as i16))
            .find(|(i, o)| {
                why = if *i > 0 { format(INPUT, 0, *i) } else { 0 };
                if why == 0 {
                    why = format(OUTPUT, 0, *o);
                }
                why == 0
            })
            .ok_or_else(|| {
                format!("the plug-in offers no layout with one or two channels (error {why})")
            })?;
        let mut key = 0;
        if has_input && self.buses(INPUT) > 1 {
            for ch in [i, 3 - i] {
                if self.want_key && key == 0 && format(INPUT, 1, ch) == 0 {
                    key = ch;
                }
            }
        }
        let e = set(u, P_MAX_FRAMES, GLOBAL, 0, &s.max_block);
        if e != 0 {
            return Err(format!("the plug-in refuses the block size (error {e})"));
        }
        // units that work the same live and in a render do not know this property
        set(u, P_OFFLINE, GLOBAL, 0, &u32::from(s.offline));
        let me = (&*self.host as *const Host) as *mut c_void;
        for (bus, ch) in [(0, i), (1, key)] {
            if ch > 0 {
                let e = set(
                    u,
                    P_RENDER_CALLBACK,
                    INPUT,
                    bus,
                    &RenderCallback {
                        proc_: Some(input_cb),
                        me,
                    },
                );
                if e != 0 {
                    return Err(format!(
                        "the plug-in's input cannot be connected (error {e})"
                    ));
                }
            } else if bus == 1 && has_input && self.buses(INPUT) > 1 {
                set(
                    u,
                    P_RENDER_CALLBACK,
                    INPUT,
                    bus,
                    &RenderCallback {
                        proc_: None,
                        me: std::ptr::null_mut(),
                    },
                );
            }
        }
        Ok((i, o, key))
    }

    fn take_waiting(&self) {
        let u = self.unit();
        self.link.params.drain_to_plugin(|pos, v| {
            self.link.write(u, pos, self.link.ranges[pos].plain(v));
        });
    }

    fn render(
        &mut self,
        block: &mut Block<'_, '_>,
        events: &[MidiEvent],
        key: &[&[f32]],
    ) -> Result<(), ProcessError> {
        let u = self.owner.unit;
        let link = &*self.link;
        let Some(r) = self.ready.as_mut() else {
            return Err(ProcessError::NotPrepared);
        };
        let n = r.ch.load(block, key)?;
        if n == 0 {
            return Ok(());
        }
        let points = &mut r.points;
        link.params.drain_to_plugin(|pos, v| {
            if !points.has(pos as u32) {
                link.write(u, pos, link.ranges[pos].plain(v));
            }
        });
        points.sort();
        r.midi.clear();
        if r.layout.takes_events {
            let mut last = 0;
            for e in events {
                last = e.offset.min(n as u32 - 1).max(last);
                let (midi, stats) = (&mut r.midi, &mut self.stats);
                r.notes.messages(e, |m| {
                    if midi.len() < midi.capacity() {
                        let mut b = [0u8; 3];
                        b[..m.len()].copy_from_slice(m);
                        midi.push((last, b));
                    } else {
                        stats.dropped_in = stats.dropped_in.saturating_add(1);
                    }
                });
            }
        } else {
            self.stats.ignored = self.stats.ignored.saturating_add(events.len() as u32);
        }
        let (mut at, mut p, mut m) = (0u32, 0usize, 0usize);
        while (at as usize) < n {
            let end = points.piece(&mut p, at, n as u32, |pos, v| {
                link.write(u, pos as usize, v);
            });
            while let Some((offset, b)) = r.midi.get(m) {
                if *offset >= end {
                    break;
                }
                // SAFETY: a live unit of a kind that takes notes.
                unsafe {
                    MusicDeviceMIDIEvent(u, b[0].into(), b[1].into(), b[2].into(), offset - at);
                }
                m += 1;
            }
            let frames = end - at;
            let t = block.transport;
            let pos = t.position_frames + if t.playing { i64::from(at) } else { 0 };
            self.host.tell(&t, pos, r.settings.sample_rate);
            let max = r.ch.max;
            let a = at as usize;
            if r.ch.in_ch > 0 {
                let base = r.ch.input[a..].as_mut_ptr();
                self.host.feed[0].offer(base, r.ch.in_ch, max, frames);
            }
            if r.ch.key_ch > 0 {
                let base = r.ch.key[a..].as_mut_ptr();
                self.host.feed[1].offer(base, r.ch.key_ch, max, frames);
            }
            let mut out = BufferList {
                count: r.ch.out_ch as u32,
                buffers: std::array::from_fn(|c| AudioBuffer {
                    channels: 1,
                    bytes: frames * 4,
                    data: if c < r.ch.out_ch {
                        r.ch.output[c * max + a..].as_mut_ptr().cast()
                    } else {
                        std::ptr::null_mut()
                    },
                }),
            };
            let time = TimeStamp {
                sample: r.clock,
                flags: 1,
                ..TimeStamp::default()
            };
            let mut flags = 0u32;
            self.host.midi_out.begin();
            // SAFETY: a live, initialised unit; the buffers hold `frames` frames per channel; input comes from `feed`.
            let e = unsafe { AudioUnitRender(u, &mut flags, &time, 0, frames, &mut out) };
            let (lost, other) = self.host.midi_out.finish(at, frames, &mut r.out);
            self.stats.dropped_out = self.stats.dropped_out.saturating_add(lost);
            self.stats.other_out = self.stats.other_out.saturating_add(other);
            if e != 0 {
                return Err(ProcessError::PluginFailed(e));
            }
            for c in 0..r.ch.out_ch {
                let dst = &mut r.ch.output[c * max + a..c * max + a + frames as usize];
                let src = out.buffers[c].data.cast::<f32>();
                if flags & SILENCE != 0 || src.is_null() {
                    dst.fill(0.0);
                } else if !std::ptr::eq(src, dst.as_ptr()) {
                    // SAFETY: the unit gave a buffer of its own with the frames asked for; it may lie in ours (in place).
                    unsafe { std::ptr::copy(src, dst.as_mut_ptr(), frames as usize) }
                }
            }
            r.clock += f64::from(frames);
            at = end;
        }
        link.look(u, true);
        r.ch.store(block, n)
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = self.unprepare();
        let me = (&*self.host as *const Host) as *mut c_void;
        let none = HostCallbacks {
            me: std::ptr::null_mut(),
            beat: None,
            time: None,
            transport: None,
            transport2: std::ptr::null(),
        };
        set(self.unit(), P_HOST_CALLBACKS, GLOBAL, 0, &none);
        let none = MidiCallback {
            proc_: None,
            me: std::ptr::null_mut(),
        };
        set(self.unit(), P_MIDI_OUT, GLOBAL, 0, &none);
        // SAFETY: a live unit; the same listener as in `new`.
        unsafe {
            AudioUnitRemovePropertyListenerWithUserData(self.unit(), P_LATENCY, latency_cb, me);
        }
    }
}

impl HostedInstance for Instance {
    fn set_sidechain(&mut self, on: bool) {
        self.want_key = on;
    }
    fn prepare(&mut self, s: &ProcessSettings) -> Result<Layout, String> {
        if !(s.sample_rate.is_finite() && (1000.0..=768_000.0).contains(&s.sample_rate))
            || !(1..=1 << 16).contains(&s.max_block)
        {
            return Err("the sample rate or the block size is not usable".into());
        }
        self.unprepare()?;
        let (i, o, key) = self.configure(s)?;
        // SAFETY: a live, configured unit.
        let e = unsafe { AudioUnitInitialize(self.unit()) };
        if e != 0 {
            return Err(format!("the plug-in could not be started (error {e})"));
        }
        let layout = Layout {
            in_channels: i,
            out_channels: o,
            key_channels: key,
            key_capable: i > 0 && self.buses(INPUT) > 1,
            takes_events: self.takes_notes(),
            latency: self.latency(s.sample_rate),
        };
        self.ready = Some(Ready {
            settings: *s,
            layout,
            ch: Channels::new(s.max_block as usize, i as usize, o as usize, key as usize),
            points: Points::default(),
            midi: Vec::with_capacity(4096),
            out: Vec::with_capacity(ROOM),
            notes: Notes::default(),
            clock: 0.0,
        });
        Ok(layout)
    }
    fn unprepare(&mut self) -> Result<(), String> {
        if self.ready.take().is_some() {
            // SAFETY: a live, initialised unit.
            unsafe {
                AudioUnitUninitialize(self.unit());
            }
        }
        Ok(())
    }
    fn parameters(&self) -> &[ParameterDesc] {
        &self.descs
    }
    fn param_handle(&self) -> ParamHandle {
        ParamHandle(Arc::clone(&self.link.params))
    }
    fn get_normalized(&self, id: u32) -> Option<f64> {
        let pos = self.link.params.position_of(id)?;
        let v = self.link.read(self.unit(), pos)?;
        Some(self.link.ranges[pos].normal(v))
    }
    fn set_normalized(&mut self, id: u32, value: f64) -> Result<(), String> {
        let pos = self
            .link
            .params
            .position_of(id)
            .ok_or_else(|| format!("no parameter {id}"))?;
        let r = &self.link.ranges[pos];
        if value.is_nan() || r.read_only {
            return Err("the value cannot be set".into());
        }
        if self.link.write(self.unit(), pos, r.plain(value)) {
            Ok(())
        } else {
            Err("the plug-in refused the value".into())
        }
    }
    fn value_string(&self, id: u32, normalized: f64) -> Option<String> {
        let pos = self.link.params.position_of(id)?;
        let r = &self.link.ranges[pos];
        let v = r.plain(normalized);
        let q = ValueText {
            id,
            value: &v,
            text: std::ptr::null(),
        };
        let mut q = std::mem::ManuallyDrop::new(q);
        let mut n = size_of::<ValueText>() as u32;
        // SAFETY: a live unit; the structure of the property; the string it gives is ours.
        let text = unsafe {
            let e = AudioUnitGetProperty(
                self.unit(),
                P_VALUE_TEXT,
                GLOBAL,
                0,
                (&mut *q as *mut ValueText).cast(),
                &mut n,
            );
            (e == 0)
                .then(|| Owned::new(q.text))
                .flatten()
                .and_then(|s| cf::string(s.get()))
        };
        if text.is_some() {
            return text;
        }
        if r.steps == 1 {
            return Some(if v > r.min { "On" } else { "Off" }.into());
        }
        let n = if r.steps > 0 || v.abs() >= 1000.0 {
            format!("{v:.0}")
        } else if v.abs() >= 10.0 {
            format!("{v:.1}")
        } else {
            format!("{v:.2}")
        };
        Some(if r.unit.is_empty() {
            n
        } else {
            format!("{n} {}", r.unit)
        })
    }
    fn queue_param_point(&mut self, id: u32, offset: u32, normalized: f64) -> bool {
        let (Some(r), Some(pos)) = (self.ready.as_mut(), self.link.params.position_of(id)) else {
            return false;
        };
        if normalized.is_nan() || offset >= r.settings.max_block {
            return false;
        }
        let range = &self.link.ranges[pos];
        range.read_only || r.points.add(offset, pos as u32, range.plain(normalized))
    }
    fn process_with_key(
        &mut self,
        block: &mut Block<'_, '_>,
        events: &[MidiEvent],
        key: &[&[f32]],
    ) -> Result<(), ProcessError> {
        if let Some(r) = self.ready.as_mut() {
            r.out.clear();
        }
        let e = self.render(block, events, key);
        if let Some(r) = self.ready.as_mut() {
            r.points.clear();
            if e.is_err() {
                r.out.clear(); // nothing of a block that became silence
            }
        }
        if e.is_err() {
            for c in block.output.iter_mut() {
                c.fill(0.0);
            }
            self.problem |= matches!(
                e,
                Err(ProcessError::BadOutput | ProcessError::PluginFailed(_))
            );
        }
        e
    }
    fn output_events(&self) -> &[MidiEvent] {
        self.ready.as_ref().map_or(&[], |r| &r.out)
    }
    fn stop_processing(&mut self) {
        if let Some(r) = self.ready.as_mut() {
            r.notes = Notes::default();
            // SAFETY: a live, initialised unit.
            unsafe {
                AudioUnitReset(self.owner.unit, GLOBAL, 0);
            }
        }
    }
    fn save_state(&mut self) -> Result<PluginState, String> {
        self.take_waiting();
        let list = get::<CfRef>(self.unit(), P_CLASS_INFO, GLOBAL, 0, std::ptr::null())
            // SAFETY: the unit hands over a property list we own.
            .and_then(|r| unsafe { Owned::new(r) })
            .ok_or("the plug-in could not save its settings")?;
        // SAFETY: a live property list.
        let component = unsafe { cf::plist_to_bytes(list.get()) }
            .ok_or("the plug-in's settings are not in a form that can be saved")?;
        if component.len() > crate::state::MAX_STATE_BYTES {
            return Err("the plug-in's settings are too large".into());
        }
        Ok(PluginState {
            class_id: self.cid,
            component,
            controller: None,
        })
    }
    fn load_state(&mut self, s: &PluginState) -> Result<(), String> {
        if s.class_id != self.cid {
            return Err("the saved settings belong to a different plug-in".into());
        }
        let list = cf::plist_from_bytes(&s.component).ok_or("the saved settings are damaged")?;
        let e = set::<CfRef>(self.unit(), P_CLASS_INFO, GLOBAL, 0, &list.get());
        if e != 0 {
            return Err(format!(
                "the plug-in refused its saved settings (error {e})"
            ));
        }
        self.link.params.discard_pending_to_plugin();
        self.link.learn(self.unit());
        // its window shows the values it had
        let all = ParameterAddress {
            unit: self.unit(),
            id: ANY_PARAMETER,
            scope: GLOBAL,
            element: 0,
        };
        // SAFETY: a live unit; no listener of ours takes part.
        unsafe {
            AUParameterListenerNotify(std::ptr::null_mut(), std::ptr::null_mut(), &all);
        }
        Ok(())
    }
    fn refresh_latency(&mut self) -> Option<u32> {
        let rate = self.ready.as_ref()?.settings.sample_rate;
        let l = self.latency(rate);
        self.ready.as_mut()?.layout.latency = l;
        Some(l)
    }
    fn tail_samples(&self) -> u32 {
        let Some(r) = &self.ready else { return 0 };
        match get(self.unit(), P_TAIL, GLOBAL, 0, 0.0f64) {
            Some(s) if s.is_finite() => (s * r.settings.sample_rate).clamp(0.0, 4e9) as u32,
            Some(_) => u32::MAX,
            None => 0,
        }
    }
    fn parameter_flushes(&self) -> u64 {
        0 // a unit takes a value the moment it is given
    }
    fn take_problem(&mut self) -> bool {
        std::mem::take(&mut self.problem)
    }
    fn take_event_stats(&mut self) -> EventStats {
        std::mem::take(&mut self.stats)
    }
    fn sounding_notes(&self) -> usize {
        self.ready.as_ref().map_or(0, |r| r.notes.count())
    }
    #[cfg(target_os = "macos")]
    fn editor_source(&self) -> Option<Box<dyn EditorSource>> {
        super::view::source(&self.owner, &self.link)
    }
    #[cfg(not(target_os = "macos"))]
    fn editor_source(&self) -> Option<Box<dyn EditorSource>> {
        None
    }
}
