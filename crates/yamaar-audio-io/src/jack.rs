//! Linux: a running JACK server (`libjack.so.0`, loaded at run time). A server is never started.
//!
//! A JACK "device" is a client that owns physical ports (`system` with jackd). JACK has one sample rate and one buffer size for
//! everybody, so exactly these are offered. The stream's callback runs on JACK's real-time thread; its buffers are made before
//! the client is activated and nothing is allocated afterwards.
//! PipeWire's replacement of this library shows the same devices as its PulseAudio side, so it is not used (`Client::snapshot`).
//!
//! **When a server ends**, libjack2 (1.9.21, `JackLibGlobals::Init`) closes and deletes *every* client of the process inside the
//! next `jack_client_open`. Their owners are not told: the pointers dangle, and the threads that would have reported the loss are
//! gone. So the clients belong to one list here (`Lib`), and a client is only used or closed under its lock while it is listed.
//! `Handle::open` closes the clients of a lost server itself, before libjack can.
#![allow(unsafe_code)]

use crate::capture::{CaptureStream, ReadReport, Source};
use crate::device::*;
use crate::dl::{sym, Library};
use crate::error::{AudioError, AudioResult};
use crate::handoff::{Handoff, Popped};
use std::ffi::{c_char, c_int, c_ulong, c_void, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

type Ptr = *mut c_void;
type ProcessCb = extern "C" fn(u32, Ptr) -> c_int;
type XrunCb = extern "C" fn(Ptr) -> c_int;
type ShutdownCb = extern "C" fn(Ptr);

const NO_START_SERVER: c_int = 1;
const IS_INPUT: c_ulong = 1;
const IS_OUTPUT: c_ulong = 2;
const IS_PHYSICAL: c_ulong = 4;
/// The largest buffer JACK is prepared for; a longer one is played as silence.
const MAX_FRAMES: usize = 16384;
/// How often a server that was not running is looked for.
const LOOK_AGAIN: Duration = Duration::from_secs(5);
const INPUT_QUEUE_PERIODS: usize = 8;

#[derive(Clone, Copy)]
struct Api {
    // variadic in C; without JackServerName no further argument is read
    open: unsafe extern "C" fn(*const c_char, c_int, *mut c_int, ...) -> Ptr,
    close: unsafe extern "C" fn(Ptr) -> c_int,
    rate: unsafe extern "C" fn(Ptr) -> u32,
    buffer: unsafe extern "C" fn(Ptr) -> u32,
    set_process: unsafe extern "C" fn(Ptr, ProcessCb, Ptr) -> c_int,
    set_xrun: unsafe extern "C" fn(Ptr, XrunCb, Ptr) -> c_int,
    on_shutdown: unsafe extern "C" fn(Ptr, ShutdownCb, Ptr),
    activate: unsafe extern "C" fn(Ptr) -> c_int,
    register: unsafe extern "C" fn(Ptr, *const c_char, *const c_char, c_ulong, c_ulong) -> Ptr,
    port_buffer: unsafe extern "C" fn(Ptr, u32) -> Ptr,
    port_name: unsafe extern "C" fn(Ptr) -> *const c_char,
    port_by_name: unsafe extern "C" fn(Ptr, *const c_char) -> Ptr,
    port_aliases: unsafe extern "C" fn(Ptr, *const *mut c_char) -> c_int,
    name_size: unsafe extern "C" fn() -> c_int,
    ports: unsafe extern "C" fn(Ptr, *const c_char, *const c_char, c_ulong) -> *mut *const c_char,
    connect: unsafe extern "C" fn(Ptr, *const c_char, *const c_char) -> c_int,
    free: unsafe extern "C" fn(Ptr),
    client_name: unsafe extern "C" fn(Ptr) -> *mut c_char,
    uuid_of: unsafe extern "C" fn(Ptr, *const c_char) -> *mut c_char,
}

extern "C" fn quiet(_: *const c_char) {}

fn load() -> Result<Api, String> {
    let l = Library::open("libjack.so.0")?;
    if l.file_of("jack_client_open")
        .is_some_and(|f| f.to_string_lossy().contains("pipewire"))
    {
        return Err("PipeWire's JACK library: its devices are listed by the sound server".into());
    }
    type Report = unsafe extern "C" fn(extern "C" fn(*const c_char));
    let (e, i): (Report, Report) = (
        sym!(l, "jack_set_error_function"),
        sym!(l, "jack_set_info_function"),
    );
    // SAFETY: `quiet` is a plain function; without it "server not running" would be printed at every look.
    unsafe {
        e(quiet);
        i(quiet);
    }
    Ok(Api {
        open: sym!(l, "jack_client_open"),
        close: sym!(l, "jack_client_close"),
        rate: sym!(l, "jack_get_sample_rate"),
        buffer: sym!(l, "jack_get_buffer_size"),
        set_process: sym!(l, "jack_set_process_callback"),
        set_xrun: sym!(l, "jack_set_xrun_callback"),
        on_shutdown: sym!(l, "jack_on_shutdown"),
        activate: sym!(l, "jack_activate"),
        register: sym!(l, "jack_port_register"),
        port_buffer: sym!(l, "jack_port_get_buffer"),
        port_name: sym!(l, "jack_port_name"),
        port_by_name: sym!(l, "jack_port_by_name"),
        port_aliases: sym!(l, "jack_port_get_aliases"),
        name_size: sym!(l, "jack_port_name_size"),
        ports: sym!(l, "jack_get_ports"),
        connect: sym!(l, "jack_connect"),
        free: sym!(l, "jack_free"),
        client_name: sym!(l, "jack_get_client_name"),
        uuid_of: sym!(l, "jack_get_uuid_for_client_name"),
    })
}

fn api() -> Result<Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(load).clone()
}

