//! Linux: the PulseAudio client library (`libpulse.so.0`, loaded at run time). PipeWire answers the
//! same protocol (`pipewire-pulse`), so this file serves both sound servers.
//!
//! * Listing uses one lasting connection, driven only from the control thread with a deadline: a server that hangs costs at
//!   most [`DEADLINE`], and is then left alone for [`BACK_OFF`].
//! * Playing and recording use a stream of their own connection, driven by the existing `Sink` / `Source` thread alone. Every
//!   wait ends after [`STUCK`], or at once when the stream is closed.
//! * A stream on a chosen device is opened with `PA_STREAM_DONT_MOVE`: when the device goes, the stream fails. Without it the
//!   server would go on with another microphone or output without telling. A stream on the default output may be moved; which
//!   device it is on is read from the stream.
//! * No server is ever started (`PA_CONTEXT_NOAUTOSPAWN`).
//!
//! The server converts rates and channel counts itself, so every usual rate is accepted.
//! Unsafe is confined to FFI calls through pointers resolved by `dlsym`.
#![allow(unsafe_code)]

use crate::capture::{ReadReport, Source};
use crate::device::*;
use crate::dl::{sym, Library};
use crate::error::{AudioError, AudioResult};
use crate::pump::{Sink, WriteReport};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const DEADLINE: Duration = Duration::from_millis(800);
const BACK_OFF: Duration = Duration::from_secs(15);
/// A server that takes or gives no audio for this long has failed.
const STUCK: Duration = Duration::from_secs(5);
/// How long a stream may take to open.
const OPENING: Duration = Duration::from_secs(4);

type Ptr = *mut c_void;
type ListCb = extern "C" fn(Ptr, *const c_void, c_int, Ptr);
type ServerCb = extern "C" fn(Ptr, *const ServerInfo, Ptr);

const PA_CONTEXT_READY: c_int = 4;
const PA_CONTEXT_FAILED: c_int = 5;
const PA_CONTEXT_TERMINATED: c_int = 6;
const PA_CONTEXT_NOAUTOSPAWN: c_int = 1;
const PA_OPERATION_RUNNING: c_int = 0;
const PA_SAMPLE_FLOAT32LE: c_int = 5;
const PA_STREAM_READY: c_int = 2;
const PA_STREAM_FAILED: c_int = 3;
const PA_STREAM_TERMINATED: c_int = 4;
/// INTERPOLATE_TIMING | AUTO_TIMING_UPDATE | ADJUST_LATENCY
const STREAM_FLAGS: c_int = 0x2 | 0x8 | 0x2000;
const DONT_MOVE: c_int = 0x200;
const PA_ERR_NOENTITY: c_int = 5;
const PA_INVALID_INDEX: u32 = u32::MAX;

#[repr(C)]
#[derive(Clone, Copy)]
struct SampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct BufferAttr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}

/// The common beginning of `pa_sink_info` and `pa_source_info` (only read through a pointer the library gives us).
#[repr(C)]
struct NodeInfo {
    name: *const c_char,
    index: u32,
    description: *const c_char,
    sample_spec: SampleSpec,
    channel_map: [u32; 33],
    owner_module: u32,
    volume: [u32; 33],
    mute: c_int,
    /// Sources: the sink this is the monitor of. Sinks: the index of their monitor.
    monitor: u32,
    monitor_name: *const c_char,
    latency: u64,
    driver: *const c_char,
    flags: c_int,
    proplist: *mut c_void,
}

/// The beginning of `pa_card_info`.
#[repr(C)]
struct CardInfo {
    index: u32,
    name: *const c_char,
    owner_module: u32,
    driver: *const c_char,
    n_profiles: u32,
    profiles: *const c_void,
    active_profile: *const c_void,
    proplist: *mut c_void,
}

#[repr(C)]
struct ServerInfo {
    user_name: *const c_char,
    host_name: *const c_char,
    server_version: *const c_char,
    server_name: *const c_char,
    sample_spec: SampleSpec,
    default_sink_name: *const c_char,
    default_source_name: *const c_char,
}

