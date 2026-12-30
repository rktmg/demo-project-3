//! A stand-in for the parts of AudioToolbox and CoreFoundation that `instance.rs` calls, so that the host's own logic can be
//! tested where those frameworks do not exist. One pretended unit, written from the documentation of the interface; it
//! checks how it is called and panics (= aborts the test) when the host breaks a rule. It proves nothing about real units.
//!
//! The unit: gain (0..2, id 7), filter in Hz (20..20000, logarithmic, id 9), mode (3 entries, id 11), level meter (read-only,
//! id 13). Effects multiply by the gain, and are silent while bus 1 is not. Instruments sound while a note is held.
#![allow(unsafe_code)]
use super::ffi::*;
use crate::cf::CfRef;
use std::cell::Cell;
use std::ffi::{c_char, c_void};

thread_local! {
    /// CoreFoundation objects alive, units alive: every test checks that both return to zero.
    pub static OBJECTS: Cell<i32> = const { Cell::new(0) };
    pub static UNITS: Cell<i32> = const { Cell::new(0) };
}

// ---- CoreFoundation: strings, data, property lists ----
enum Obj {
    Text(String),
    Data(Vec<u8>),
    /// gain, filter, mode
    List([f32; 3]),
}
fn obj(o: Obj) -> CfRef {
    OBJECTS.set(OBJECTS.get() + 1);
    Box::into_raw(Box::new(o)) as CfRef
}
unsafe fn see<'a>(r: CfRef) -> &'a Obj {
    &*r.cast::<Obj>()
}
#[no_mangle]
unsafe extern "C" fn CFRelease(r: CfRef) {
    OBJECTS.set(OBJECTS.get() - 1);
    drop(Box::from_raw(r as *mut Obj));
}
#[no_mangle]
unsafe extern "C" fn CFStringGetCString(s: CfRef, buf: *mut c_char, size: isize, _: u32) -> u8 {
    let Obj::Text(t) = see(s) else { panic!() };
    if t.len() as isize >= size {
        return 0;
    }
    std::ptr::copy(t.as_ptr(), buf.cast(), t.len());
    *buf.add(t.len()) = 0;
    1
}
#[no_mangle]
unsafe extern "C" fn CFDataCreate(_: CfRef, b: *const u8, n: isize) -> CfRef {
    obj(Obj::Data(
        std::slice::from_raw_parts(b, n as usize).to_vec(),
    ))
}
#[no_mangle]
unsafe extern "C" fn CFDataGetBytePtr(d: CfRef) -> *const u8 {
    let Obj::Data(v) = see(d) else { panic!() };
    v.as_ptr()
}
#[no_mangle]
unsafe extern "C" fn CFDataGetLength(d: CfRef) -> isize {
    let Obj::Data(v) = see(d) else { panic!() };
    v.len() as isize
}
#[no_mangle]
unsafe extern "C" fn CFPropertyListCreateData(
    _: CfRef,
    l: CfRef,
    format: isize,
    _: usize,
    _: *mut CfRef,
) -> CfRef {
    assert_eq!(format, 200);
    let Obj::List(v) = see(l) else { panic!() };
    let mut b = b"bplist".to_vec();
    b.extend(v.iter().flat_map(|x| x.to_le_bytes()));
    obj(Obj::Data(b))
}
#[no_mangle]
unsafe extern "C" fn CFPropertyListCreateWithData(
    _: CfRef,
    d: CfRef,
    _: usize,
    _: *mut isize,
    _: *mut CfRef,
) -> CfRef {
    let Obj::Data(b) = see(d) else { panic!() };
    match b.strip_prefix(b"bplist") {
        Some(b) if b.len() == 12 => obj(Obj::List(std::array::from_fn(|i| {
            f32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap())
        }))),
        _ => std::ptr::null(),
    }
}