/// A client with physical ports.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub client: String,
    pub ports: Vec<String>,
    /// The ALSA card the ports say they belong to (`hw:PCH` in an alias), when they do.
    pub alsa: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub outputs: Vec<Node>,
    pub inputs: Vec<Node>,
    pub rate: u32,
    pub buffer: u32,
}

/// "hw:PCH" / "hw:0" inside a port alias such as `alsa_pcm:hw:PCH:out1`: the card part.
fn card_in_alias(alias: &str) -> Option<String> {
    let rest = &alias[alias.find("hw:")? + 3..];
    let card: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .collect();
    (!card.is_empty()).then_some(card)
}

/// Ports `client:port` grouped by client, in the order JACK lists them.
fn group(ports: Vec<(String, Option<String>)>) -> Vec<Node> {
    let mut v: Vec<Node> = Vec::new();
    for (p, alsa) in ports {
        let Some((client, _)) = p.rsplit_once(':') else {
            continue;
        };
        match v.iter_mut().find(|n| n.client == client) {
            Some(n) => n.ports.push(p),
            None => v.push(Node {
                client: client.to_string(),
                alsa,
                ports: vec![p],
            }),
        }
    }
    v
}

/// What JACK's threads tell about one client. They hold a pointer to it until the client is closed.
struct Told {
    /// The server is gone. One flag for all clients of a server: the first that notices it tells everybody.
    gone: Arc<AtomicBool>,
    /// The thread that brought this client's own notice, and the one that asks for audio; 0 before that.
    notice: AtomicU32,
    audio: AtomicU32,
    /// Given up without being closed: its threads may still run.
    forgotten: AtomicBool,
}

struct Listed {
    p: Ptr,
    told: Arc<Told>,
}
// SAFETY: JACK's client functions may be called from any thread; `p` is only used under the lock of LIB.
unsafe impl Send for Listed {}

/// Every client that is open, all of one server.
#[derive(Default)]
struct Lib {
    gone: Arc<AtomicBool>,
    clients: Vec<Listed>,
}

fn lib() -> MutexGuard<'static, Lib> {
    static LIB: OnceLock<Mutex<Lib>> = OnceLock::new();
    LIB.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

impl Lib {
    /// Does the server still answer this client? Asked over its socket, so it is right before any notice arrives.
    fn answers(api: &Api, c: &Listed) -> bool {
        // SAFETY: a listed client under the lock; its name is a C string, the answer is released with jack_free.
        unsafe {
            let id = (api.uuid_of)(c.p, (api.client_name)(c.p));
            if !id.is_null() {
                (api.free)(id as Ptr);
            }
            !id.is_null()
        }
    }