#[derive(Clone, Copy)]
struct Api {
    mainloop_new: unsafe extern "C" fn() -> Ptr,
    mainloop_free: unsafe extern "C" fn(Ptr),
    mainloop_api: unsafe extern "C" fn(Ptr) -> Ptr,
    prepare: unsafe extern "C" fn(Ptr, c_int) -> c_int,
    poll: unsafe extern "C" fn(Ptr) -> c_int,
    dispatch: unsafe extern "C" fn(Ptr) -> c_int,
    context_new: unsafe extern "C" fn(Ptr, *const c_char) -> Ptr,
    context_connect: unsafe extern "C" fn(Ptr, *const c_char, c_int, *const c_void) -> c_int,
    context_state: unsafe extern "C" fn(Ptr) -> c_int,
    context_disconnect: unsafe extern "C" fn(Ptr),
    context_unref: unsafe extern "C" fn(Ptr),
    server_info: unsafe extern "C" fn(Ptr, ServerCb, Ptr) -> Ptr,
    sinks: unsafe extern "C" fn(Ptr, ListCb, Ptr) -> Ptr,
    sources: unsafe extern "C" fn(Ptr, ListCb, Ptr) -> Ptr,
    cards: unsafe extern "C" fn(Ptr, ListCb, Ptr) -> Ptr,
    op_state: unsafe extern "C" fn(Ptr) -> c_int,
    op_cancel: unsafe extern "C" fn(Ptr),
    op_unref: unsafe extern "C" fn(Ptr),
    prop: unsafe extern "C" fn(*mut c_void, *const c_char) -> *const c_char,
    strerror: unsafe extern "C" fn(c_int) -> *const c_char,
    errno: unsafe extern "C" fn(Ptr) -> c_int,
    stream_new: unsafe extern "C" fn(Ptr, *const c_char, *const SampleSpec, *const c_void) -> Ptr,
    stream_play: unsafe extern "C" fn(
        Ptr,
        *const c_char,
        *const BufferAttr,
        c_int,
        *const c_void,
        *const c_void,
    ) -> c_int,
    stream_record: unsafe extern "C" fn(Ptr, *const c_char, *const BufferAttr, c_int) -> c_int,
    stream_state: unsafe extern "C" fn(Ptr) -> c_int,
    stream_disconnect: unsafe extern "C" fn(Ptr) -> c_int,
    stream_unref: unsafe extern "C" fn(Ptr),
    stream_device: unsafe extern "C" fn(Ptr) -> u32,
    stream_latency: unsafe extern "C" fn(Ptr, *mut u64, *mut c_int) -> c_int,
    stream_flush: unsafe extern "C" fn(Ptr, *const c_void, Ptr) -> Ptr,
    writable: unsafe extern "C" fn(Ptr) -> usize,
    write: unsafe extern "C" fn(Ptr, *const c_void, usize, *const c_void, i64, c_int) -> c_int,
    peek: unsafe extern "C" fn(Ptr, *mut *const c_void, *mut usize) -> c_int,
    discard: unsafe extern "C" fn(Ptr) -> c_int,
}

fn load() -> Result<Api, String> {
    let l = Library::open("libpulse.so.0")?;
    Ok(Api {
        mainloop_new: sym!(l, "pa_mainloop_new"),
        mainloop_free: sym!(l, "pa_mainloop_free"),
        mainloop_api: sym!(l, "pa_mainloop_get_api"),
        prepare: sym!(l, "pa_mainloop_prepare"),
        poll: sym!(l, "pa_mainloop_poll"),
        dispatch: sym!(l, "pa_mainloop_dispatch"),
        context_new: sym!(l, "pa_context_new"),
        context_connect: sym!(l, "pa_context_connect"),
        context_state: sym!(l, "pa_context_get_state"),
        context_disconnect: sym!(l, "pa_context_disconnect"),
        context_unref: sym!(l, "pa_context_unref"),
        server_info: sym!(l, "pa_context_get_server_info"),
        sinks: sym!(l, "pa_context_get_sink_info_list"),
        sources: sym!(l, "pa_context_get_source_info_list"),
        cards: sym!(l, "pa_context_get_card_info_list"),
        op_state: sym!(l, "pa_operation_get_state"),
        op_cancel: sym!(l, "pa_operation_cancel"),
        op_unref: sym!(l, "pa_operation_unref"),
        prop: sym!(l, "pa_proplist_gets"),
        strerror: sym!(l, "pa_strerror"),
        errno: sym!(l, "pa_context_errno"),
        stream_new: sym!(l, "pa_stream_new"),
        stream_play: sym!(l, "pa_stream_connect_playback"),
        stream_record: sym!(l, "pa_stream_connect_record"),
        stream_state: sym!(l, "pa_stream_get_state"),
        stream_disconnect: sym!(l, "pa_stream_disconnect"),
        stream_unref: sym!(l, "pa_stream_unref"),
        stream_device: sym!(l, "pa_stream_get_device_index"),
        stream_latency: sym!(l, "pa_stream_get_latency"),
        stream_flush: sym!(l, "pa_stream_flush"),
        writable: sym!(l, "pa_stream_writable_size"),
        write: sym!(l, "pa_stream_write"),
        peek: sym!(l, "pa_stream_peek"),
        discard: sym!(l, "pa_stream_drop"),
    })
}