// ---- the unit ----
pub struct Fake {
    pub ty: u32,
    pub values: [f32; 4],
    format: [StreamFormat; 3], // input 0, input 1, output
    max_frames: u32,
    input: [(Option<RenderProc>, *mut c_void); 2],
    pub host: Option<HostCallbacks>,
    listener: Option<(PropertyProc, *mut c_void)>,
    midi_out: Option<MidiCallback>,
    /// Played at the next render: frames after its start, bytes.
    pub play: Vec<(u64, Vec<u8>)>,
    pub initialised: bool,
    pub offline: bool,
    pub latency: f64,
    /// Only mono, to test the choice of a layout.
    pub mono: bool,
    /// Gives its own buffer back instead of filling the host's.
    pub own_buffer: bool,
    /// The next render fails / gives a sample that is not a number.
    pub fail: i32,
    pub nan: bool,
    scratch: Vec<f32>,
    held: u32,
    /// What it was told: (sample time, frames, gain, beat, tempo, playing), one per render.
    pub renders: Vec<(f64, u32, f32, f64, f64, bool)>,
    pub midi: Vec<[u32; 4]>,
    pub notified: u32,
    pub to_next: u32,
}
const IDS: [u32; 4] = [7, 9, 11, 13];

pub fn new_unit(ty: u32) -> Unit {
    UNITS.set(UNITS.get() + 1);
    let f = StreamFormat::float(44100.0, 2);
    Box::into_raw(Box::new(Fake {
        ty,
        values: [1.0, 632.4555, 0.0, 0.0],
        format: [f; 3],
        max_frames: 1156,
        input: [(None, std::ptr::null_mut()); 2],
        host: None,
        listener: None,
        midi_out: None,
        play: Vec::new(),
        initialised: false,
        offline: false,
        latency: 0.001,
        mono: false,
        own_buffer: false,
        fail: 0,
        nan: false,
        scratch: vec![0.0; 1 << 17],
        held: 0,
        renders: Vec::new(),
        midi: Vec::new(),
        notified: 0,
        to_next: 9,
    }))
    .cast()
}
pub fn unit<'a>(u: Unit) -> &'a mut Fake {
    unsafe { &mut *u.cast::<Fake>() }
}
impl Fake {
    pub fn change_latency(&mut self, s: f64) {
        self.latency = s;
        let (f, me) = self.listener.unwrap();
        unsafe { f(me, (self as *mut Fake).cast(), P_LATENCY, GLOBAL, 0) }
    }
}