    /// Closes a client that was taken off the list.
    fn close(api: &Api, c: Listed) {
        if !c.told.gone.load(Acquire) && !Lib::answers(api, &c) {
            c.told.gone.store(true, Release);
        }
        if c.told.gone.load(Acquire) {
            settle(&c.told);
        }
        // SAFETY: it was listed, so it is alive, and it is closed once. Its threads have ended when this returns.
        unsafe { (api.close)(c.p) };
    }

    /// The clients of a server that is gone are closed, and the next client starts a new list.
    fn leave(&mut self, api: &Api) {
        self.gone.store(true, Release);
        for c in std::mem::take(&mut self.clients) {
            Lib::close(api, c);
        }
    }

    /// What a client that is opened now has to be told. A flag of clients that are all closed is not taken over: it can be set.
    fn told(&mut self) -> Arc<Told> {
        if self.clients.is_empty() {
            self.gone = Arc::default();
        }
        Arc::new(Told {
            gone: self.gone.clone(),
            notice: AtomicU32::new(0),
            audio: AtomicU32::new(0),
            forgotten: AtomicBool::new(false),
        })
    }

    /// The same as `leave` when libjack may have deleted them: they are not touched again.
    fn forget(&mut self) {
        self.gone.store(true, Release);
        for c in &self.clients {
            c.told.forgotten.store(true, Release);
        }
        // JACK's threads could still hold the pointers
        std::mem::forget(std::mem::take(&mut self.clients));
    }
}

/// How long the threads of a lost server's client are waited for; they need a few milliseconds.
const SETTLE: Duration = Duration::from_secs(1);

