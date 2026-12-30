//! What the host gives an LV2 plug-in: numbers for URIs, options, a place to log, and work off the audio thread.
//! Unsafe: C callbacks the plug-in calls, with the handles this file gave it.
#![allow(unsafe_code)]
use super::abi::*;
use crate::io::Ring;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// For features whose callbacks need no handle: a valid pointer all the same, because there are plug-ins that take a null one
/// for "no such feature" (Geonkick: it then stores its settings under the number 0, which names nothing).
pub fn some_handle() -> *mut c_void {
    static HERE: u8 = 0;
    std::ptr::from_ref(&HERE).cast_mut().cast()
}

// ---- URIs as numbers ----

#[derive(Default)]
struct Table {
    by_uri: HashMap<CString, u32>,
    /// Never shrinks: `unmap` hands out pointers into it.
    uris: Vec<CString>,
}

fn table() -> std::sync::MutexGuard<'static, Table> {
    static T: OnceLock<Mutex<Table>> = OnceLock::new();
    T.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn map_c(uri: &CStr) -> u32 {
    let mut t = table();
    if let Some(n) = t.by_uri.get(uri) {
        return *n;
    }
    t.uris.push(uri.to_owned());
    let n = t.uris.len() as u32;
    t.by_uri.insert(uri.to_owned(), n);
    n
}
/// The number of a URI in this process; 0 is never one.
pub fn map(uri: &str) -> u32 {
    CString::new(uri).map_or(0, |c| map_c(&c))
}
pub fn unmap(n: u32) -> Option<String> {
    let t = table();
    let c = t.uris.get((n as usize).checked_sub(1)?)?;
    Some(c.to_string_lossy().into_owned())
}
unsafe extern "C" fn map_cb(_: *mut c_void, uri: *const c_char) -> u32 {
    if uri.is_null() {
        return 0;
    }
    // SAFETY: the plug-in passes a NUL-terminated string.
    map_c(unsafe { CStr::from_ptr(uri) })
}
unsafe extern "C" fn unmap_cb(_: *mut c_void, n: u32) -> *const c_char {
    // the text of a CString stays where it is when the table grows
    table()
        .uris
        .get((n as usize).wrapping_sub(1))
        .map_or(std::ptr::null(), |c| c.as_ptr())
}

macro_rules! ids {
    ($($n:ident = $u:literal),+ $(,)?) => {
        /// The numbers the host itself uses, looked up once.
        #[allow(non_snake_case)]
        #[derive(Clone, Copy)]
        pub struct Ids { $(pub $n: u32),+ }
        pub fn ids() -> &'static Ids {
            static I: OnceLock<Ids> = OnceLock::new();
            I.get_or_init(|| Ids { $($n: map(concat!("http://lv2plug.in/ns/ext/", $u))),+ })
        }
    };
}
ids! {
    chunk = "atom#Chunk", sequence = "atom#Sequence", object = "atom#Object", blank = "atom#Blank",
    resource = "atom#Resource", tuple = "atom#Tuple", vector = "atom#Vector", urid = "atom#URID", float = "atom#Float",
    double = "atom#Double", int = "atom#Int", long = "atom#Long", bool_ = "atom#Bool", string = "atom#String",
    path = "atom#Path", literal = "atom#Literal",
    event_transfer = "atom#eventTransfer", midi = "midi#MidiEvent",
    position = "time#Position", time_frame = "time#frame", speed = "time#speed", bar = "time#bar",
    bar_beat = "time#barBeat", beat_unit = "time#beatUnit", beats_per_bar = "time#beatsPerBar",
    bpm = "time#beatsPerMinute", max_block = "buf-size#maxBlockLength", min_block = "buf-size#minBlockLength",
    nominal_block = "buf-size#nominalBlockLength", sequence_size = "buf-size#sequenceSize",
    sample_rate = "parameters#sampleRate", log_error = "log#Error", log_warning = "log#Warning",
}

// ---- log ----

