//! The LV2 fixture: a library of five small plug-ins written for the tests, compiled by them with
//! `rustc --crate-type cdylib` (like the VST3 fixture) and put next to `manifest.ttl` / `plugins.ttl`. Not part of any program.
//!
//! * `gain`: has a window of its own (X11). Stereo; gain, mode (list) and invert; a level meter; keeps a text and an object as settings. Does what the file
//!   `<bundle>.trip` says in its next `run`: `crash`, `abort`, `hang`, `nan`; `load`: crash when it is made.
//! * `synth`: a square wave while notes are held, answers every note a fifth higher; shows the tempo it is told.
//! * `works`: counts what its worker answered; reports 64 frames of latency.
//! * `duck`: output = input when the side chain is silent, else silence.
//! * `magic`: needs a host feature that does not exist.
use std::ffi::{c_char, c_void, CStr, CString};

type H = *mut c_void;
#[repr(C)]
pub struct Feature {
    uri: *const c_char,
    data: *const c_void,
}
#[repr(C)]
pub struct Descriptor {
    uri: *const c_char,
    instantiate: unsafe extern "C" fn(*const Descriptor, f64, *const c_char, *const *const Feature) -> H,
    connect: unsafe extern "C" fn(H, u32, *mut c_void),
    activate: Option<unsafe extern "C" fn(H)>,
    run: unsafe extern "C" fn(H, u32),
    deactivate: Option<unsafe extern "C" fn(H)>,
    cleanup: unsafe extern "C" fn(H),
    extension: unsafe extern "C" fn(*const c_char) -> *const c_void,
}
unsafe impl Sync for Descriptor {}
#[repr(C)]
struct Map {
    handle: *mut c_void,
    map: unsafe extern "C" fn(*mut c_void, *const c_char) -> u32,
}
#[repr(C)]
struct Schedule {
    handle: *mut c_void,
    work: unsafe extern "C" fn(*mut c_void, u32, *const c_void) -> u32,
}
extern "C" {
    fn abort() -> !;
}

struct P {
    which: u32,
    ports: [*mut f32; 12],
    map: *const Map,
    schedule: *const Schedule,
    trip: String,
    rate: f64,
    note: CString,
    number: i32,
    held: Vec<u8>,
    phase: f32,
    bpm: f32,
    answers: f32,
    ended: f32,
    active: bool,
    u: Ids,
}
#[derive(Clone, Copy, Default)]
struct Ids {
    midi: u32,
    object: u32,
    position: u32,
    bpm: u32,
    sequence: u32,
    string: u32,
    int: u32,
    note: u32,
    thing: u32,
    number: u32,
}

fn wire(p: &P) -> String {
    std::fs::read_to_string(&p.trip).unwrap_or_default().trim().to_string()
}
fn segv() -> ! {
    unsafe { std::ptr::null_mut::<u8>().write_volatile(1) };
    unsafe { abort() }
}