/// Closing cancels the client's threads wherever they are. With a lost server nothing else keeps them out of our callbacks, and a
/// notice still on its way would make libjack take the *next* server for lost. So the notice is awaited, its thread has to
/// end, and the audio thread has to end or to sleep (it waits for a cycle that never comes).
fn settle(t: &Told) {
    let end = Instant::now() + SETTLE;
    let wait = |done: &mut dyn FnMut() -> bool| {
        while !done() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    wait(&mut || t.notice.load(Acquire) != 0);
    let notice = t.notice.load(Acquire);
    wait(&mut || notice == 0 || thread_state(notice).is_none());
    let audio = t.audio.load(Acquire);
    let mut quiet = 0;
    wait(&mut || {
        quiet = match thread_state(audio) {
            _ if audio == 0 => return true,
            None => return true,
            Some('S') => quiet + 1,
            Some(_) => 0,
        };
        quiet >= 5
    });
}

/// 'R' running, 'S' sleeping, ... of a thread of this process; `None` when it has ended.
fn thread_state(id: u32) -> Option<char> {
    let s = std::fs::read_to_string(format!("/proc/self/task/{id}/stat")).ok()?;
    s.rsplit_once(") ")?.1.chars().next()
}

/// The calling thread's id. Allocates nothing: it is asked on JACK's audio thread, once.
fn thread_id() -> u32 {
    extern "C" {
        fn readlink(path: *const c_char, buf: *mut c_char, size: usize) -> isize;
    }
    let mut b = [0u8; 64];
    // SAFETY: a C string and a buffer with its size.
    let n = unsafe {
        readlink(
            c"/proc/thread-self".as_ptr(),
            b.as_mut_ptr() as *mut c_char,
            b.len(),
        )
    };
    // "<process>/task/<thread>"
    let n = n.clamp(0, b.len() as isize) as usize;
    b[..n]
        .rsplit(|c| *c == b'/')
        .next()
        .unwrap_or_default()
        .iter()
        .fold(0, |v: u32, c| {
            v.wrapping_mul(10).wrapping_add(c.wrapping_sub(b'0') as u32)
        })
}

struct Handle {
    api: Api,
    told: Arc<Told>,
    /// What the client's callbacks use: released after the client is closed.
    keep: Option<Box<dyn Send>>,
}

extern "C" fn on_gone(user: Ptr) {
    // SAFETY: `user` points into the Arc that is kept until the client is closed.
    let t = unsafe { &*(user as *const Told) };
    t.gone.store(true, Release);
    t.notice.store(thread_id().max(1), Release);
}

impl Handle {
    fn open(name: &str) -> Result<Handle, String> {
        let api = api()?;
        let n = CString::new(name).map_err(|_| "bad client name".to_string())?;
        let mut lib = lib();
        if lib
            .clients
            .first()
            .is_some_and(|c| lib.gone.load(Acquire) || !Lib::answers(&api, c))
        {
            lib.leave(&api);
        }
        let mut status = 0;
        // SAFETY: valid name and out-pointer; the server is not started by this.
        let p = unsafe { (api.open)(n.as_ptr(), NO_START_SERVER, &mut status) };
        // the server ended since the question above: libjack may have deleted the others in there
        if let Some(c) = lib.clients.first() {
            // SAFETY: libjack answers from its global state, which it deleted together with the clients, and not from `p`.
            let deleted = p.is_null() && unsafe { (api.buffer)(c.p) } == 0;
            if deleted || (!p.is_null() && lib.gone.load(Acquire)) {
                lib.forget();
            }
        }
        if p.is_null() {
            return Err("no JACK server is running".into());
        }
        let told = lib.told();
        // SAFETY: a live client that is not active yet; `told` outlives it.
        unsafe { (api.on_shutdown)(p, on_gone, Arc::as_ptr(&told) as Ptr) };
        lib.clients.push(Listed {
            p,
            told: told.clone(),
        });
        // a loss before the callback was set is never reported
        if !lib.clients.last().is_some_and(|c| Lib::answers(&api, c)) {
            lib.leave(&api);
            return Err("the JACK server stopped".into());
        }
        Ok(Handle {
            api,
            told,
            keep: None,
        })
    }

    fn gone(&self) -> bool {
        self.told.gone.load(Acquire)
    }

    /// Calls libjack with the client, unless it was closed because its server is gone.
    fn with<R>(&self, f: impl FnOnce(&Api, Ptr) -> R) -> Option<R> {
        let lib = lib();
        let c = lib
            .clients
            .iter()
            .find(|c| Arc::ptr_eq(&c.told, &self.told))?;
        Some(f(&self.api, c.p))
    }

    fn physical(a: &Api, client: Ptr, flags: c_ulong) -> Vec<Node> {
        let kind = c"32 bit float mono audio";
        let mut found = Vec::new();
        // SAFETY: live client; the array is NULL-terminated, holds C strings, and is released with jack_free.
        unsafe {
            let list = (a.ports)(client, std::ptr::null(), kind.as_ptr(), flags | IS_PHYSICAL);
            if list.is_null() {
                return Vec::new();
            }
            let mut i = 0;
            while !(*list.add(i)).is_null() {
                let c = *list.add(i);
                found.push((
                    CStr::from_ptr(c).to_string_lossy().into_owned(),
                    Handle::alias(a, client, c),
                ));
                i += 1;
            }
            (a.free)(list as Ptr);
        }
        group(found)
    }

    fn alias(a: &Api, client: Ptr, port: *const c_char) -> Option<String> {
        // SAFETY: two buffers of the size JACK asks for; it writes NUL-terminated strings into them.
        unsafe {
            let p = (a.port_by_name)(client, port);
            if p.is_null() {
                return None;
            }
            let size = (a.name_size)().max(1) as usize;
            let mut b = [vec![0u8; size], vec![0u8; size]];
            let ptrs = [
                b[0].as_mut_ptr() as *mut c_char,
                b[1].as_mut_ptr() as *mut c_char,
            ];
            let n = (a.port_aliases)(p, ptrs.as_ptr()).clamp(0, 2) as usize;
            b.iter().take(n).find_map(|s| {
                let end = s.iter().position(|c| *c == 0).unwrap_or(s.len());
                card_in_alias(&String::from_utf8_lossy(&s[..end]))
            })
        }
    }

    /// Sample rate and buffer size.
    fn numbers(a: &Api, client: Ptr) -> (u32, u32) {
        // SAFETY: live client.
        unsafe { ((a.rate)(client), (a.buffer)(client)) }
    }

    fn activate(&self) -> bool {
        // SAFETY: live client with its callback set.
        self.with(|a, p| unsafe { (a.activate)(p) }) == Some(0)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let mut lib = lib();
        // not listed: it was closed with its server
        let at = lib
            .clients
            .iter()
            .position(|c| Arc::ptr_eq(&c.told, &self.told));
        if let Some(i) = at {
            let c = lib.clients.remove(i);
            Lib::close(&self.api, c);
        }
        if self.told.forgotten.load(Acquire) {
            std::mem::forget(self.keep.take());
        }
        // otherwise `keep` is released now, with the other fields
    }
}

#[derive(Default)]
struct State {
    handle: Option<Handle>,
    not_before: Option<Instant>,
}

/// The server's devices, asked from the control thread through one client that is never activated (it is not part of the
/// audio graph, so looking does not disturb anybody's sound).
#[derive(Default)]
pub struct Client(Mutex<State>);

impl Client {
    pub fn snapshot(&self) -> Option<Snapshot> {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if s.handle.as_ref().is_some_and(Handle::gone) {
            s.handle = None;
        }
        if s.handle.is_none() {
            if s.not_before.is_some_and(|t| Instant::now() < t) {
                return None;
            }
            match Handle::open("YamAarStudio-devices") {
                Ok(h) => s.handle = Some(h),
                Err(_) => {
                    s.not_before = Some(Instant::now() + LOOK_AGAIN);
                    return None;
                }
            }
        }
        s.handle.as_ref()?.with(|a, p| {
            let (rate, buffer) = Handle::numbers(a, p);
            Snapshot {
                // a port that takes audio in is where we play to
                outputs: Handle::physical(a, p, IS_INPUT),
                inputs: Handle::physical(a, p, IS_OUTPUT),
                rate,
                buffer,
            }
        })
    }
}

/// What JACK's thread uses. Lives in a Box that outlives the client.
struct OutCtx {
    port_buffer: unsafe extern "C" fn(Ptr, u32) -> Ptr,
    ports: Vec<Ptr>,
    cb: Box<dyn AudioCallback>,
    mix: Vec<f32>,
    running: Arc<AtomicBool>,
    poisoned: Arc<AtomicBool>,
    xruns: Arc<AtomicU64>,
    told: Arc<Told>,
}

/// On the audio thread, before anything else of ours runs there.
fn name_audio_thread(t: &Told) {
    if t.audio.load(Relaxed) == 0 {
        t.audio.store(thread_id(), Release);
    }
}

extern "C" fn on_xrun(user: Ptr) -> c_int {
    // SAFETY: points into an Arc that outlives the client.
    unsafe { &*(user as *const AtomicU64) }.fetch_add(1, Relaxed);
    0
}

extern "C" fn on_output(frames: u32, user: Ptr) -> c_int {
    // SAFETY: `user` is the OutCtx of this client; JACK calls this from one thread and never after jack_client_close.
    let c = unsafe { &mut *(user as *mut OutCtx) };
    name_audio_thread(&c.told);
    let (n, ch) = (frames as usize, c.ports.len());
    let sound = c.running.load(Acquire) && !c.poisoned.load(Relaxed) && n * ch <= c.mix.len();
    if sound {
        let mix = &mut c.mix[..n * ch];
        if catch_unwind(AssertUnwindSafe(|| c.cb.process(mix, ch))).is_err() {
            c.poisoned.store(true, Release);
            mix.fill(0.0);
        }
    }
    for (k, port) in c.ports.iter().enumerate() {
        // SAFETY: a registered port of this client; its buffer holds `frames` floats during this callback.
        let out = unsafe {
            let b = (c.port_buffer)(*port, frames) as *mut f32;
            if b.is_null() {
                continue;
            }
            std::slice::from_raw_parts_mut(b, n)
        };
        if sound {
            for (o, f) in out.iter_mut().zip(c.mix.chunks_exact(ch)) {
                *o = f[k];
            }
        } else {
            out.fill(0.0);
        }
    }
    0
}

struct JackOutput {
    handle: Handle,
    cfg: StreamConfig,
    running: Arc<AtomicBool>,
    poisoned: Arc<AtomicBool>,
    xruns: Arc<AtomicU64>,
    told: bool,
    device: String,
}

// SAFETY: moved to the control thread before the client is activated and then only touched by JACK's thread.
unsafe impl Send for OutCtx {}

impl OutputStream for JackOutput {
    fn start(&mut self) -> AudioResult<()> {
        if self.handle.gone() {
            return Err(AudioError::StreamFailed("the JACK server stopped".into()));
        }
        self.running.store(true, Release);
        Ok(())
    }
    fn stop(&mut self) -> AudioResult<()> {
        self.running.store(false, Release);
        Ok(())
    }
    fn config(&self) -> StreamConfig {
        self.cfg
    }
    fn latency_frames(&self) -> u32 {
        // jackd's usual two periods; not asked of the ports
        self.cfg.period_frames * 2
    }
    fn latency_source(&self) -> LatencySource {
        LatencySource::Estimated
    }
    fn device_id(&self) -> Option<String> {
        Some(self.device.clone())
    }
    fn driver(&self) -> &'static str {
        "jack"
    }
    fn xruns(&self) -> u64 {
        self.xruns.load(Relaxed)
    }
    fn take_error(&mut self) -> Option<AudioError> {
        take_error(&self.handle, &self.poisoned, &mut self.told)
    }
}

