//! Linux MIDI: ALSA raw MIDI through `dlopen("libasound.so.2")` (no crate). Ports come from the "rawmidi" name hints;
//! each open input has one reader thread that polls non-blocking reads.
//! Status: type-checked and run against a machine WITHOUT MIDI hardware only; no physical device was ever opened.
//! Unsafe is confined to this file: FFI through pointers resolved by `dlsym`, never unloaded.
#![allow(unsafe_code)]

use crate::backend::*;
use std::ffi::{c_char, c_int, c_long, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

#[link(name = "dl")]
extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn free(p: *mut c_void);
}
const RTLD_NOW: c_int = 2;
const SND_RAWMIDI_NONBLOCK: c_int = 2;
const EAGAIN: c_long = 11;

type Raw = *mut c_void;

#[derive(Clone, Copy)]
struct Api {
    open: unsafe extern "C" fn(*mut Raw, *mut Raw, *const c_char, c_int) -> c_int,
    close: unsafe extern "C" fn(Raw) -> c_int,
    read: unsafe extern "C" fn(Raw, *mut c_void, usize) -> c_long,
    write: unsafe extern "C" fn(Raw, *const c_void, usize) -> c_long,
    strerror: unsafe extern "C" fn(c_int) -> *const c_char,
    hint: unsafe extern "C" fn(c_int, *const c_char, *mut *mut *mut c_void) -> c_int,
    hint_get: unsafe extern "C" fn(*const c_void, *const c_char) -> *mut c_char,
    hint_free: unsafe extern "C" fn(*mut *mut c_void) -> c_int,
}

fn api() -> Result<Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(load).clone()
}

fn load() -> Result<Api, String> {
    let name = CString::new("libasound.so.2").unwrap();
    // SAFETY: plain dlopen by name; the handle is never closed.
    let h = unsafe { dlopen(name.as_ptr(), RTLD_NOW) };
    if h.is_null() {
        return Err(
            "libasound.so.2 (ALSA) could not be loaded; install the ALSA runtime library".into(),
        );
    }
    macro_rules! sym {
        ($n:literal) => {{
            let c = CString::new($n).unwrap();
            // SAFETY: dlsym on a live handle; the signature in `Api` matches the ALSA C prototype.
            let p = unsafe { dlsym(h, c.as_ptr()) };
            if p.is_null() {
                return Err(format!("ALSA symbol {} not found", $n));
            }
            // SAFETY: pointer from dlsym for exactly this function.
            unsafe { std::mem::transmute(p) }
        }};
    }
    Ok(Api {
        open: sym!("snd_rawmidi_open"),
        close: sym!("snd_rawmidi_close"),
        read: sym!("snd_rawmidi_read"),
        write: sym!("snd_rawmidi_write"),
        strerror: sym!("snd_strerror"),
        hint: sym!("snd_device_name_hint"),
        hint_get: sym!("snd_device_name_get_hint"),
        hint_free: sym!("snd_device_name_free_hint"),
    })
}