#[no_mangle]
unsafe extern "C" fn AudioComponentInstanceDispose(u: Unit) -> Status {
    let f = Box::from_raw(u.cast::<Fake>());
    assert!(!f.initialised, "disposed of while initialised");
    assert!(f.listener.is_none(), "a listener was left");
    assert!(f.midi_out.is_none(), "the MIDI callback was left");
    UNITS.set(UNITS.get() - 1);
    0
}
#[no_mangle]
unsafe extern "C" fn AudioUnitInitialize(u: Unit) -> Status {
    assert!(!unit(u).initialised);
    unit(u).initialised = true;
    0
}
#[no_mangle]
unsafe extern "C" fn AudioUnitUninitialize(u: Unit) -> Status {
    assert!(unit(u).initialised);
    unit(u).initialised = false;
    0
}
#[no_mangle]
unsafe extern "C" fn AudioUnitReset(u: Unit, _: u32, _: u32) -> Status {
    unit(u).held = 0;
    0
}
fn effect(f: &Fake) -> bool {
    f.ty != INSTRUMENT
}
fn size(f: &Fake, id: u32) -> Option<u32> {
    Some(match id {
        P_CLASS_INFO => 8,
        P_PARAMETER_LIST => 16,
        P_PARAMETER_INFO => size_of::<ParameterInfo>() as u32,
        P_ELEMENT_COUNT => 4,
        P_LATENCY | P_TAIL => 8,
        P_CHANNELS if f.mono => 4,
        P_VALUE_TEXT => 24,
        _ => return None,
    })
}
#[no_mangle]
unsafe extern "C" fn AudioUnitGetPropertyInfo(
    u: Unit,
    id: u32,
    _: u32,
    _: u32,
    n: *mut u32,
    w: *mut u8,
) -> Status {
    let Some(s) = size(unit(u), id) else {
        return -10879;
    };
    *n = s;
    if !w.is_null() {
        *w = 0;
    }
    0
}
#[no_mangle]
unsafe extern "C" fn AudioUnitGetProperty(
    u: Unit,
    id: u32,
    scope: u32,
    element: u32,
    data: *mut c_void,
    n: *mut u32,
) -> Status {
    let f = unit(u);
    let Some(s) = size(f, id) else { return -10879 };
    assert!(*n >= s, "the buffer is too small");
    *n = s;
    match id {
        P_CLASS_INFO => *data.cast() = obj(Obj::List([f.values[0], f.values[1], f.values[2]])),
        P_PARAMETER_LIST => *data.cast() = IDS,
        P_PARAMETER_INFO => {
            let rw = F_READABLE | F_WRITABLE;
            let (name, unit, min, max, default, flags) = match element {
                7 => ("Gain", 0, 0.0, 2.0, 1.0, rw),
                9 => ("Filter", 8, 20.0, 20000.0, 632.4555, rw | F_LOGARITHMIC),
                11 => (
                    "Mode",
                    U_INDEXED,
                    0.0,
                    2.0,
                    0.0,
                    rw | F_HAS_CF_NAME | F_NAME_IS_OURS,
                ),
                13 => ("Level", 0, 0.0, 1.0, 0.0, F_READABLE),
                _ => return -10878,
            };
            let mut i = ParameterInfo {
                name: [0; 52],
                unit_name: std::ptr::null(),
                clump: 0,
                cf_name: std::ptr::null(),
                unit,
                min,
                max,
                default,
                flags,
            };
            i.name[..name.len()].copy_from_slice(name.as_bytes());
            if element == 11 {
                i.cf_name = obj(Obj::Text("Mode of work".into()));
            }
            data.cast::<ParameterInfo>().write(i);
        }
        P_ELEMENT_COUNT => {
            *data.cast::<u32>() = match scope {
                INPUT => 2 * u32::from(effect(f)),
                _ => 1,
            }
        }
        P_LATENCY => *data.cast() = f.latency,
        P_TAIL => *data.cast() = 0.5f64,
        P_CHANNELS => {
            *data.cast() = ChannelInfo {
                input: 1,
                output: 1,
            }
        }
        P_VALUE_TEXT => {
            let q = &mut *data.cast::<ValueText>();
            if q.id != 11 {
                return -10879;
            }
            let t = ["Low", "Mid", "High"][*q.value as usize];
            q.text = obj(Obj::Text(t.into()));
        }
        _ => unreachable!(),
    }
    0
}
#[no_mangle]
unsafe extern "C" fn AudioUnitSetProperty(
    u: Unit,
    id: u32,
    scope: u32,
    element: u32,
    data: *const c_void,
    n: u32,
) -> Status {
    let f = unit(u);
    match id {
        P_CLASS_INFO => {
            let Obj::List(v) = see(*data.cast::<CfRef>()) else {
                panic!()
            };
            f.values[..3].copy_from_slice(v);
        }
        P_STREAM_FORMAT => {
            assert!(!f.initialised, "formats are set before it is initialised");
            assert_eq!(n, 40);
            let s = *data.cast::<StreamFormat>();
            assert_eq!((s.flags, s.bits, s.bytes_per_frame), (41, 32, 4));
            if f.mono && s.channels != 1 && element == 0 {
                return -10868;
            }
            f.format[if scope == OUTPUT { 2 } else { element as usize }] = s;
        }
        P_MAX_FRAMES => f.max_frames = *data.cast(),
        P_OFFLINE => f.offline = *data.cast::<u32>() != 0,
        P_RENDER_CALLBACK => {
            let c = &*data.cast::<RenderCallback>();
            f.input[element as usize] = (c.proc_, c.me);
        }
        P_MIDI_OUT => {
            assert_eq!((scope, element, n), (GLOBAL, 0, 16));
            let c: MidiCallback = std::ptr::read(data.cast());
            f.midi_out = c.proc_.is_some().then_some(c);
        }
        P_HOST_CALLBACKS => f.host = Some(std::ptr::read(data.cast())),
        _ => return -10879,
    }
    0
}
#[no_mangle]
unsafe extern "C" fn AudioUnitAddPropertyListener(
    u: Unit,
    id: u32,
    p: PropertyProc,
    me: *mut c_void,
) -> Status {
    assert_eq!(id, P_LATENCY);
    unit(u).listener = Some((p, me));
    0
}
#[no_mangle]
unsafe extern "C" fn AudioUnitRemovePropertyListenerWithUserData(
    u: Unit,
    _: u32,
    _: PropertyProc,
    me: *mut c_void,
) -> Status {
    assert_eq!(unit(u).listener.take().unwrap().1, me);
    0
}
#[no_mangle]
unsafe extern "C" fn AudioUnitGetParameter(
    u: Unit,
    id: u32,
    _: u32,
    _: u32,
    v: *mut f32,
) -> Status {
    let Some(i) = IDS.iter().position(|x| *x == id) else {
        return -10878;
    };
    *v = unit(u).values[i];
    0
}
#[no_mangle]
unsafe extern "C" fn AudioUnitSetParameter(
    u: Unit,
    id: u32,
    _: u32,
    _: u32,
    v: f32,
    _: u32,
) -> Status {
    let i = IDS.iter().position(|x| *x == id).unwrap();
    assert_ne!(i, 3, "a read-only parameter was set");
    unit(u).values[i] = v;
    0
}
#[no_mangle]
unsafe extern "C" fn AudioUnitRender(
    u: Unit,
    flags: *mut u32,
    time: *const TimeStamp,
    _: u32,
    frames: u32,
    data: *mut BufferList,
) -> Status {
    let f = unit(u);
    assert!(f.initialised && frames <= f.max_frames);
    assert_eq!((*time).flags, 1);
    let n = frames as usize;
    let d = &mut *data;
    assert_eq!(d.count, f.format[2].channels);
    if let (Some(c), false) = (&f.midi_out, f.play.is_empty()) {
        let play: Vec<(u64, &[u8])> = f.play.iter().map(|p| (p.0, &p.1[..])).collect();
        let l = crate::au::midi_out::tests::packet_list(&play);
        assert_eq!(c.proc_.unwrap()(c.me, time, 0, l.as_ptr().cast()), 0);
        f.play.clear();
    }
    let (mut beat, mut tempo, mut playing) = (0.0, 0.0, 0u8);
    if let Some(h) = &f.host {
        h.beat.unwrap()(h.me, &mut beat, &mut tempo);
        let none = std::ptr::null_mut();
        h.time.unwrap()(h.me, &mut f.to_next, &mut 0.0, &mut 0, &mut 0.0);
        h.transport.unwrap()(
            h.me,
            &mut playing,
            none,
            none.cast(),
            none,
            none.cast(),
            none.cast(),
        );
    }
    f.renders.push((
        (*time).sample,
        frames,
        f.values[0],
        beat,
        tempo,
        playing != 0,
    ));
    if f.fail != 0 {
        return std::mem::take(&mut f.fail);
    }
    let mut level = 0.0f32;
    // pulls a bus into its own memory (null pointers: "give me yours") or into the scratch buffer, in two halves
    let pull = |f: &mut Fake, bus: u32| -> Option<Vec<Vec<f32>>> {
        let (p, me) = f.input[bus as usize];
        let ch = f.format[bus as usize].channels;
        let mut out = vec![Vec::new(); ch as usize];
        let first = if bus == 0 { n / 2 } else { n };
        for part in [first, n - first] {
            if part == 0 {
                continue;
            }
            let mut mine = [vec![7.0f32; part], vec![7.0f32; part]];
            let give = bus == 0 && part == first;
            let mut l = BufferList {
                count: ch,
                buffers: std::array::from_fn(|c| AudioBuffer {
                    channels: 1,
                    bytes: part as u32 * 4,
                    data: if give {
                        std::ptr::null_mut()
                    } else {
                        mine[c].as_mut_ptr().cast()
                    },
                }),
            };
            if p?(me, &mut 0, time, bus, part as u32, &mut l) != 0 {
                return None;
            }
            for (c, o) in out.iter_mut().enumerate() {
                let b = l.buffers[c].data.cast::<f32>();
                o.extend_from_slice(std::slice::from_raw_parts(b, part));
            }
        }
        Some(out)
    };
    let (input, key) = if effect(f) {
        (pull(f, 0), pull(f, 1))
    } else {
        (None, None)
    };
    let ducked = key.is_some_and(|k| k.iter().flatten().any(|x| *x != 0.0));
    if !effect(f) && f.held == 0 {
        *flags |= SILENCE; // and rubbish in the buffers, which the flag allows
    }
    for c in 0..d.count as usize {
        if f.own_buffer {
            d.buffers[c].data = f.scratch[c * 4096..].as_mut_ptr().cast();
        }
        let o = std::slice::from_raw_parts_mut(d.buffers[c].data.cast::<f32>(), n);
        for (k, o) in o.iter_mut().enumerate() {
            *o = match &input {
                Some(i) if !ducked => i[c.min(i.len() - 1)][k] * f.values[0],
                Some(_) => 0.0,
                None => 0.25,
            };
            level = level.max(o.abs());
        }
        if std::mem::take(&mut f.nan) {
            o[0] = f32::NAN;
        }
    }
    f.values[3] = level.min(1.0);
    0
}
#[no_mangle]
unsafe extern "C" fn MusicDeviceMIDIEvent(u: Unit, s: u32, a: u32, b: u32, at: u32) -> Status {
    let f = unit(u);
    assert_ne!(f.ty, EFFECT);
    f.midi.push([s, a, b, at]);
    match s & 0xF0 {
        0x90 => f.held += 1,
        0x80 => f.held -= 1,
        _ => {}
    }
    0
}
#[no_mangle]
unsafe extern "C" fn AUParameterListenerNotify(
    l: *mut c_void,
    o: *mut c_void,
    p: *const ParameterAddress,
) -> Status {
    assert!(l.is_null() && o.is_null());
    assert_eq!((*p).id, ANY_PARAMETER);
    unit((*p).unit).notified += 1;
    0
}