fn take_error(h: &Handle, poisoned: &AtomicBool, told: &mut bool) -> Option<AudioError> {
    let e = if h.gone() {
        AudioError::StreamFailed("the JACK server stopped".into())
    } else if poisoned.load(Acquire) {
        AudioError::CallbackPanicked
    } else {
        return None;
    };
    (!std::mem::replace(told, true)).then_some(e)
}

/// Opens a client with one port per channel, set up but not active yet.
fn new_client(cfg: StreamConfig, name: &str, flags: c_ulong) -> AudioResult<(Handle, Vec<Ptr>)> {
    let h = Handle::open("YamAarStudio").map_err(AudioError::BackendUnavailable)?;
    let stopped = || AudioError::OpenFailed("the JACK server stopped".into());
    let (rate, buffer) = h.with(Handle::numbers).ok_or_else(stopped)?;
    if rate != cfg.sample_rate || buffer != cfg.period_frames {
        return Err(AudioError::InvalidConfig(format!(
            "JACK runs at {rate} Hz with {buffer} frames; {} Hz with {} frames was asked",
            cfg.sample_rate, cfg.period_frames
        )));
    }
    let mut ports = Vec::new();
    for k in 1..=cfg.channels {
        let n = CString::new(format!("{name}_{k}")).unwrap();
        // SAFETY: live client, valid strings.
        let register = |a: &Api, p| unsafe {
            (a.register)(p, n.as_ptr(), c"32 bit float mono audio".as_ptr(), flags, 0)
        };
        let p = h.with(register).ok_or_else(stopped)?;
        if p.is_null() {
            return Err(AudioError::OpenFailed("JACK gave no port".into()));
        }
        ports.push(p);
    }
    Ok((h, ports))
}