unsafe extern "C" fn instantiate(d: *const Descriptor, rate: f64, bundle: *const c_char, mut f: *const *const Feature) -> H {
    let which = PLUGINS.iter().position(|x| std::ptr::eq(x, d)).unwrap() as u32;
    let (mut map, mut schedule) = (std::ptr::null(), std::ptr::null());
    while !(*f).is_null() {
        let x = &**f;
        match CStr::from_ptr(x.uri).to_str().unwrap() {
            // a null handle counts as no feature, as it does for a real plug-in (Geonkick)
            "http://lv2plug.in/ns/ext/urid#map" if !(*x.data.cast::<Map>()).handle.is_null() => map = x.data.cast::<Map>(),
            "http://lv2plug.in/ns/ext/worker#schedule" => schedule = x.data.cast::<Schedule>(),
            _ => {}
        }
        f = f.add(1);
    }
    let b = CStr::from_ptr(bundle).to_str().unwrap();
    assert!(b.ends_with('/'));
    let u = if map.is_null() {
        Ids::default()
    } else {
        let m = |s: &CStr| ((*map).map)((*map).handle, s.as_ptr());
        Ids {
            midi: m(c"http://lv2plug.in/ns/ext/midi#MidiEvent"),
            object: m(c"http://lv2plug.in/ns/ext/atom#Object"),
            position: m(c"http://lv2plug.in/ns/ext/time#Position"),
            bpm: m(c"http://lv2plug.in/ns/ext/time#beatsPerMinute"),
            sequence: m(c"http://lv2plug.in/ns/ext/atom#Sequence"),
            string: m(c"http://lv2plug.in/ns/ext/atom#String"),
            int: m(c"http://lv2plug.in/ns/ext/atom#Int"),
            note: m(c"urn:yamaar:test:note"),
            thing: m(c"urn:yamaar:test:Thing"),
            number: m(c"urn:yamaar:test:number"),
        }
    };
    let p = Box::new(P {
        which,
        ports: [std::ptr::null_mut(); 12],
        map,
        schedule,
        trip: format!("{}.trip", b.trim_end_matches('/')),
        rate,
        note: CString::new("made").unwrap(),
        number: 0,
        held: Vec::with_capacity(128),
        phase: 0.0,
        bpm: 0.0,
        answers: 0.0,
        ended: 0.0,
        active: false,
        u,
    });
    if which == 0 && wire(&p) == "load" {
        segv();
    }
    Box::into_raw(p).cast()
}
unsafe extern "C" fn connect(h: H, port: u32, data: *mut c_void) {
    (&mut *h.cast::<P>()).ports[port as usize] = data.cast();
}
unsafe extern "C" fn activate(h: H) {
    let p = &mut *h.cast::<P>();
    p.active = true;
    p.held.clear();
}
unsafe extern "C" fn deactivate(h: H) {
    (*h.cast::<P>()).active = false;
}
unsafe extern "C" fn cleanup(h: H) {
    drop(Box::from_raw(h.cast::<P>()));
}

unsafe fn buf<'a>(p: &P, i: usize, n: usize) -> &'a mut [f32] {
    std::slice::from_raw_parts_mut(p.ports[i], n)
}
unsafe fn word(b: *const u8, at: usize) -> u32 {
    b.add(at).cast::<u32>().read()
}

unsafe extern "C" fn run(h: H, n: u32) {
    let p = &mut *h.cast::<P>();
    if !p.active {
        abort(); // the host broke the life cycle
    }
    let n = n as usize;
    match p.which {
        // in l, in r, out l, out r, gain, mode, invert, meter
        0 => {
            match wire(p).as_str() {
                "crash" => segv(),
                "abort" => abort(),
                "hang" => loop {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                },
                "nan" => {
                    buf(p, 2, n).fill(f32::NAN);
                    return;
                }
                _ => {}
            }
            let mut g = *p.ports[4];
            if *p.ports[6] > 0.0 {
                g = -g;
            }
            let mut top = 0.0f32;
            for c in 0..2 {
                let (i, o) = (buf(p, c, n), buf(p, c + 2, n));
                for (o, i) in o.iter_mut().zip(i.iter()) {
                    *o = i * g;
                    top = top.max(o.abs());
                }
            }
            *p.ports[7] = top.min(1.0);
        }
        // out, events in, events out, tempo
        1 => {
            let i = p.ports[1].cast::<u8>().cast_const();
            let o = p.ports[2].cast::<u8>();
            let room = word(o, 0) as usize;
            let out = buf(p, 0, n);
            let mut used = 8usize;
            let end = 8 + word(i, 0) as usize;
            let mut at = 16;
            let mut frame = 0usize;
            let mut play = |p: &mut P, to: usize| {
                for x in &mut out[frame..to] {
                    p.phase = (p.phase + 440.0 / p.rate as f32).fract();
                    *x = if p.held.is_empty() {
                        0.0
                    } else if p.phase < 0.5 {
                        0.25
                    } else {
                        -0.25
                    };
                }
                frame = to;
            };
            while at < end {
                let t = i.add(at).cast::<i64>().read() as usize;
                let (size, ty) = (word(i, at + 8) as usize, word(i, at + 12));
                let body = std::slice::from_raw_parts(i.add(at + 16), size);
                play(p, t.min(n));
                if ty == p.u.midi {
                    match body[0] & 0xF0 {
                        0x90 => p.held.push(body[1]),
                        0x80 => p.held.retain(|k| *k != body[1]),
                        _ => {}
                    }
                    if body[0] & 0xE0 == 0x80 && used + 24 <= room {
                        let e = o.add(8 + used);
                        e.cast::<i64>().write(t as i64);
                        e.add(8).cast::<u32>().write(3);
                        e.add(12).cast::<u32>().write(p.u.midi);
                        for (k, b) in [body[0], (body[1] + 7).min(127), body[2]].iter().enumerate() {
                            e.add(16 + k).write(*b);
                        }
                        used += 24;
                    }
                } else if ty == p.u.object && word(body.as_ptr(), 4) == p.u.position {
                    let mut k = 8;
                    while k < size {
                        if word(body.as_ptr(), k) == p.u.bpm {
                            p.bpm = f32::from_bits(word(body.as_ptr(), k + 16));
                        }
                        k += 16 + (word(body.as_ptr(), k + 8) as usize).next_multiple_of(8);
                    }
                }
                at += 16 + size.next_multiple_of(8);
            }
            play(p, n);
            o.cast::<u32>().write(used as u32);
            o.add(4).cast::<u32>().write(p.u.sequence);
            o.add(8).cast::<u64>().write(0);
            *p.ports[3] = p.bpm;
        }
        // in, out, answers, ended, latency
        2 => {
            buf(p, 1, n).copy_from_slice(buf(p, 0, n));
            if n > 0 {
                let x = 7u32;
                ((*p.schedule).work)((*p.schedule).handle, 4, (&x as *const u32).cast());
            }
            *p.ports[2] = p.answers;
            *p.ports[3] = p.ended;
            *p.ports[4] = 64.0;
        }
        // in, key, out
        3 => {
            let open = buf(p, 1, n).iter().all(|x| *x == 0.0);
            for (o, i) in buf(p, 2, n).iter_mut().zip(buf(p, 0, n).iter()) {
                *o = if open { *i } else { 0.0 };
            }
        }
        _ => segv(), // `magic` must never run
    }
}