mod tests {
    use super::*;
    use crate::au::instance::Instance;
    use crate::hosted::*;
    use crate::midi::{MidiEvent, MidiKind};
    use crate::vst3::abi::RESTART_LATENCY_CHANGED;

    /// The test's view of the unit. The host under test changes the unit through a pointer of its own while a test runs, so
    /// no `&mut Fake` may live across those calls (the optimiser would take it that nothing else writes there, and an
    /// optimised build did): every look borrows anew.
    struct Seen(Unit);
    impl std::ops::Deref for Seen {
        type Target = Fake;
        fn deref(&self) -> &Fake {
            unit(self.0)
        }
    }
    impl std::ops::DerefMut for Seen {
        fn deref_mut(&mut self) -> &mut Fake {
            unit(self.0)
        }
    }
    /// Ends by checking that everything was given back.
    fn with(ty: u32, f: impl FnOnce(&mut Instance, &mut Seen)) {
        let u = new_unit(ty);
        let mut i = Instance::new(u, ty, [7; 16], Box::new(()));
        f(&mut i, &mut Seen(u));
        drop(i);
        assert_eq!((OBJECTS.get(), UNITS.get()), (0, 0));
    }
    fn settings(max_block: u32) -> ProcessSettings {
        ProcessSettings {
            sample_rate: 48_000.0,
            max_block,
            offline: false,
        }
    }
    fn run(
        i: &mut Instance,
        n: usize,
        t: Transport,
        ev: &[MidiEvent],
        key: &[&[f32]],
    ) -> Result<[Vec<f32>; 2], ProcessError> {
        let x: Vec<f32> = (0..n).map(|k| (k % 100) as f32 / 100.0).collect();
        let (mut l, mut r) = (vec![9.0; n], vec![9.0; n]);
        let mut b = Block {
            input: &[&x, &x],
            output: &mut [&mut l, &mut r],
            transport: t,
        };
        i.process_with_key(&mut b, ev, key).map(|_| [l, r])
    }
    fn still() -> Transport {
        Transport::default()
    }