/// Joins our ports to the device's, first to first. A mono stream goes to the first two outputs.
fn join(h: &Handle, ours: &[Ptr], theirs: &[String], playing: bool) -> AudioResult<()> {
    let pairs: Vec<(Ptr, &String)> = if playing && ours.len() == 1 {
        theirs.iter().take(2).map(|t| (ours[0], t)).collect()
    } else {
        ours.iter().copied().zip(theirs).collect()
    };
    for (port, other) in pairs {
        let other = CString::new(other.as_str()).unwrap_or_default();
        // SAFETY: live client and port; both names are valid C strings. An existing connection is not an error.
        let r = h.with(|a, p| unsafe {
            let mine = (a.port_name)(port);
            if playing {
                (a.connect)(p, mine, other.as_ptr())
            } else {
                (a.connect)(p, other.as_ptr(), mine)
            }
        });
        if !matches!(r, Some(0 | 17)) {
            return Err(AudioError::OpenFailed(format!(
                "JACK could not connect to {other:?}"
            )));
        }
    }
    Ok(())
}

pub(crate) fn open_output(
    device: &Node,
    cfg: StreamConfig,
    cb: Box<dyn AudioCallback>,
) -> AudioResult<Box<dyn OutputStream>> {
    let (mut handle, ports) = new_client(cfg, "out", IS_OUTPUT)?;
    let (running, poisoned, xruns) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicU64::new(0)),
    );
    let mut ctx = Box::new(OutCtx {
        port_buffer: handle.api.port_buffer,
        mix: vec![0.0; MAX_FRAMES * ports.len()],
        ports: ports.clone(),
        cb,
        running: running.clone(),
        poisoned: poisoned.clone(),
        xruns: xruns.clone(),
        told: handle.told.clone(),
    });
    // SAFETY: the client is not active, so nothing is called yet; `ctx` and `xruns` outlive it (the handle keeps them).
    let r = handle.with(|a, p| unsafe {
        (a.set_xrun)(p, on_xrun, Arc::as_ptr(&ctx.xruns) as Ptr);
        (a.set_process)(p, on_output, &mut *ctx as *mut OutCtx as Ptr)
    });
    handle.keep = Some(Box::new((ctx, xruns.clone())));
    let out = JackOutput {
        handle,
        cfg,
        running,
        poisoned,
        xruns,
        told: false,
        device: format!("jack:{}", device.client),
    };
    if r != Some(0) || !out.handle.activate() {
        return Err(AudioError::OpenFailed("JACK refused the client".into()));
    }
    join(&out.handle, &ports, &device.ports, true)?;
    Ok(Box::new(out))
}