// ---- worker ----
type Respond = unsafe extern "C" fn(*mut c_void, u32, *const c_void) -> u32;
#[repr(C)]
struct Worker {
    work: unsafe extern "C" fn(H, Respond, *mut c_void, u32, *const c_void) -> u32,
    response: unsafe extern "C" fn(H, u32, *const c_void) -> u32,
    end: unsafe extern "C" fn(H) -> u32,
}
unsafe extern "C" fn work(_: H, r: Respond, h: *mut c_void, size: u32, d: *const c_void) -> u32 {
    let x = d.cast::<u32>().read() * 6;
    assert_eq!(size, 4);
    r(h, 4, (&x as *const u32).cast())
}
unsafe extern "C" fn response(h: H, _: u32, d: *const c_void) -> u32 {
    if d.cast::<u32>().read() == 42 {
        (*h.cast::<P>()).answers += 1.0;
    }
    0
}
unsafe extern "C" fn end_run(h: H) -> u32 {
    (*h.cast::<P>()).ended += 1.0;
    0
}
static WORKER: Worker = Worker {
    work,
    response,
    end: end_run,
};

// ---- state ----
type Store = unsafe extern "C" fn(*mut c_void, u32, *const c_void, usize, u32, u32) -> u32;
type Retrieve = unsafe extern "C" fn(*mut c_void, u32, *mut usize, *mut u32, *mut u32) -> *const c_void;
#[repr(C)]
struct State {
    save: unsafe extern "C" fn(H, Store, *mut c_void, u32, *const *const Feature) -> u32,
    restore: unsafe extern "C" fn(H, Retrieve, *mut c_void, u32, *const *const Feature) -> u32,
}
/// The object: { a Thing ; number: Int }.
fn object(p: &P) -> [u32; 7] {
    [0, p.u.thing, p.u.number, 0, 4, p.u.int, p.number as u32]
}
unsafe extern "C" fn save(h: H, s: Store, c: *mut c_void, _: u32, _: *const *const Feature) -> u32 {
    let p = &*h.cast::<P>();
    if wire(p) == "no-state" {
        return 1; // as plug-ins do that have nothing to store
    }
    let b = p.note.as_bytes_with_nul();
    s(c, p.u.note, b.as_ptr().cast(), b.len(), p.u.string, 3);
    s(c, p.u.thing, object(p).as_ptr().cast(), 28, p.u.object, 3)
}
unsafe extern "C" fn restore(h: H, r: Retrieve, c: *mut c_void, _: u32, _: *const *const Feature) -> u32 {
    let p = &mut *h.cast::<P>();
    if wire(p) == "no-state" {
        return 1;
    }
    let (mut size, mut ty, mut flags) = (0usize, 0u32, 0u32);
    let s = r(c, p.u.note, &mut size, &mut ty, &mut flags);
    if !s.is_null() && ty == p.u.string {
        p.note = CStr::from_ptr(s.cast()).to_owned();
        // the text also says the number: "n=12"
        if let Some(n) = p.note.to_str().ok().and_then(|t| t.strip_prefix("n=")) {
            p.number = n.parse().unwrap_or(-1);
        }
    }
    let o = r(c, p.u.thing, &mut size, &mut ty, &mut flags).cast::<u32>();
    if !o.is_null() {
        let w = std::slice::from_raw_parts(o, 7);
        if ty != p.u.object || size != 28 || w[1] != p.u.thing || w[2] != p.u.number || w[5] != p.u.int {
            return 2;
        }
        p.number = w[6] as i32;
    }
    0
}
static STATE: State = State { save, restore };

