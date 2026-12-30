//! An LV2 plug-in's own window: `ui:X11UI`, embedded in the host's window. Control values and atoms travel between the window
//! and the processor through [`Link`]. Windows made with Gtk or Qt are not supported: embedding them needs those libraries
//! in the host.
//! Unsafe: calls through the window library's table, and the callbacks it is given.
#![allow(unsafe_code)]
use super::abi::*;
use super::bundle::{Kind, Ui};
use super::host::{ids, Features_, HandlePtr, List};
use super::instance::Link;
use crate::dl::Library;
use crate::editor::{EditorSource, EditorView};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const X11: &str = "X11UI";
const PREFIX: &str = "http://lv2plug.in/ns/extensions/ui#";
/// Features a window may require besides those every plug-in may.
const FEATURES: &[&str] = &[
    "http://lv2plug.in/ns/extensions/ui#parent",
    "http://lv2plug.in/ns/extensions/ui#resize",
    "http://lv2plug.in/ns/extensions/ui#portMap",
    "http://lv2plug.in/ns/extensions/ui#idleInterface",
    "http://lv2plug.in/ns/extensions/ui#noUserResize",
    "http://lv2plug.in/ns/extensions/ui#fixedSize",
    "http://lv2plug.in/ns/ext/instance-access",
    "http://lv2plug.in/ns/ext/data-access",
];

pub(super) struct Source {
    pub link: Arc<Link>,
    pub uis: Vec<Ui>,
    pub plugin: String,
    pub instance: HandlePtr,
    pub data: Option<unsafe extern "C" fn(uri: *const c_char) -> *const c_void>,
    pub features: Arc<Features_>,
    /// Keeps the plug-in's code loaded while its window may call it.
    pub lib: Arc<Library>,
}

fn unsupported(u: &Ui) -> Vec<&str> {
    u.required
        .iter()
        .map(String::as_str)
        .filter(|f| !FEATURES.contains(f) && !super::bundle::FEATURES.contains(f))
        .collect()
}

impl EditorSource for Source {
    fn create(&self) -> Result<Box<dyn EditorView>, String> {
        let x11: Vec<&Ui> = self.uis.iter().filter(|u| u.kind == X11).collect();
        let Some(u) = x11
            .iter()
            .find(|u| unsupported(u).is_empty())
            .or(x11.first())
        else {
            let kinds: Vec<&str> = self.uis.iter().map(|u| u.kind.as_str()).collect();
            return Err(format!(
                "the plug-in's window is of a kind that cannot be shown here ({}); X11UI is supported",
                kinds.join(", ")
            ));
        };
        let missing = unsupported(u);
        if !missing.is_empty() {
            return Err(format!(
                "the plug-in's window needs what this host does not have: {}",
                missing.join(", ")
            ));
        }
        let lib = Library::open_for_good(&u.binary)
            .map_err(|e| format!("cannot load the plug-in's window: {e}"))?;
        let f = lib.symbol("lv2ui_descriptor");
        if f.is_null() {
            return Err("the plug-in's window library is not one".into());
        }
        // SAFETY: the type the LV2 header declares; descriptors live as long as the library.
        let d = unsafe {
            let f: UiDescriptorFn = std::mem::transmute(f);
            (0..10_000)
                .map(|i| f(i))
                .take_while(|d| !d.is_null())
                .find(|d| CStr::from_ptr((**d).uri).to_bytes() == u.uri.as_bytes())
        }
        .ok_or("the plug-in's window library does not contain its window")?;
        Ok(Box::new(View {
            ui: std::ptr::null_mut(),
            d,
            idle: None,
            size: (640, 480),
            sent: Vec::new(),
            next: Instant::now(),
            buf: self.link.to_ui.buffer(),
            done: false,
            shared: Box::new(Shared {
                link: Arc::clone(&self.link),
                resize: Mutex::new(None),
            }),
            instance: self.instance,
            data: Box::new(DataAccess {
                data_access: self.data,
            }),
            resize: Box::new(UiResize {
                handle: std::ptr::null_mut(),
                ui_resize: resize_cb,
            }),
            ports: Box::new(UiPortMap {
                handle: std::ptr::null_mut(),
                port_index: port_cb,
            }),
            plugin: CString::new(self.plugin.as_str()).unwrap_or_default(),
            bundle: {
                let mut b = u.bundle.to_string_lossy().into_owned();
                b.push('/');
                CString::new(b).unwrap_or_default()
            },
            features: Arc::clone(&self.features),
            list: None,
            _lib: lib,
            _plugin: Arc::clone(&self.lib),
        }))
    }
}