    #[test]
    fn parameters_are_read_with_their_kinds_and_names() {
        with(EFFECT, |i, _| {
            let d = i.parameters().to_vec();
            let t: Vec<&str> = d.iter().map(|d| d.title.as_str()).collect();
            assert_eq!(t, ["Gain", "Filter", "Mode of work", "Level"]);
            assert_eq!((d[2].step_count, d[1].units.as_str()), (2, "Hz"));
            assert!(d[3].read_only() && d[0].can_automate());
            assert!((d[1].default_normalized - 0.5).abs() < 1e-6, "logarithmic");
            assert_eq!(i.value_string(9, 1.0).as_deref(), Some("20000 Hz"));
            assert_eq!(i.value_string(11, 0.5).as_deref(), Some("Mid"));
            assert_eq!(i.value_string(7, 0.25).as_deref(), Some("0.50"));
            assert!(i.set_normalized(13, 0.5).is_err());
            i.set_normalized(9, 0.0).unwrap();
            assert_eq!(i.get_normalized(9), Some(0.0));
        });
    }

    #[test]
    fn audio_goes_through_and_automation_cuts_the_block() {
        for own in [false, true] {
            with(EFFECT, |i, f| {
                f.own_buffer = own;
                let l = i.prepare(&settings(512)).unwrap();
                assert_eq!(
                    (
                        l.in_channels,
                        l.out_channels,
                        l.key_channels,
                        l.key_capable,
                        l.latency
                    ),
                    (2, 2, 0, true, 48)
                );
                i.param_handle().set_normalized(7, 1.0); // automation of the same block wins
                assert!(i.queue_param_point(7, 0, 0.5) && i.queue_param_point(7, 200, 0.25));
                let o = run(i, 512, still(), &[], &[]).unwrap();
                for (k, v) in o[1].iter().enumerate() {
                    let g = if k < 192 { 1.0 } else { 0.5 };
                    assert_eq!(*v, (k % 100) as f32 / 100.0 * g, "frame {k}");
                }
                run(i, 100, still(), &[], &[]).unwrap();
                let times: Vec<_> = f.renders.iter().map(|r| (r.0, r.1)).collect();
                assert_eq!(times, [(0.0, 192), (192.0, 320), (512.0, 100)]);
                let mut seen = Vec::new();
                i.param_handle()
                    .poll_plugin_edits(|id, v| seen.push((id, v)));
                assert_eq!(
                    seen.len(),
                    1,
                    "the meter, and not what the host set: {seen:?}"
                );
                assert_eq!(seen[0].0, 13);
                assert_eq!(i.tail_samples(), 24_000);
            });
        }
    }