fn api() -> Result<Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(load).clone()
}

/// A sink or source of the server.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// The server's number of it, for as long as it exists.
    pub index: u32,
    /// The server's name of it (`alsa_output.usb-…`): stable across restarts.
    pub name: String,
    pub description: String,
    pub channels: u16,
    pub kind: DeviceKind,
    /// ALSA card and device number, when it is one.
    pub alsa: Option<(u32, Option<u32>)>,
}

/// What the server had at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub pipewire: bool,
    pub sinks: Vec<Node>,
    pub sources: Vec<Node>,
    pub default_sink: Option<String>,
    pub default_source: Option<String>,
    /// ALSA card numbers the server manages (whatever profile they have now).
    pub cards: Vec<u32>,
    /// The server is there but does not answer: this is its last answer, and nothing must be opened (it could block).
    pub hangs: bool,
}

struct Collect {
    api: Api,
    out: Snapshot,
}

fn text(p: *const c_char) -> Option<String> {
    // SAFETY: the library gives NULL or a NUL-terminated string that lives as long as the callback.
    (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
}

fn prop(a: &Api, list: *mut c_void, key: &str) -> Option<String> {
    if list.is_null() {
        return None;
    }
    let k = CString::new(key).ok()?;
    // SAFETY: a live property list and a C string; the answer belongs to the list.
    text(unsafe { (a.prop)(list, k.as_ptr()) })
}

fn kind_of(bus: Option<&str>, form: Option<&str>, class: Option<&str>, name: &str) -> DeviceKind {
    let upper = name.to_uppercase();
    if upper.contains("HDMI") || upper.contains("DISPLAYPORT") {
        return DeviceKind::Hdmi;
    }
    match (bus, form) {
        (Some("usb"), _) => DeviceKind::Usb,
        (Some("bluetooth"), _) => DeviceKind::Bluetooth,
        (_, Some("internal")) => DeviceKind::BuiltIn,
        (Some(_), _) => DeviceKind::Unknown,
        _ if class == Some("sound") => DeviceKind::Unknown,
        _ => DeviceKind::Virtual,
    }
}

fn node(a: &Api, i: &NodeInfo) -> Option<Node> {
    let name = text(i.name)?;
    let description = text(i.description)
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(|| name.clone());
    let p = |k: &str| prop(a, i.proplist, k);
    let number = |keys: [&str; 2]| keys.iter().find_map(|k| p(k)?.trim().parse::<u32>().ok());
    let card = number(["alsa.card", "api.alsa.pcm.card"]);
    let device = number(["alsa.device", "api.alsa.pcm.device"]);
    Some(Node {
        index: i.index,
        kind: kind_of(
            p("device.bus").as_deref(),
            p("device.form_factor").as_deref(),
            p("device.class").as_deref(),
            &format!("{name} {description}"),
        ),
        channels: u16::from(i.sample_spec.channels),
        alsa: card.map(|c| (c, device)),
        name,
        description,
    })
}

extern "C" fn on_sink(_: Ptr, info: *const c_void, eol: c_int, user: Ptr) {
    if eol != 0 || info.is_null() {
        return;
    }
    // SAFETY: `info` is a live pa_sink_info, `user` the Collect of the snapshot being taken on this thread.
    let (i, c) = unsafe { (&*(info as *const NodeInfo), &mut *(user as *mut Collect)) };
    if let Some(n) = node(&c.api, i) {
        c.out.sinks.push(n);
    }
}

extern "C" fn on_source(_: Ptr, info: *const c_void, eol: c_int, user: Ptr) {
    if eol != 0 || info.is_null() {
        return;
    }
    // SAFETY: as in on_sink, with a pa_source_info.
    let (i, c) = unsafe { (&*(info as *const NodeInfo), &mut *(user as *mut Collect)) };
    // the monitor of an output is not an input device
    if i.monitor != PA_INVALID_INDEX {
        return;
    }
    if let Some(n) = node(&c.api, i) {
        c.out.sources.push(n);
    }
}

extern "C" fn on_card(_: Ptr, info: *const c_void, eol: c_int, user: Ptr) {
    if eol != 0 || info.is_null() {
        return;
    }
    // SAFETY: as in on_sink, with a pa_card_info.
    let (i, c) = unsafe { (&*(info as *const CardInfo), &mut *(user as *mut Collect)) };
    let n: Option<u32> = ["alsa.card", "api.alsa.card"]
        .iter()
        .find_map(|k| prop(&c.api, i.proplist, k)?.trim().parse().ok());
    c.out.cards.extend(n);
}

extern "C" fn on_server(_: Ptr, info: *const ServerInfo, user: Ptr) {
    if info.is_null() {
        return;
    }
    // SAFETY: a live pa_server_info; `user` as in on_sink.
    let (i, c) = unsafe { (&*info, &mut *(user as *mut Collect)) };
    c.out.pipewire = text(i.server_name).is_some_and(|n| n.contains("PipeWire"));
    c.out.default_sink = text(i.default_sink_name);
    c.out.default_source = text(i.default_source_name);
}

struct Connection {
    api: Api,
    main: Ptr,
    ctx: Ptr,
}

// SAFETY: the main loop and context are only used by one thread at a time: the one that holds the `Mutex` around the
// connection, or the stream thread that owns it.
unsafe impl Send for Connection {}

enum Failure {
    /// Nobody answered: asking again soon costs nothing.
    NoServer,
    /// The server took too long.
    Hangs,
}

impl Connection {
    fn open(api: Api) -> Result<Connection, Failure> {
        let name = CString::new("YamAarStudio").unwrap();
        // SAFETY: documented construction order; everything made here is released by Drop.
        let c = unsafe {
            let main = (api.mainloop_new)();
            if main.is_null() {
                return Err(Failure::NoServer);
            }
            let ctx = (api.context_new)((api.mainloop_api)(main), name.as_ptr());
            if ctx.is_null() {
                (api.mainloop_free)(main);
                return Err(Failure::NoServer);
            }
            Connection { api, main, ctx }
        };
        // SAFETY: live context; default server, never started by us.
        let r = unsafe {
            (api.context_connect)(
                c.ctx,
                std::ptr::null(),
                PA_CONTEXT_NOAUTOSPAWN,
                std::ptr::null(),
            )
        };
        if r < 0 {
            return Err(Failure::NoServer);
        }
        let end = Instant::now() + DEADLINE;
        loop {
            // SAFETY: live context.
            match unsafe { (api.context_state)(c.ctx) } {
                PA_CONTEXT_READY => return Ok(c),
                PA_CONTEXT_FAILED | PA_CONTEXT_TERMINATED => return Err(Failure::NoServer),
                _ => c.step(end)?,
            }
        }
    }

    /// One turn of the main loop, waiting no longer than until `end`.
    fn step(&self, end: Instant) -> Result<(), Failure> {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Failure::Hangs);
        }
        let us = left.as_micros().min(50_000) as c_int;
        // SAFETY: the documented prepare / poll / dispatch sequence on a live main loop.
        let ok = unsafe {
            (self.api.prepare)(self.main, us) >= 0
                && (self.api.poll)(self.main) >= 0
                && (self.api.dispatch)(self.main) >= 0
        };
        if ok {
            Ok(())
        } else {
            Err(Failure::NoServer)
        }
    }

    fn snapshot(&self) -> Result<Snapshot, Failure> {
        let mut c = Box::new(Collect {
            api: self.api,
            out: Snapshot::default(),
        });
        let user = &mut *c as *mut Collect as Ptr;
        // SAFETY: live context; `user` outlives the operations: each one is finished or cancelled before this returns.
        let ops = unsafe {
            [
                (self.api.server_info)(self.ctx, on_server, user),
                (self.api.sinks)(self.ctx, on_sink, user),
                (self.api.sources)(self.ctx, on_source, user),
                (self.api.cards)(self.ctx, on_card, user),
            ]
        };
        let end = Instant::now() + DEADLINE;
        let mut result = if ops.iter().any(|o| o.is_null()) {
            Err(Failure::NoServer)
        } else {
            Ok(())
        };
        while result.is_ok() {
            // SAFETY: live operations and context.
            let (busy, state) = unsafe {
                (
                    ops.iter()
                        .any(|o| (self.api.op_state)(*o) == PA_OPERATION_RUNNING),
                    (self.api.context_state)(self.ctx),
                )
            };
            if state != PA_CONTEXT_READY {
                result = Err(Failure::NoServer);
            } else if !busy {
                break;
            } else {
                result = self.step(end);
            }
        }
        for o in ops.iter().filter(|o| !o.is_null()) {
            // SAFETY: each operation is released once; cancelling a finished one does nothing.
            unsafe {
                (self.api.op_cancel)(*o);
                (self.api.op_unref)(*o);
            }
        }
        result.map(|()| c.out)
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: released once, context before its main loop.
        unsafe {
            (self.api.context_disconnect)(self.ctx);
            (self.api.context_unref)(self.ctx);
            (self.api.mainloop_free)(self.main);
        }
    }
}