/// What the callbacks reach through their handles.
struct Shared {
    link: Arc<Link>,
    resize: Mutex<Option<(i32, i32)>>,
}

unsafe extern "C" fn write_cb(
    c: *mut c_void,
    port: u32,
    size: u32,
    protocol: u32,
    data: *const c_void,
) {
    if c.is_null() || data.is_null() {
        return;
    }
    // SAFETY: the controller is the `Shared` of the view; the window passes `size` bytes.
    unsafe {
        let s = &*(c as *const Shared);
        if protocol == 0 && size == 4 {
            s.link.edited(port, data.cast::<f32>().read_unaligned());
        } else if protocol == ids().event_transfer && size >= 8 {
            let b = std::slice::from_raw_parts(data.cast::<u8>(), size as usize);
            s.link.from_ui.push(port, b);
        }
    }
}
unsafe extern "C" fn resize_cb(h: *mut c_void, w: c_int, hh: c_int) -> c_int {
    if h.is_null() || w <= 0 || hh <= 0 {
        return 1;
    }
    // SAFETY: the handle is the `Shared` of the view.
    let s = unsafe { &*(h as *const Shared) };
    *s.resize.lock().unwrap_or_else(|e| e.into_inner()) = Some((w, hh));
    0
}
unsafe extern "C" fn port_cb(h: *mut c_void, symbol: *const c_char) -> u32 {
    if h.is_null() || symbol.is_null() {
        return u32::MAX;
    }
    // SAFETY: the handle is the `Shared` of the view; the symbol is NUL-terminated.
    let (s, n) = unsafe { (&*(h as *const Shared), CStr::from_ptr(symbol)) };
    s.link
        .ports
        .iter()
        .find(|p| p.symbol.as_bytes() == n.to_bytes())
        .map_or(u32::MAX, |p| p.index)
}

struct View {
    ui: *mut c_void,
    d: *const UiDescriptor,
    idle: Option<unsafe extern "C" fn(*mut c_void) -> c_int>,
    size: (i32, i32),
    /// Control values the window was told last.
    sent: Vec<u32>,
    next: Instant,
    buf: Box<[u32]>,
    done: bool,
    shared: Box<Shared>,
    instance: HandlePtr,
    data: Box<DataAccess>,
    resize: Box<UiResize>,
    ports: Box<UiPortMap>,
    plugin: CString,
    bundle: CString,
    features: Arc<Features_>,
    list: Option<List>,
    // last: the code goes after everything that uses it
    _lib: Library,
    _plugin: Arc<Library>,
}

impl View {
    fn send(&self, port: u32, size: u32, format: u32, data: *const c_void) {
        // SAFETY: a live window; the data has the stated size and is copied by the window.
        unsafe {
            if let Some(f) = (*self.d).port_event {
                f(self.ui, port, size, format, data)
            }
        }
    }
    fn tell_values(&mut self) {
        let link = Arc::clone(&self.shared.link);
        for (i, p) in link.ports.iter().enumerate() {
            let v = link.values[i].load(Ordering::Relaxed);
            if p.kind == Kind::Control && self.sent.get(i) != Some(&v) {
                self.sent.resize(link.ports.len(), !v);
                self.sent[i] = v;
                let f = f32::from_bits(v);
                self.send(p.index, 4, 0, (&f as *const f32).cast());
            }
        }
    }
}