struct InCtx {
    port_buffer: unsafe extern "C" fn(Ptr, u32) -> Ptr,
    ports: Vec<Ptr>,
    mix: Vec<f32>,
    handoff: Arc<Handoff>,
    told: Arc<Told>,
}

extern "C" fn on_input(frames: u32, user: Ptr) -> c_int {
    // SAFETY: as in on_output, with the InCtx of this client.
    let c = unsafe { &mut *(user as *mut InCtx) };
    name_audio_thread(&c.told);
    let (n, ch) = (frames as usize, c.ports.len());
    if n * ch > c.mix.len() {
        return 0;
    }
    for (k, port) in c.ports.iter().enumerate() {
        // SAFETY: a registered port of this client; its buffer holds `frames` floats during this callback.
        let b = unsafe { (c.port_buffer)(*port, frames) as *const f32 };
        if b.is_null() {
            return 0;
        }
        // SAFETY: as above.
        let x = unsafe { std::slice::from_raw_parts(b, n) };
        for (f, v) in c.mix.chunks_exact_mut(ch).zip(x) {
            f[k] = *v;
        }
    }
    c.handoff.push(&c.mix[..n * ch]);
    0
}

struct JackSource {
    handle: Handle,
    handoff: Arc<Handoff>,
    ours: Vec<Ptr>,
    theirs: Vec<String>,
    active: bool,
    frames: usize,
}

// SAFETY: as for OutCtx.
unsafe impl Send for InCtx {}
// SAFETY: the port pointers are only used by the capture thread and by JACK's own functions.
unsafe impl Send for JackSource {}

impl Source for JackSource {
    fn prepare(&mut self) -> AudioResult<()> {
        self.handoff.clear();
        if self.active {
            return Ok(());
        }
        if !self.handle.activate() {
            return Err(AudioError::StreamFailed("JACK refused the client".into()));
        }
        self.active = true;
        join(&self.handle, &self.ours, &self.theirs, false)
    }
    fn read_period(&mut self, out: &mut [f32]) -> AudioResult<ReadReport> {
        match self.handoff.pop_exact(out, Duration::from_millis(2000)) {
            Popped::TimedOut => Err(AudioError::StreamFailed(
                if self.handle.gone() {
                    "the JACK server stopped"
                } else {
                    "JACK stopped delivering input"
                }
                .into(),
            )),
            Popped::Filled { dropped } => Ok(ReadReport {
                xruns: (dropped > 0) as u32,
                latency_frames: (self.handoff.len() / self.ours.len().max(1) + self.frames) as u32,
                measured: false,
            }),
        }
    }
}