#[derive(Default)]
struct State {
    connection: Option<Connection>,
    not_before: Option<Instant>,
    /// The last answer: what a server that hangs is still taken to have.
    last: Option<Snapshot>,
}

/// The server's devices, asked from the control thread.
#[derive(Default)]
pub struct Client(Mutex<State>);

impl Client {
    /// `None` = there is no server (not installed or not running).
    pub fn snapshot(&self) -> Option<Snapshot> {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let hangs = |s: &State| {
            Some(Snapshot {
                hangs: true,
                ..s.last.clone().unwrap_or_default()
            })
        };
        if s.not_before.is_some_and(|t| Instant::now() < t) {
            return hangs(&s);
        }
        s.not_before = None;
        let api = api().ok()?;
        // a lasting connection may have died since (the server was restarted): one new attempt then
        for _ in 0..2 {
            let r = match s.connection.take() {
                Some(c) => c.snapshot().map(|v| (c, v)),
                None => match Connection::open(api) {
                    Ok(c) => c.snapshot().map(|v| (c, v)),
                    Err(Failure::NoServer) => break,
                    Err(e) => Err(e),
                },
            };
            match r {
                Ok((c, v)) => {
                    s.connection = Some(c);
                    s.last = Some(v.clone());
                    return Some(v);
                }
                Err(Failure::NoServer) => {}
                Err(Failure::Hangs) => {
                    s.not_before = Some(Instant::now() + BACK_OFF);
                    return hangs(&s);
                }
            }
        }
        s.last = None;
        None
    }
}