    #[test]
    fn a_mono_unit_and_the_side_chain() {
        with(EFFECT, |i, f| {
            f.mono = true;
            let l = i.prepare(&settings(256)).unwrap();
            assert_eq!((l.in_channels, l.out_channels), (1, 1));
            let o = run(i, 256, still(), &[], &[]).unwrap();
            assert_eq!(o[0], o[1]);
            f.mono = false;
            i.set_sidechain(true);
            assert_eq!(i.prepare(&settings(256)).unwrap().key_channels, 2);
            let k = [0.5f32; 256];
            assert!(run(i, 256, still(), &[], &[&k, &k]).unwrap()[0]
                .iter()
                .all(|x| *x == 0.0));
            assert!(run(i, 256, still(), &[], &[]).unwrap()[0][99] > 0.9);
            i.set_sidechain(false);
            assert_eq!(i.prepare(&settings(256)).unwrap().key_channels, 0);
            assert!(run(i, 256, still(), &[], &[&k, &k]).unwrap()[0][99] > 0.9);
        });
    }

    #[test]
    fn notes_the_transport_and_all_notes_off() {
        with(INSTRUMENT, |i, f| {
            let l = i.prepare(&settings(512)).unwrap();
            assert_eq!(
                (l.in_channels, l.out_channels, l.takes_events),
                (0, 2, true)
            );
            assert!(run(i, 64, still(), &[], &[]).unwrap()[0]
                .iter()
                .all(|x| *x == 0.0));
            let t = Transport {
                playing: true,
                tempo: 90.0,
                position_frames: 48_000,
                ..still()
            };
            let ev = [
                MidiEvent::note_on(5, 2, 60, 100),
                MidiEvent::note_on(9, 2, 64, 100),
            ];
            assert_eq!(run(i, 64, t, &ev, &[]).unwrap()[0][0], 0.25);
            assert_eq!(f.midi, [[0x92, 60, 100, 5], [0x92, 64, 100, 9]]);
            let r = f.renders.last().unwrap();
            assert_eq!((r.3, r.4, r.5), (1.5, 90.0, true));
            assert_eq!(f.to_next, 16_000, "half a beat at 90 per minute");
            assert_eq!(i.sounding_notes(), 2);
            let off = MidiEvent {
                offset: 0,
                channel: 0,
                kind: MidiKind::AllNotesOff,
            };
            assert_eq!(run(i, 64, t, &[off], &[]).unwrap()[0][0], 0.0);
            assert_eq!((i.sounding_notes(), f.midi.len()), (0, 4));
        });
    }