extern "C" {
    fn vsnprintf(buf: *mut c_char, n: usize, fmt: *const c_char, ap: *mut c_void) -> c_int;
}
fn log_line(ty: u32, text: &CStr) {
    let i = ids();
    let kind = match ty {
        t if t == i.log_error => "error",
        t if t == i.log_warning => "warning",
        _ => "note",
    };
    eprintln!("plug-in {kind}: {}", text.to_string_lossy().trim_end());
}
/// Rust cannot read the "..." of a C call, so the text is shown as the plug-in wrote it, place holders and all.
unsafe extern "C" fn log_printf(_: *mut c_void, ty: u32, fmt: *const c_char) -> c_int {
    if !fmt.is_null() {
        // SAFETY: a NUL-terminated format string.
        log_line(ty, unsafe { CStr::from_ptr(fmt) });
    }
    0
}
unsafe extern "C" fn log_vprintf(
    _: *mut c_void,
    ty: u32,
    fmt: *const c_char,
    ap: *mut c_void,
) -> c_int {
    if fmt.is_null() {
        return 0;
    }
    let mut buf = [0u8; 1024];
    // SAFETY: a `va_list` parameter arrives as a pointer on x86-64 and AArch64 Linux and is handed on as it came; the buffer
    // has the stated size and is always terminated.
    unsafe {
        let n = vsnprintf(buf.as_mut_ptr().cast(), buf.len(), fmt, ap);
        log_line(ty, CStr::from_ptr(buf.as_ptr().cast()));
        n
    }
}

// ---- work off the audio thread ----

/// A plug-in instance handle that may be named on another thread.
#[derive(Clone, Copy)]
pub struct HandlePtr(pub Handle);
// SAFETY: LV2 lets `work` run beside `run`; every other use is on the thread that owns the instance.
unsafe impl Send for HandlePtr {}
// SAFETY: as above.
unsafe impl Sync for HandlePtr {}

const WORK_BYTES: usize = 256 << 10;

/// Requests go to a thread of their own and answers come back with the next `run`. In a render (`now`) the work is done
/// before `schedule_work` returns, which LV2 allows there and which makes a render the same every time.
pub struct Work {
    requests: Ring,
    responses: Ring,
    now: AtomicBool,
    stop: AtomicBool,
    /// The worker thread is inside the plug-in.
    busy: AtomicBool,
    target: OnceLock<(HandlePtr, usize)>,
    thread: OnceLock<std::thread::Thread>,
}

unsafe extern "C" fn respond_cb(h: *mut c_void, size: u32, data: *const c_void) -> u32 {
    if h.is_null() || (size > 0 && data.is_null()) {
        return 1;
    }
    // SAFETY: the handle given to `work` is the `Work`; the plug-in passes `size` bytes.
    unsafe {
        let w = &*(h as *const Work);
        let d: &[u8] = if size == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(data.cast(), size as usize)
        };
        if w.responses.push(0, d) {
            0
        } else {
            3 // LV2_WORKER_ERR_NO_SPACE
        }
    }
}
unsafe extern "C" fn schedule_cb(h: *mut c_void, size: u32, data: *const c_void) -> u32 {
    if h.is_null() || (size > 0 && data.is_null()) {
        return 1;
    }
    // SAFETY: the handle of the feature is the `Work`; the plug-in passes `size` bytes.
    unsafe {
        let w = &*(h as *const Work);
        if w.now.load(Ordering::Acquire) {
            return w.perform(size, data);
        }
        let d: &[u8] = if size == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(data.cast(), size as usize)
        };
        if !w.requests.push(0, d) {
            return 3;
        }
        if let Some(t) = w.thread.get() {
            t.unpark();
        }
        0
    }
}