fn error_text(a: &Api, e: c_int) -> String {
    // SAFETY: pa_strerror returns a static string.
    text(unsafe { (a.strerror)(e) }).unwrap_or_else(|| format!("error {e}"))
}

/// One stream with its own connection. Made on the control thread, then only used by the stream's thread.
struct Live {
    c: Connection,
    s: Ptr,
    cfg: StreamConfig,
    direction: Direction,
    /// The number of the device it is on (`PA_INVALID_INDEX` = not known).
    on: Arc<AtomicU32>,
    cancel: Arc<AtomicBool>,
    /// Bytes of the current fragment that were read already (recording).
    used: usize,
}

// SAFETY: moved to the stream's thread as a whole and used only there.
unsafe impl Send for Live {}

impl Live {
    fn open(
        device: Option<&str>,
        cfg: StreamConfig,
        direction: Direction,
        on: Arc<AtomicU32>,
        cancel: Arc<AtomicBool>,
    ) -> AudioResult<Live> {
        let api = api().map_err(AudioError::BackendUnavailable)?;
        let dev = device
            .map(|d| CString::new(d).map_err(|_| AudioError::DeviceNotFound(d.to_string())))
            .transpose()?;
        let silent = || AudioError::BackendUnavailable("the sound server does not answer".into());
        let c = Connection::open(api).map_err(|_| silent())?;
        let spec = SampleSpec {
            format: PA_SAMPLE_FLOAT32LE,
            rate: cfg.sample_rate,
            channels: cfg.channels as u8,
        };
        let period = cfg.period_frames * u32::from(cfg.channels) * 4;
        // the same three periods (at least 20 ms) the ALSA stream keeps
        let min = cfg.sample_rate / 50 * u32::from(cfg.channels) * 4;
        let attr = BufferAttr {
            maxlength: u32::MAX,
            tlength: (period * 3).max(min),
            prebuf: period,
            minreq: period,
            fragsize: period,
        };
        let name = match direction {
            Direction::Output => c"Playback",
            Direction::Input => c"Recording",
        };
        // SAFETY: live context, valid name and sample specification; the server's usual channel order.
        let s = unsafe { (api.stream_new)(c.ctx, name.as_ptr(), &spec, std::ptr::null()) };
        if s.is_null() {
            return Err(AudioError::InvalidConfig(format!(
                "{} Hz, {} channels: {}",
                cfg.sample_rate,
                cfg.channels,
                // SAFETY: live context.
                error_text(&api, unsafe { (api.errno)(c.ctx) })
            )));
        }
        let live = Live {
            c,
            s,
            cfg,
            direction,
            on,
            cancel,
            used: 0,
        };
        let flags = STREAM_FLAGS | if device.is_some() { DONT_MOVE } else { 0 };
        let d = dev.as_ref().map_or(std::ptr::null(), |d| d.as_ptr());
        // SAFETY: a new stream, valid attributes; a NULL device is the server's default.
        let r = unsafe {
            match direction {
                Direction::Output => {
                    (api.stream_play)(s, d, &attr, flags, std::ptr::null(), std::ptr::null())
                }
                Direction::Input => (api.stream_record)(s, d, &attr, flags),
            }
        };
        let refused = |l: &Live| {
            // SAFETY: live context.
            let e = unsafe { (api.errno)(l.c.ctx) };
            let t = format!("{}: {}", device.unwrap_or("default"), error_text(&api, e));
            if e == PA_ERR_NOENTITY {
                AudioError::DeviceNotFound(t)
            } else {
                AudioError::OpenFailed(t)
            }
        };
        if r < 0 {
            return Err(refused(&live));
        }
        let end = Instant::now() + OPENING;
        loop {
            // SAFETY: live stream.
            match unsafe { (api.stream_state)(s) } {
                PA_STREAM_READY => break,
                PA_STREAM_FAILED | PA_STREAM_TERMINATED => return Err(refused(&live)),
                _ => live.c.step(end).map_err(|_| silent())?,
            }
        }
        live.look();
        Ok(live)
    }