fn err_text(a: &Api, code: c_int) -> String {
    // SAFETY: snd_strerror returns a static NUL-terminated string.
    unsafe {
        let p = (a.strerror)(code);
        if p.is_null() {
            format!("error {code}")
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}

pub struct AlsaMidi;

impl AlsaMidi {
    fn list(&self, want_input: bool) -> Result<Vec<PortInfo>, String> {
        let a = api()?;
        let iface = CString::new("rawmidi").unwrap();
        let (k_name, k_desc, k_ioid) = (
            CString::new("NAME").unwrap(),
            CString::new("DESC").unwrap(),
            CString::new("IOID").unwrap(),
        );
        let mut hints: *mut *mut c_void = std::ptr::null_mut();
        // SAFETY: documented name-hint API; freed with snd_device_name_free_hint below.
        let r = unsafe { (a.hint)(-1, iface.as_ptr(), &mut hints) };
        if r < 0 {
            return Err(format!("snd_device_name_hint: {}", err_text(&a, r)));
        }
        let mut out = Vec::new();
        let mut i = 0;
        // SAFETY: NULL-terminated array; each string from get_hint is malloc'd and released with `free`.
        unsafe {
            while !(*hints.add(i)).is_null() {
                let h = *hints.add(i) as *const c_void;
                i += 1;
                let get = |k: &CString| -> Option<String> {
                    let p = (a.hint_get)(h, k.as_ptr());
                    if p.is_null() {
                        return None;
                    }
                    let s = CStr::from_ptr(p).to_string_lossy().into_owned();
                    free(p as *mut c_void);
                    Some(s)
                };
                let Some(id) = get(&k_name) else { continue };
                // a hint without IOID serves both directions
                let io = get(&k_ioid);
                if let Some(io) = io {
                    if (io == "Input") != want_input {
                        continue;
                    }
                }
                let name = get(&k_desc)
                    .map(|d| d.lines().next().unwrap_or("").trim().to_string())
                    .filter(|d| !d.is_empty())
                    .unwrap_or_else(|| id.clone());
                out.push(PortInfo { id, name });
            }
            (a.hint_free)(hints);
        }
        Ok(out)
    }
}

struct Reader {
    stop: Arc<AtomicBool>,
    lost: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl InputHandle for Reader {
    fn lost(&self) -> bool {
        self.lost.load(Acquire)
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.stop.store(true, Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Raw handle moved into the reader thread, which is the only user of it.
struct SendRaw(Raw);
// SAFETY: the snd_rawmidi_t is used by exactly one thread (the reader) after creation and closed by that same thread.
unsafe impl Send for SendRaw {}

/// An open output. Only the MIDI output thread of the application calls `send`; the handle is closed in `drop`.
struct Writer {
    raw: SendRaw,
    api: Api,
    lost: bool,
}

impl OutputHandle for Writer {
    fn send(&mut self, bytes: &[u8]) -> bool {
        if self.lost || bytes.is_empty() {
            return false;
        }
        // SAFETY: `raw` is an open blocking rawmidi output owned by this value; `bytes` is valid for its length.
        let n =
            unsafe { (self.api.write)(self.raw.0, bytes.as_ptr() as *const c_void, bytes.len()) };
        if n == bytes.len() as c_long {
            true
        } else {
            self.lost = n < 0; // ENODEV etc.: the device is gone; a short write just means "not taken"
            false
        }
    }
    fn lost(&self) -> bool {
        self.lost
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        // SAFETY: closing the handle this value owns, exactly once.
        unsafe { (self.api.close)(self.raw.0) };
    }
}

impl MidiBackend for AlsaMidi {
    fn name(&self) -> &'static str {
        "alsa-rawmidi"
    }
    fn list_inputs(&self) -> Result<Vec<PortInfo>, String> {
        self.list(true)
    }
    fn list_outputs(&self) -> Result<Vec<PortInfo>, String> {
        self.list(false)
    }
    fn open_output(&self, id: &str) -> Result<Box<dyn OutputHandle>, String> {
        let a = api()?;
        let name = CString::new(id).map_err(|_| "invalid port id".to_string())?;
        let mut h: Raw = std::ptr::null_mut();
        // SAFETY: input handle NULL = not requested; output handle out-pointer valid; blocking mode (flags 0), the caller is
        // the MIDI output thread, never the audio thread.
        let r = unsafe { (a.open)(std::ptr::null_mut(), &mut h, name.as_ptr(), 0) };
        if r < 0 || h.is_null() {
            return Err(format!("{id}: {}", err_text(&a, r.min(-1))));
        }
        Ok(Box::new(Writer {
            raw: SendRaw(h),
            api: a,
            lost: false,
        }))
    }
    fn open_input(&self, id: &str, mut sink: ByteSink) -> Result<Box<dyn InputHandle>, String> {
        let a = api()?;
        let name = CString::new(id).map_err(|_| "invalid port id".to_string())?;
        let mut h: Raw = std::ptr::null_mut();
        // SAFETY: input handle out-pointer valid; output handle NULL = not requested.
        let r = unsafe {
            (a.open)(
                &mut h,
                std::ptr::null_mut(),
                name.as_ptr(),
                SND_RAWMIDI_NONBLOCK,
            )
        };
        if r < 0 || h.is_null() {
            return Err(format!("{id}: {}", err_text(&a, r.min(-1))));
        }
        let (stop, lost) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
        );
        let (s2, l2, raw) = (stop.clone(), lost.clone(), SendRaw(h));
        let thread = std::thread::Builder::new()
            .name("yamaar-midi-in".into())
            .spawn(move || {
                let raw = raw;
                let mut buf = [0u8; 256];
                while !s2.load(Acquire) {
                    // SAFETY: `raw.0` is an open rawmidi handle owned by this thread; `buf` is valid for 256 bytes.
                    let n = unsafe { (a.read)(raw.0, buf.as_mut_ptr() as *mut c_void, buf.len()) };
                    if n > 0 {
                        let bytes = &buf[..n as usize];
                        // a panic in the sink must not unwind through the FFI-owning thread
                        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sink(bytes)))
                            .is_err()
                        {
                            l2.store(true, Release);
                            break;
                        }
                    } else if n == -EAGAIN {
                        std::thread::sleep(Duration::from_millis(2));
                    } else {
                        l2.store(true, Release); // ENODEV etc.: the device is gone or unreadable
                        break;
                    }
                }
                // SAFETY: closing the handle this thread owns, exactly once.
                unsafe { (a.close)(raw.0) };
            })
            .map_err(|e| format!("could not start the MIDI reader thread: {e}"))?;
        Ok(Box::new(Reader {
            stop,
            lost,
            thread: Some(thread),
        }))
    }
}