impl Work {
    pub fn new() -> Arc<Work> {
        Arc::new(Work {
            requests: Ring::new(WORK_BYTES),
            responses: Ring::new(WORK_BYTES),
            now: AtomicBool::new(true),
            stop: AtomicBool::new(false),
            busy: AtomicBool::new(false),
            target: OnceLock::new(),
            thread: OnceLock::new(),
        })
    }
    fn interface(&self) -> Option<(Handle, &'static WorkerInterface)> {
        let (h, i) = self.target.get()?;
        // SAFETY: set once from the plug-in's own table, which lives as long as its library; the library outlives the work.
        Some((h.0, unsafe { &*(*i as *const WorkerInterface) }))
    }
    /// # Safety
    /// `data` points to `size` bytes.
    unsafe fn perform(&self, size: u32, data: *const c_void) -> u32 {
        match self.interface() {
            Some((
                h,
                WorkerInterface {
                    work: Some(work), ..
                },
            )) => work(
                h,
                respond_cb,
                self as *const Work as *mut c_void,
                size,
                data,
            ),
            _ => 1,
        }
    }
    /// Once the plug-in exists: whom to call.
    pub fn attach(self: &Arc<Work>, h: Handle, i: *const WorkerInterface) {
        let _ = self.target.set((HandlePtr(h), i as usize));
    }
    /// Live: a thread takes the requests. Offline (and while settings are restored): they are done at once.
    pub fn immediate(&self, on: bool) {
        self.now.store(on, Ordering::Release);
    }
    pub fn start(self: &Arc<Work>) -> Option<std::thread::JoinHandle<()>> {
        self.interface()?;
        let w = Arc::clone(self);
        let t = std::thread::Builder::new()
            .name("yamaar-lv2-work".into())
            .spawn(move || {
                let mut buf = w.requests.buffer();
                while !w.stop.load(Ordering::Acquire) {
                    w.busy.store(true, Ordering::SeqCst);
                    if let Some((_, words, len)) = w.requests.pop(&mut buf) {
                        // SAFETY: the buffer holds the message.
                        unsafe { w.perform(len as u32, words.as_ptr().cast()) };
                        continue;
                    }
                    w.busy.store(false, Ordering::SeqCst);
                    std::thread::park_timeout(std::time::Duration::from_millis(50));
                }
                w.busy.store(false, Ordering::SeqCst);
            })
            .ok()?;
        let _ = self.thread.set(t.thread().clone());
        Some(t)
    }
    /// Waits until nothing scheduled is left to do (for at most two seconds): before settings are read or replaced.
    pub fn settle(&self) {
        let t = std::time::Instant::now();
        while (!self.requests.is_empty() || self.busy.load(Ordering::SeqCst))
            && self.thread.get().is_some()
            && t.elapsed() < std::time::Duration::from_secs(2)
        {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    pub fn finish(&self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.get() {
            t.unpark();
        }
    }
    /// The thread that runs the plug-in, after each `run`: hands over the answers.
    pub fn deliver(&self, buf: &mut [u32]) {
        let Some((h, i)) = self.interface() else {
            return;
        };
        if let Some(f) = i.work_response {
            while let Some((_, words, len)) = self.responses.pop(buf) {
                // SAFETY: the plug-in's own function; the buffer holds the message.
                unsafe { f(h, len as u32, words.as_ptr().cast()) };
            }
        }
        if let Some(f) = i.end_run {
            // SAFETY: as above.
            unsafe { f(h) };
        }
    }
    pub fn buffer(&self) -> Box<[u32]> {
        self.responses.buffer()
    }
}

// ---- the feature list ----

/// The features given to one instance (and, with more, to its window). Everything the plug-in is given a pointer to is boxed
/// here, so moving this does not move it.
pub struct Features_ {
    map: Box<UridMap>,
    unmap: Box<UridUnmap>,
    log: Box<Log>,
    schedule: Box<Schedule>,
    pub work: Arc<Work>,
    options: Box<[OptionItem]>,
    /// The numbers the options point at: max block, min block, sequence bytes.
    #[allow(dead_code)]
    ints: Box<[i32; 3]>,
    #[allow(dead_code)]
    rate: Box<f32>,
}
// SAFETY: plain tables of constants; the callbacks behind them are thread safe.
unsafe impl Send for Features_ {}
// SAFETY: as above; nothing in it changes after `new` but the atomics of `Work`.
unsafe impl Sync for Features_ {}

impl Features_ {
    pub fn new(rate: f64, max_block: u32, sequence_bytes: u32) -> Features_ {
        let i = ids();
        let ints = Box::new([max_block as i32, 0, sequence_bytes as i32]);
        let rate = Box::new(rate as f32);
        let opt = |key: u32, ty: u32, value: *const c_void| OptionItem {
            context: 0,
            subject: 0,
            key,
            size: 4,
            ty,
            value,
        };
        let int = |n: usize| (&ints[n] as *const i32).cast();
        let options = vec![
            opt(i.max_block, i.int, int(0)),
            opt(i.nominal_block, i.int, int(0)),
            opt(i.min_block, i.int, int(1)),
            opt(i.sequence_size, i.int, int(2)),
            opt(i.sample_rate, i.float, (&*rate as *const f32).cast()),
            OptionItem {
                size: 0,
                ..opt(0, 0, std::ptr::null())
            },
        ]
        .into_boxed_slice();
        let work = Work::new();
        Features_ {
            map: Box::new(UridMap {
                handle: some_handle(),
                map: map_cb,
            }),
            unmap: Box::new(UridUnmap {
                handle: some_handle(),
                unmap: unmap_cb,
            }),
            log: Box::new(Log {
                handle: some_handle(),
                printf: log_printf,
                vprintf: log_vprintf,
            }),
            schedule: Box::new(Schedule {
                handle: Arc::as_ptr(&work) as *mut c_void,
                schedule_work: schedule_cb,
            }),
            work,
            options,
            ints,
            rate,
        }
    }
    /// The common features as (URI, data).
    pub fn common(&self) -> Vec<(&'static CStr, *const c_void)> {
        let p = std::ptr::null();
        vec![
            (c"http://lv2plug.in/ns/ext/urid#map", ptr(&*self.map)),
            (c"http://lv2plug.in/ns/ext/urid#unmap", ptr(&*self.unmap)),
            (c"http://lv2plug.in/ns/ext/log#log", ptr(&*self.log)),
            (
                c"http://lv2plug.in/ns/ext/options#options",
                self.options.as_ptr().cast(),
            ),
            (c"http://lv2plug.in/ns/ext/buf-size#boundedBlockLength", p),
        ]
    }
    /// The common ones and the schedule: for `save` and `restore`.
    pub fn for_state(&self) -> Vec<(&'static CStr, *const c_void)> {
        let mut v = self.common();
        v.push((
            c"http://lv2plug.in/ns/ext/worker#schedule",
            ptr(&*self.schedule),
        ));
        v
    }
    pub fn for_instance(&self) -> List {
        let mut v = self.for_state();
        v.push((
            c"http://lv2plug.in/ns/ext/state#loadDefaultState",
            std::ptr::null(),
        ));
        List::new(v)
    }
}

fn ptr<T>(t: &T) -> *const c_void {
    (t as *const T).cast()
}

/// A NULL-terminated feature array.
pub struct List {
    #[allow(dead_code)]
    items: Vec<Feature>,
    pointers: Vec<*const Feature>,
}
impl List {
    pub fn new(v: Vec<(&'static CStr, *const c_void)>) -> List {
        let items: Vec<Feature> = v
            .into_iter()
            .map(|(u, data)| Feature {
                uri: u.as_ptr(),
                data,
            })
            .collect();
        let pointers = items
            .iter()
            .map(|f| f as *const Feature)
            .chain(std::iter::once(std::ptr::null()))
            .collect();
        List { items, pointers }
    }
    pub fn as_ptr(&self) -> Features {
        self.pointers.as_ptr()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_uri_keeps_its_number_and_the_number_its_uri() {
        let a = map("urn:test:one");
        let b = map("urn:test:two");
        assert!(a != 0 && b != 0 && a != b);
        assert_eq!(map("urn:test:one"), a);
        assert_eq!(unmap(a).as_deref(), Some("urn:test:one"));
        assert_eq!((unmap(0), unmap(u32::MAX)), (None, None));
        // the pointer handed out stays valid while the table grows
        // SAFETY: our own callback; the result is a NUL-terminated string of the table.
        unsafe {
            let p = unmap_cb(std::ptr::null_mut(), a);
            for i in 0..5000 {
                map(&format!("urn:test:more:{i}"));
            }
            assert_eq!(CStr::from_ptr(p), c"urn:test:one");
            assert_eq!(map_cb(std::ptr::null_mut(), std::ptr::null()), 0);
        }
    }
}