    /// Notes which device the stream is on now.
    fn look(&self) {
        // SAFETY: live stream; the answer is kept by the library, nothing is asked of the server.
        let i = unsafe { (self.c.api.stream_device)(self.s) };
        self.on.store(i, Relaxed);
    }

    /// Handles what the server sent and checks that the stream still exists. `wait` = until something comes, but not long.
    fn turn(&self, wait: bool) -> AudioResult<()> {
        let end = Instant::now() + Duration::from_millis(if wait { 50 } else { 0 });
        if wait {
            // running into the end of the short wait is no failure; whether there is progress is checked by the caller
            let _ = self.c.step(end);
        } else {
            // everything that is there, but no more than a burst
            for _ in 0..64 {
                // SAFETY: one turn of a live main loop that does not wait.
                let handled = unsafe {
                    (self.c.api.prepare)(self.c.main, 0) >= 0
                        && (self.c.api.poll)(self.c.main) >= 0
                        && (self.c.api.dispatch)(self.c.main) > 0
                };
                if !handled {
                    break;
                }
            }
        }
        if self.cancel.load(Acquire) {
            return Err(AudioError::StreamFailed("the stream was closed".into()));
        }
        // SAFETY: live context and stream.
        let (context, stream) = unsafe {
            (
                (self.c.api.context_state)(self.c.ctx),
                (self.c.api.stream_state)(self.s),
            )
        };
        if context != PA_CONTEXT_READY {
            return Err(AudioError::StreamFailed("the sound server stopped".into()));
        }
        if stream != PA_STREAM_READY {
            return Err(AudioError::StreamFailed(
                "the device was disconnected".into(),
            ));
        }
        Ok(())
    }

    fn failed(&self, what: &str) -> AudioError {
        // SAFETY: live context.
        let e = unsafe { (self.c.api.errno)(self.c.ctx) };
        AudioError::StreamFailed(format!("{what}: {}", error_text(&self.c.api, e)))
    }