    #[test]
    fn notes_the_unit_plays_arrive_at_their_frame_also_when_the_block_is_cut() {
        with(MUSIC_EFFECT, |i, f| {
            i.prepare(&settings(512)).unwrap();
            assert!(i.queue_param_point(7, 256, 0.25)); // two renders
            f.play = vec![(7, vec![0x90, 60, 100]), (300, vec![0x80, 60, 0])];
            run(i, 512, still(), &[], &[]).unwrap();
            // the first render has 256 frames: what lies behind its end goes to its last frame
            let want = [
                MidiEvent::note_on(7, 0, 60, 100),
                MidiEvent::note_off(255, 0, 60),
            ];
            assert_eq!(i.output_events(), want);
            run(i, 512, still(), &[], &[]).unwrap();
            assert!(i.output_events().is_empty(), "once");
            f.play = vec![(0, vec![0xF8])];
            run(i, 64, still(), &[], &[]).unwrap();
            assert_eq!(i.take_event_stats().other_out, 1);
            f.play = vec![(0, vec![0x90, 60, 100])];
            f.nan = true;
            assert!(run(i, 64, still(), &[], &[]).is_err());
            assert!(i.output_events().is_empty(), "the block became silence");
        });
    }

    #[test]
    fn settings_are_saved_as_bytes_and_come_back() {
        with(EFFECT, |i, f| {
            i.param_handle().set_normalized(7, 0.75); // nothing was rendered since
            let s = i.save_state().unwrap();
            assert_eq!((f.values[0], s.class_id), (1.5, [7; 16]));
            i.set_normalized(7, 0.0).unwrap();
            i.param_handle().set_normalized(7, 0.1); // older than the settings about to be loaded
            i.load_state(&s).unwrap();
            i.prepare(&settings(64)).unwrap();
            run(i, 64, still(), &[], &[]).unwrap();
            assert_eq!((i.get_normalized(7), f.notified), (Some(0.75), 1));
            let mut bad = s.clone();
            bad.component.pop();
            assert!(i.load_state(&bad).unwrap_err().contains("damaged"));
            bad = s;
            bad.class_id = [1; 16];
            assert!(i.load_state(&bad).unwrap_err().contains("different"));
        });
    }

    #[test]
    fn failures_are_silence_and_a_changed_latency_is_reported() {
        with(EFFECT, |i, f| {
            assert_eq!(run(i, 8, still(), &[], &[]), Err(ProcessError::NotPrepared));
            let render = ProcessSettings {
                offline: true,
                ..settings(64)
            };
            i.prepare(&render).unwrap();
            assert!(f.offline);
            f.fail = -10863;
            assert_eq!(
                run(i, 64, still(), &[], &[]),
                Err(ProcessError::PluginFailed(-10863))
            );
            f.nan = true;
            assert_eq!(run(i, 64, still(), &[], &[]), Err(ProcessError::BadOutput));
            assert!(i.take_problem() && !i.take_problem());
            run(i, 64, still(), &[], &[]).unwrap();
            f.change_latency(0.01);
            let flags = i.param_handle().take_restart_flags();
            assert_eq!(flags, RESTART_LATENCY_CHANGED as u32);
            assert_eq!(i.refresh_latency(), Some(480));
        });
    }
}