unsafe extern "C" fn extension(uri: *const c_char) -> *const c_void {
    match CStr::from_ptr(uri).to_str().unwrap() {
        "http://lv2plug.in/ns/ext/worker#interface" => (&WORKER as *const Worker).cast(),
        "http://lv2plug.in/ns/ext/state#interface" => (&STATE as *const State).cast(),
        _ => std::ptr::null(),
    }
}
const fn d(uri: &'static CStr) -> Descriptor {
    Descriptor {
        uri: uri.as_ptr(),
        instantiate,
        connect,
        activate: Some(activate),
        run,
        deactivate: Some(deactivate),
        cleanup,
        extension,
    }
}
static PLUGINS: [Descriptor; 5] = [
    d(c"urn:yamaar:test:gain"),
    d(c"urn:yamaar:test:synth"),
    d(c"urn:yamaar:test:works"),
    d(c"urn:yamaar:test:duck"),
    d(c"urn:yamaar:test:magic"),
];
#[no_mangle]
pub extern "C" fn lv2_descriptor(i: u32) -> *const Descriptor {
    PLUGINS.get(i as usize).map_or(std::ptr::null(), |d| d)
}

// ---- the window of `gain`: an X11 window in the host's, which sets the gain to 1.25 the first time it is idle ----
type Write = unsafe extern "C" fn(*mut c_void, u32, u32, u32, *const c_void);
#[repr(C)]
pub struct UiDescriptor {
    uri: *const c_char,
    instantiate: unsafe extern "C" fn(
        *const UiDescriptor,
        *const c_char,
        *const c_char,
        Write,
        *mut c_void,
        *mut *mut c_void,
        *const *const Feature,
    ) -> H,
    cleanup: unsafe extern "C" fn(H),
    port_event: unsafe extern "C" fn(H, u32, u32, u32, *const c_void),
    extension: unsafe extern "C" fn(*const c_char) -> *const c_void,
}
unsafe impl Sync for UiDescriptor {}
#[repr(C)]
struct Resize {
    handle: *mut c_void,
    resize: unsafe extern "C" fn(*mut c_void, i32, i32) -> i32,
}
struct Ui {
    write: Write,
    controller: *mut c_void,
    x: *mut c_void,
    display: *mut c_void,
    idles: u32,
}
/// 0 windows alive, 1 gain last told (bits), 2 idle calls, 3 the window, 4 sound was heard on the meter
static UI_STATS: [std::sync::atomic::AtomicU64; 5] = [const { std::sync::atomic::AtomicU64::new(0) }; 5];
#[no_mangle]
pub extern "C" fn yamaar_lv2_ui(i: u32) -> u64 {
    UI_STATS[i as usize].load(std::sync::atomic::Ordering::SeqCst)
}
fn note(i: usize, v: u64) {
    UI_STATS[i].store(v, std::sync::atomic::Ordering::SeqCst)
}
extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(h: *mut c_void, name: *const c_char) -> *mut c_void;
}
unsafe extern "C" fn ui_make(
    _: *const UiDescriptor,
    plugin: *const c_char,
    bundle: *const c_char,
    write: Write,
    controller: *mut c_void,
    widget: *mut *mut c_void,
    mut f: *const *const Feature,
) -> H {
    assert_eq!(CStr::from_ptr(plugin), c"urn:yamaar:test:gain");
    assert!(CStr::from_ptr(bundle).to_bytes().ends_with(b"/"));
    let (mut parent, mut resize, mut access) = (0usize, std::ptr::null::<Resize>(), false);
    while !(*f).is_null() {
        let x = &**f;
        match CStr::from_ptr(x.uri).to_str().unwrap() {
            "http://lv2plug.in/ns/extensions/ui#parent" => parent = x.data as usize,
            "http://lv2plug.in/ns/extensions/ui#resize" => resize = x.data.cast(),
            "http://lv2plug.in/ns/ext/instance-access" => access = (*x.data.cast::<P>()).which == 0,
            _ => {}
        }
        f = f.add(1);
    }
    assert!(parent != 0 && access);
    let x = dlopen(c"libX11.so.6".as_ptr(), 2);
    type Open = unsafe extern "C" fn(*const c_char) -> *mut c_void;
    type Create = unsafe extern "C" fn(*mut c_void, usize, i32, i32, u32, u32, u32, usize, usize) -> usize;
    type Map = unsafe extern "C" fn(*mut c_void, usize) -> i32;
    type Flush = unsafe extern "C" fn(*mut c_void) -> i32;
    let open: Open = std::mem::transmute(dlsym(x, c"XOpenDisplay".as_ptr()));
    let create: Create = std::mem::transmute(dlsym(x, c"XCreateSimpleWindow".as_ptr()));
    let map: Map = std::mem::transmute(dlsym(x, c"XMapWindow".as_ptr()));
    let flush: Flush = std::mem::transmute(dlsym(x, c"XSync".as_ptr()));
    let d = open(std::ptr::null());
    let w = create(d, parent, 0, 0, 240, 130, 0, 0, 0x3060a0);
    map(d, w);
    flush(d);
    *widget = w as *mut c_void;
    note(3, w as u64);
    note(0, yamaar_lv2_ui(0) + 1);
    ((*resize).resize)((*resize).handle, 240, 130);
    Box::into_raw(Box::new(Ui {
        write,
        controller,
        x,
        display: d,
        idles: 0,
    }))
    .cast()
}
unsafe extern "C" fn ui_cleanup(h: H) {
    let u = Box::from_raw(h.cast::<Ui>());
    let close: unsafe extern "C" fn(*mut c_void) -> i32 =
        std::mem::transmute(dlsym(u.x, c"XCloseDisplay".as_ptr()));
    close(u.display);
    note(0, yamaar_lv2_ui(0) - 1);
}
unsafe extern "C" fn ui_event(_: H, port: u32, size: u32, format: u32, data: *const c_void) {
    if format == 0 && size == 4 {
        let v = data.cast::<f32>().read();
        match port {
            4 => note(1, v.to_bits() as u64),
            7 if v > 0.0 => note(4, 1),
            _ => {}
        }
    }
}
unsafe extern "C" fn ui_idle(h: H) -> i32 {
    let u = &mut *h.cast::<Ui>();
    u.idles += 1;
    note(2, u.idles as u64);
    if u.idles == 1 {
        let v = 1.25f32;
        (u.write)(u.controller, 4, 4, 0, (&v as *const f32).cast());
    }
    0
}
#[repr(C)]
struct Idle(unsafe extern "C" fn(H) -> i32);
static IDLE: Idle = Idle(ui_idle);
unsafe extern "C" fn ui_extension(uri: *const c_char) -> *const c_void {
    if CStr::from_ptr(uri) == c"http://lv2plug.in/ns/extensions/ui#idleInterface" {
        return (&IDLE as *const Idle).cast();
    }
    std::ptr::null()
}
static UI: UiDescriptor = UiDescriptor {
    uri: c"urn:yamaar:test:gain-window".as_ptr(),
    instantiate: ui_make,
    cleanup: ui_cleanup,
    port_event: ui_event,
    extension: ui_extension,
};
#[no_mangle]
pub extern "C" fn lv2ui_descriptor(i: u32) -> *const UiDescriptor {
    if i == 0 {
        &UI
    } else {
        std::ptr::null()
    }
}