    fn latency(&self) -> Option<u32> {
        let (mut us, mut negative) = (0u64, 0);
        // SAFETY: live stream; no figure yet is an error answer.
        let r = unsafe { (self.c.api.stream_latency)(self.s, &mut us, &mut negative) };
        (r >= 0).then(|| {
            let us = if negative != 0 { 0 } else { us };
            (us.saturating_mul(u64::from(self.cfg.sample_rate)) / 1_000_000).min(1 << 24) as u32
        })
    }

    /// Forgets what is queued from before a pause.
    fn rewind(&mut self) -> AudioResult<()> {
        self.turn(false)?;
        // SAFETY: live stream.
        let op =
            unsafe { (self.c.api.stream_flush)(self.s, std::ptr::null(), std::ptr::null_mut()) };
        if !op.is_null() {
            let end = Instant::now() + Duration::from_millis(500);
            let mut result = Ok(());
            // SAFETY: a live operation, released once below.
            while result.is_ok()
                && Instant::now() < end
                && unsafe { (self.c.api.op_state)(op) } == PA_OPERATION_RUNNING
            {
                result = self.turn(true);
            }
            // SAFETY: as above.
            unsafe { (self.c.api.op_unref)(op) };
            result?;
        }
        if self.direction == Direction::Input {
            self.used = 0;
            while self.fragment()?.is_some() {
                // SAFETY: gives back the fragment that was just looked at.
                unsafe { (self.c.api.discard)(self.s) };
            }
        }
        Ok(())
    }

    /// The oldest recorded fragment: (data, bytes); a hole has no data. `None` = nothing recorded yet.
    fn fragment(&self) -> AudioResult<Option<(*const u8, usize)>> {
        let (mut p, mut n) = (std::ptr::null(), 0usize);
        // SAFETY: live recording stream; the data stays valid until pa_stream_drop.
        if unsafe { (self.c.api.peek)(self.s, &mut p, &mut n) } < 0 {
            return Err(self.failed("the sound server stopped recording"));
        }
        Ok((n > 0).then_some((p as *const u8, n)))
    }

    fn write(&mut self, x: &[f32]) -> AudioResult<()> {
        let all = std::mem::size_of_val(x);
        let frame = usize::from(self.cfg.channels) * 4;
        let mut done = 0;
        let mut progress = Instant::now();
        self.turn(false)?;
        while done < all {
            // SAFETY: live playback stream.
            let room = unsafe { (self.c.api.writable)(self.s) };
            if room == usize::MAX {
                return Err(self.failed("the sound server stopped playing"));
            }
            let n = room.min(all - done) / frame * frame;
            if n > 0 {
                // SAFETY: `n` readable bytes at this offset; the library copies them (no free function).
                let r = unsafe {
                    (self.c.api.write)(
                        self.s,
                        (x.as_ptr() as *const u8).add(done) as *const c_void,
                        n,
                        std::ptr::null(),
                        0,
                        0,
                    )
                };
                if r < 0 {
                    return Err(self.failed("the sound server stopped playing"));
                }
                done += n;
                progress = Instant::now();
                // sends it
                self.turn(false)?;
                continue;
            }
            if progress.elapsed() > STUCK {
                return Err(AudioError::StreamFailed(
                    "the sound server does not answer".into(),
                ));
            }
            self.turn(true)?;
        }
        Ok(())
    }

    fn read(&mut self, x: &mut [f32]) -> AudioResult<()> {
        let all = std::mem::size_of_val(x);
        let mut done = 0;
        let mut progress = Instant::now();
        self.turn(false)?;
        while done < all {
            let Some((p, len)) = self.fragment()? else {
                if progress.elapsed() > STUCK {
                    return Err(AudioError::StreamFailed(
                        "the sound server gives no input".into(),
                    ));
                }
                self.turn(true)?;
                continue;
            };
            let n = (len - self.used).min(all - done);
            // SAFETY: `x` has `all - done` writable bytes left; the fragment has `len - used` readable ones, or is a hole.
            unsafe {
                let to = (x.as_mut_ptr() as *mut u8).add(done);
                if p.is_null() {
                    std::ptr::write_bytes(to, 0, n);
                } else {
                    std::ptr::copy_nonoverlapping(p.add(self.used), to, n);
                }
            }
            done += n;
            self.used += n;
            progress = Instant::now();
            if self.used == len {
                // SAFETY: the fragment looked at above was read completely.
                unsafe { (self.c.api.discard)(self.s) };
                self.used = 0;
            }
        }
        Ok(())
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        // SAFETY: released once, before the connection.
        unsafe {
            (self.c.api.stream_disconnect)(self.s);
            (self.c.api.stream_unref)(self.s);
        }
    }
}