impl EditorView for View {
    fn size(&self) -> (i32, i32) {
        self.size
    }
    fn attach(&mut self, parent: u64) -> Result<(), String> {
        let me = (&*self.shared as *const Shared) as *mut c_void;
        self.resize.handle = me;
        self.ports.handle = me;
        let mut v = self.features.for_state();
        v.push((
            c"http://lv2plug.in/ns/extensions/ui#parent",
            parent as usize as *const c_void,
        ));
        v.push((
            c"http://lv2plug.in/ns/extensions/ui#resize",
            (&*self.resize as *const UiResize).cast(),
        ));
        v.push((
            c"http://lv2plug.in/ns/extensions/ui#portMap",
            (&*self.ports as *const UiPortMap).cast(),
        ));
        v.push((
            c"http://lv2plug.in/ns/extensions/ui#idleInterface",
            std::ptr::null(),
        ));
        v.push((
            c"http://lv2plug.in/ns/ext/instance-access",
            self.instance.0 as *const c_void,
        ));
        v.push((
            c"http://lv2plug.in/ns/ext/data-access",
            (&*self.data as *const DataAccess).cast(),
        ));
        let list = self.list.insert(List::new(v));
        let mut widget: *mut c_void = std::ptr::null_mut();
        // SAFETY: a live descriptor; everything passed lives as long as the view; `widget` is a valid out pointer.
        unsafe {
            let f = (*self.d)
                .instantiate
                .ok_or("the plug-in's window cannot be made")?;
            self.ui = f(
                self.d,
                self.plugin.as_ptr(),
                self.bundle.as_ptr(),
                write_cb,
                me,
                &mut widget,
                list.as_ptr(),
            );
            if self.ui.is_null() {
                return Err("the plug-in's window could not be made (it gave no reason)".into());
            }
            if let Some(f) = (*self.d).extension_data {
                let name = CString::new(format!("{PREFIX}idleInterface")).unwrap_or_default();
                self.idle = f(name.as_ptr())
                    .cast::<UiIdle>()
                    .as_ref()
                    .and_then(|i| i.idle);
            }
        }
        let asked = self
            .shared
            .resize
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(s) =
            asked.or_else(|| crate::vst3::x11_host::window_size(widget as usize as u64))
        {
            self.size = s;
        }
        // what the last window did not read any more is not for this one
        let mut buf = std::mem::take(&mut self.buf);
        while self.shared.link.to_ui.pop(&mut buf).is_some() {}
        self.buf = buf;
        self.shared.link.ui_open.store(true, Ordering::Relaxed);
        self.tell_values();
        Ok(())
    }
    fn pump(&mut self, max_wait: Duration) {
        std::thread::sleep(
            self.next
                .saturating_duration_since(Instant::now())
                .min(max_wait),
        );
        if Instant::now() < self.next {
            return;
        }
        self.next = Instant::now() + Duration::from_millis(33);
        self.tell_values();
        let mut buf = std::mem::take(&mut self.buf);
        while let Some((port, words, len)) = self.shared.link.to_ui.pop(&mut buf) {
            self.send(
                port,
                len as u32,
                ids().event_transfer,
                words.as_ptr().cast(),
            );
        }
        self.buf = buf;
        if let Some(f) = self.idle {
            // SAFETY: a live window, on its own thread.
            self.done |= unsafe { f(self.ui) } != 0;
        }
    }
    fn take_resize(&mut self) -> Option<(i32, i32)> {
        let r = self
            .shared
            .resize
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(s) = r {
            self.size = s;
        }
        r
    }
    fn finished(&self) -> bool {
        self.done
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.shared.link.ui_open.store(false, Ordering::Relaxed);
        if !self.ui.is_null() {
            // SAFETY: made by `instantiate`, taken down once, before its library goes.
            unsafe {
                if let Some(f) = (*self.d).cleanup {
                    f(self.ui)
                }
            }
        }
    }
}