pub(crate) fn open_input(
    device: &Node,
    cfg: StreamConfig,
    cb: Box<dyn InputCallback>,
) -> AudioResult<Box<dyn InputStream>> {
    let (mut handle, ours) = new_client(cfg, "in", IS_INPUT)?;
    let period = cfg.period_frames as usize * ours.len();
    let handoff = Arc::new(Handoff::new(period * INPUT_QUEUE_PERIODS));
    let mut ctx = Box::new(InCtx {
        port_buffer: handle.api.port_buffer,
        mix: vec![0.0; MAX_FRAMES * ours.len()],
        ports: ours.clone(),
        handoff: handoff.clone(),
        told: handle.told.clone(),
    });
    // SAFETY: the client is not active; `ctx` outlives it (the handle keeps it).
    let r =
        handle.with(|a, p| unsafe { (a.set_process)(p, on_input, &mut *ctx as *mut InCtx as Ptr) });
    handle.keep = Some(Box::new(ctx));
    let source = JackSource {
        handle,
        handoff,
        ours,
        theirs: device.ports.clone(),
        active: false,
        frames: cfg.period_frames as usize,
    };
    if r != Some(0) {
        return Err(AudioError::OpenFailed("JACK refused the client".into()));
    }
    let info = StreamInfo::fixed("jack", &format!("jack:{}", device.client));
    Ok(Box::new(
        CaptureStream::new(cfg, Box::new(source), cb).with_info(info),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_are_grouped_by_client_and_aliases_name_the_card() {
        let p = |s: &str| (s.to_string(), None);
        let v = group(vec![
            p("system:playback_1"),
            p("system:playback_2"),
            p("Net: one:playback_1"),
            p("nonsense"),
        ]);
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].client.as_str(), v[0].ports.len()), ("system", 2));
        assert_eq!(v[1].client, "Net: one");
        assert_eq!(
            card_in_alias("alsa_pcm:hw:PCH:out1").as_deref(),
            Some("PCH")
        );
        assert_eq!(card_in_alias("alsa_pcm:hw:0:out1").as_deref(), Some("0"));
        assert_eq!(
            card_in_alias("alsa_pcm:hw:USB,0:in1").as_deref(),
            Some("USB")
        );
        assert_eq!(card_in_alias("dummy_pcm:out1"), None);
    }
    #[test]
    fn the_first_client_of_the_next_server_is_not_gone_and_one_notice_tells_all() {
        let mut lib = Lib::default();
        let list = |lib: &mut Lib| {
            let told = lib.told();
            let (p, t) = (std::ptr::null_mut(), told.clone());
            lib.clients.push(Listed { p, told: t });
            told
        };
        let (a, b) = (list(&mut lib), list(&mut lib));
        on_gone(Arc::as_ptr(&a) as Ptr);
        assert!(b.gone.load(Acquire));
        assert_eq!(a.notice.load(Acquire), thread_id());
        assert_eq!(b.notice.load(Acquire), 0, "its own notice is to come");
        // both were closed by their owners, one after the other
        lib.clients.clear();
        assert!(!list(&mut lib).gone.load(Acquire));
        assert!(a.gone.load(Acquire), "the old ones stay lost");
    }

    #[test]
    fn a_threads_id_and_end_are_seen() {
        let (tx, rx) = std::sync::mpsc::channel();
        let (stop, wait) = std::sync::mpsc::channel::<()>();
        let t = std::thread::spawn(move || {
            tx.send(thread_id()).unwrap();
            let _ = wait.recv();
        });
        let id = rx.recv().unwrap();
        assert_ne!(id, thread_id());
        assert!(thread_state(id).is_some());
        assert_eq!(thread_state(thread_id()), Some('R'));
        drop(stop);
        t.join().unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        while thread_state(id).is_some() && Instant::now() < end {
            std::thread::yield_now();
        }
        assert_eq!(thread_state(id), None);
    }
}