pub(crate) struct PulseSink(Live);

impl Sink for PulseSink {
    fn prepare(&mut self) -> AudioResult<()> {
        self.0.rewind()
    }
    fn write_period(&mut self, x: &[f32]) -> AudioResult<WriteReport> {
        self.0.write(x)?;
        self.0.look();
        let l = self.0.latency();
        Ok(WriteReport {
            xruns: 0,
            latency_frames: l.unwrap_or(0),
            measured: l.is_some(),
        })
    }
}

pub(crate) struct PulseSource(Live);

impl Source for PulseSource {
    fn prepare(&mut self) -> AudioResult<()> {
        self.0.rewind()
    }
    fn read_period(&mut self, x: &mut [f32]) -> AudioResult<ReadReport> {
        self.0.read(x)?;
        self.0.look();
        let l = self.0.latency();
        Ok(ReadReport {
            xruns: 0,
            latency_frames: l.unwrap_or(0),
            measured: l.is_some(),
        })
    }
}

/// `on` receives the number of the device the stream is on; `cancel` ends its waits.
pub(crate) fn open_sink(
    device: Option<&str>,
    cfg: StreamConfig,
    on: Arc<AtomicU32>,
    cancel: Arc<AtomicBool>,
) -> AudioResult<PulseSink> {
    Live::open(device, cfg, Direction::Output, on, cancel).map(PulseSink)
}

pub(crate) fn open_source(
    device: Option<&str>,
    cfg: StreamConfig,
    on: Arc<AtomicU32>,
    cancel: Arc<AtomicBool>,
) -> AudioResult<PulseSource> {
    Live::open(device, cfg, Direction::Input, on, cancel).map(PulseSource)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    /// The offsets the C compiler gives these fields with the libpulse 16.1 headers on x86-64 (printed with `offsetof`).
    #[test]
    #[cfg(target_pointer_width = "64")]
    fn the_structs_have_the_layout_of_the_c_library() {
        assert_eq!(offset_of!(NodeInfo, description), 16);
        assert_eq!(offset_of!(NodeInfo, sample_spec), 24);
        assert_eq!(offset_of!(NodeInfo, channel_map), 36);
        assert_eq!(offset_of!(NodeInfo, mute), 304);
        assert_eq!(offset_of!(NodeInfo, monitor), 308);
        assert_eq!(offset_of!(NodeInfo, latency), 320);
        assert_eq!(offset_of!(NodeInfo, proplist), 344);
        assert_eq!(offset_of!(CardInfo, name), 8);
        assert_eq!(offset_of!(CardInfo, driver), 24);
        assert_eq!(offset_of!(CardInfo, proplist), 56);
        assert_eq!(offset_of!(ServerInfo, server_name), 24);
        assert_eq!(offset_of!(ServerInfo, default_sink_name), 48);
        assert_eq!(offset_of!(ServerInfo, default_source_name), 56);
        assert_eq!(std::mem::size_of::<SampleSpec>(), 12);
        assert_eq!(std::mem::size_of::<BufferAttr>(), 20);
    }

    #[test]
    fn the_kind_comes_from_what_the_server_says() {
        let k = |b, f, c, n| kind_of(b, f, c, n);
        assert_eq!(k(Some("usb"), None, Some("sound"), "x"), DeviceKind::Usb);
        assert_eq!(
            k(Some("pci"), Some("internal"), Some("sound"), "x"),
            DeviceKind::BuiltIn
        );
        assert_eq!(
            k(Some("pci"), None, None, "alsa_output.pci.hdmi-stereo"),
            DeviceKind::Hdmi
        );
        assert_eq!(k(Some("pci"), None, None, "x"), DeviceKind::Unknown);
        assert_eq!(k(Some("bluetooth"), None, None, "x"), DeviceKind::Bluetooth);
        assert_eq!(k(None, None, None, "Null Output"), DeviceKind::Virtual);
    }
}
