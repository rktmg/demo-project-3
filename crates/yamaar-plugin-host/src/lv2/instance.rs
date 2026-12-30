//! A running LV2 plug-in. Its library is opened by `create`; the plug-in itself is made by `prepare`, because LV2 fixes the
//! sample rate at that moment. Making it anew for another rate keeps its settings.
//!
//! LV2 control ports hold one value per `run`. A block with automation inside is therefore run in pieces ([`Points`]).
//! Unsafe: calls through the plug-in's table with the pointers and buffers this file owns.
#![allow(unsafe_code)]
use super::abi::*;
use super::bundle::{Kind, Plugin, Port, Role};
use super::host::{ids, map, Features_, HandlePtr, List};
use super::settings::{Property, Settings};
use super::turtle::Term;
use crate::dl::Library;
use crate::editor::EditorSource;
use crate::hosted::{
    Block, EventStats, HostedInstance, Layout, OpenError, ParamHandle, ParameterDesc, ProcessError,
    ProcessSettings, Transport,
};
use crate::io::{from_midi, Channels, Notes, Points, Ring};
use crate::midi::MidiEvent;
use crate::state::PluginState;
use crate::vst3::abi::{
    Tuid, PARAM_CAN_AUTOMATE, PARAM_IS_LIST, PARAM_IS_READ_ONLY, RESTART_LATENCY_CHANGED,
};
use crate::vst3::params::ParamShared;
use std::ffi::{c_char, c_void, CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

const MAX_EVENTS: usize = 4096;
/// Room in every sequence: the most events there can be, and whatever the plug-in asks for on top.
const SEQUENCE_BYTES: usize = 128 << 10;
/// LV2 has no way to say how long a plug-in rings on. This much is rendered after the last clip.
const TAIL_SECONDS: f64 = 2.0;

/// What the processor and the plug-in's window both see.
pub(super) struct Link {
    pub params: Arc<ParamShared>,
    pub ports: Vec<Port>,
    /// The present value of every control port (`f32` bits), by port index.
    pub values: Box<[AtomicU32]>,
    pub rate: AtomicU32,
    /// Atoms (header and body) for the window / for the plug-in; the tag is the port.
    pub to_ui: Ring,
    pub from_ui: Ring,
    pub ui_open: AtomicBool,
}

impl Link {
    fn scale(&self, p: &Port) -> f32 {
        if p.rate {
            f32::from_bits(self.rate.load(Ordering::Relaxed))
        } else {
            1.0
        }
    }
    pub fn plain(&self, p: &Port, n: f64) -> f32 {
        to_plain(p, n) * self.scale(p)
    }
    pub fn normal(&self, p: &Port, v: f32) -> f64 {
        to_normal(p, v / self.scale(p))
    }
    pub fn value(&self, i: u32) -> f32 {
        f32::from_bits(self.values[i as usize].load(Ordering::Relaxed))
    }
    pub fn set_value(&self, i: u32, v: f32) {
        self.values[i as usize].store(v.to_bits(), Ordering::Relaxed);
    }
    /// The window moved a control: the application is told and the processor gets the value.
    pub fn edited(&self, port: u32, v: f32) {
        let (Some(pos), Some(p)) = (self.params.position_of(port), self.ports.get(port as usize))
        else {
            return;
        };
        if v.is_nan() || !p.input {
            return;
        }
        let n = self.normal(p, v);
        self.set_value(port, v);
        self.params.post_from_plugin(pos, n);
        self.params.post_to_plugin(pos, n);
    }
}

fn to_plain(p: &Port, n: f64) -> f32 {
    let n = n.clamp(0.0, 1.0);
    if p.toggled {
        return if n >= 0.5 { 1.0 } else { 0.0 };
    }
    if p.enumeration {
        let last = p.points.len() - 1;
        return p.points[(n * last as f64).round() as usize].0;
    }
    let (a, b) = (f64::from(p.min), f64::from(p.max));
    let v = if p.logarithmic {
        a * (b / a).powf(n)
    } else {
        a + (b - a) * n
    };
    (if p.integer { v.round() } else { v }).clamp(a, b) as f32
}
fn to_normal(p: &Port, v: f32) -> f64 {
    if p.toggled {
        return if v > 0.0 { 1.0 } else { 0.0 };
    }
    if p.enumeration {
        let near = p
            .points
            .iter()
            .enumerate()
            .min_by(|x, y| (x.1 .0 - v).abs().total_cmp(&(y.1 .0 - v).abs()));
        return near.map_or(0.0, |x| x.0 as f64) / (p.points.len() - 1) as f64;
    }
    let (a, b) = (f64::from(p.min), f64::from(p.max));
    let v = f64::from(v).clamp(a, b);
    if p.logarithmic {
        ((v / a).ln() / (b / a).ln()).clamp(0.0, 1.0)
    } else {
        (v - a) / (b - a)
    }
}

fn describe(p: &Port) -> ParameterDesc {
    let steps = if p.toggled {
        1
    } else if p.enumeration {
        p.points.len() as i32 - 1
    } else if p.integer && !p.logarithmic && f64::from(p.max) - f64::from(p.min) < 10_000.0 {
        (p.max - p.min).round().max(1.0) as i32
    } else {
        0
    };
    let mut flags = 0;
    if !p.input {
        flags |= PARAM_IS_READ_ONLY;
    } else if !p.not_automatic {
        flags |= PARAM_CAN_AUTOMATE;
    }
    if p.enumeration {
        flags |= PARAM_IS_LIST;
    }
    ParameterDesc {
        id: p.index,
        title: p.name.clone(),
        short_title: p.symbol.clone(),
        units: p.unit.clone(),
        step_count: steps,
        default_normalized: to_normal(p, p.default),
        flags,
    }
}

/// An atom sequence buffer; `u64` keeps it aligned as atoms must be.
struct Sequence {
    port: u32,
    midi: bool,
    time: bool,
    words: Box<[u64]>,
}

impl Sequence {
    fn bytes(&mut self) -> &mut [u8] {
        let n = self.words.len() * 8;
        // SAFETY: the words as bytes, borrowed for as long as `self` is.
        unsafe { std::slice::from_raw_parts_mut(self.words.as_mut_ptr().cast(), n) }
    }
    fn put(&mut self, at: usize, v: &[u8]) {
        self.bytes()[at..at + v.len()].copy_from_slice(v);
    }
    /// An empty sequence, counted in frames.
    fn begin(&mut self) {
        let ty = ids().sequence;
        self.put(0, &8u32.to_ne_bytes());
        self.put(4, &ty.to_ne_bytes());
        self.put(8, &[0; 8]);
    }
    /// An output buffer: the plug-in reads from the size how much it may write.
    fn offer(&mut self) {
        let (n, ty) = (self.words.len() as u32 * 8 - 8, ids().chunk);
        self.put(0, &n.to_ne_bytes());
        self.put(4, &ty.to_ne_bytes());
        self.put(8, &[0; 8]);
    }
    /// Adds an event; false when it does not fit.
    fn push(&mut self, frame: u32, ty: u32, body: &[u8]) -> bool {
        let size = u32::from_ne_bytes(self.bytes()[..4].try_into().unwrap_or_default()) as usize;
        let at = 8 + size;
        let need = 16 + body.len().next_multiple_of(8);
        if at + need > self.words.len() * 8 {
            return false;
        }
        self.put(at, &i64::from(frame).to_ne_bytes());
        self.put(at + 8, &(body.len() as u32).to_ne_bytes());
        self.put(at + 12, &ty.to_ne_bytes());
        self.put(at + 16, body);
        self.put(0, &((size + need) as u32).to_ne_bytes());
        true
    }
    /// Calls `f(frame, type, atom with header)` for every event a plug-in wrote. What it wrote is not trusted.
    fn each(&mut self, mut f: impl FnMut(u32, u32, &[u8])) {
        let b = self.bytes();
        let n = |at: usize| u32::from_ne_bytes(b[at..at + 4].try_into().unwrap_or_default());
        if n(4) != ids().sequence {
            return; // it wrote nothing
        }
        let end = (8 + n(0) as usize).min(b.len());
        let mut at = 16;
        while at + 16 <= end {
            let frame = i64::from_ne_bytes(b[at..at + 8].try_into().unwrap_or_default());
            let size = n(at + 8) as usize;
            let stop = at + 16 + size;
            if stop > end {
                return;
            }
            f(
                frame.clamp(0, i64::from(u32::MAX)) as u32,
                n(at + 12),
                &b[at + 8..stop],
            );
            at = stop.next_multiple_of(8);
        }
    }
}

/// Everything that exists while the plug-in does.
struct Live {
    h: Handle,
    d: *const Descriptor,
    features: Arc<Features_>,
    worker: Option<std::thread::JoinHandle<()>>,
    answers: Box<[u32]>,
    active: bool,
    settings: ProcessSettings,
    layout: Layout,
    ch: Channels,
    /// Port and channel of the audio ports the block goes through.
    ins: Vec<(u32, usize)>,
    keys: Vec<(u32, usize)>,
    outs: Vec<(u32, usize)>,
    /// Inputs that get silence and outputs nobody hears (optional extras, an unused side chain).
    #[allow(dead_code)]
    silence: Box<[f32]>,
    #[allow(dead_code)]
    waste: Box<[f32]>,
    /// One value per port; the plug-in reads and writes them in place.
    controls: Box<[f32]>,
    seq_in: Vec<Sequence>,
    seq_out: Vec<Sequence>,
    points: Points,
    midi: Vec<(u32, [u8; 3], usize)>,
    out: Vec<MidiEvent>,
    notes: Notes,
    ui_buf: Box<[u32]>,
    /// The transport the plug-in was last told, and where it will be after the last block.
    told: Option<(Transport, i64)>,
    latency_port: Option<u32>,
    stats: EventStats,
    problem: bool,
}

pub struct Instance {
    live: Option<Live>,
    plugin: Plugin,
    cid: Tuid,
    descs: Vec<ParameterDesc>,
    link: Arc<Link>,
    d: *const Descriptor,
    want_key: bool,
    /// The plug-in has settings beyond its ports: it stored some, or was given some.
    keeps_more: bool,
    /// Settings waiting for the plug-in to exist.
    waiting: Option<Settings>,
    /// Last field: the code goes when nothing refers to it any more.
    lib: Arc<Library>,
}

// SAFETY: LV2 allows an instance to be used from any thread, one at a time, which `&mut self` ensures.
unsafe impl Send for Instance {}

fn c_path(p: &std::path::Path) -> CString {
    let mut b = p.as_os_str().as_bytes().to_vec();
    b.push(b'/'); // LV2 promises the plug-in a trailing slash
    CString::new(b).unwrap_or_default()
}

fn find_descriptor(lib: &Library, p: &Plugin) -> Result<*const Descriptor, String> {
    let same = |u: *const c_char| {
        // SAFETY: a descriptor's URI is a NUL-terminated string.
        !u.is_null() && unsafe { CStr::from_ptr(u) }.to_bytes() == p.uri.as_bytes()
    };
    let f = lib.symbol("lv2_descriptor");
    // SAFETY: the exported functions have the types the LV2 headers declare; descriptors live as long as the library.
    unsafe {
        if !f.is_null() {
            let f: DescriptorFn = std::mem::transmute(f);
            for i in 0..100_000 {
                let d = f(i);
                if d.is_null() {
                    break;
                }
                if same((*d).uri) {
                    return Ok(d);
                }
            }
            return Err("its library does not contain the plug-in its description names".into());
        }
        let f = lib.symbol("lv2_lib_descriptor");
        if f.is_null() {
            return Err("its library is not an LV2 plug-in library".into());
        }
        let f: LibDescriptorFn = std::mem::transmute(f);
        // the library may keep the features: they live as long as the process, once per library
        let features: &'static Features_ = Box::leak(Box::new(Features_::new(48000.0, 1024, 0)));
        let list: &'static List = Box::leak(Box::new(List::new(features.common())));
        let l = f(c_path(&p.bundle).as_ptr(), list.as_ptr());
        if let Some(get) = l.as_ref().and_then(|l| l.get_plugin) {
            for i in 0..100_000 {
                let d = get((*l).handle, i);
                if d.is_null() {
                    break;
                }
                if same((*d).uri) {
                    return Ok(d);
                }
            }
        }
        Err("its library does not contain the plug-in its description names".into())
    }
}

impl Instance {
    pub fn create(plugin: Plugin, cid: Tuid) -> Result<Instance, OpenError> {
        let lib = Library::open_for_good(&plugin.binary).map_err(OpenError::Load)?;
        let d = find_descriptor(&lib, &plugin).map_err(OpenError::Create)?;
        let descs: Vec<ParameterDesc> = plugin
            .ports
            .iter()
            .filter(|p| p.kind == Kind::Control && p.role == Role::Parameter)
            .take(crate::vst3::params::MAX_PARAMETERS)
            .map(describe)
            .collect();
        let link = Arc::new(Link {
            params: Arc::new(ParamShared::new(descs.iter().map(|p| p.id).collect())),
            values: plugin
                .ports
                .iter()
                .map(|p| AtomicU32::new(p.default.to_bits()))
                .collect(),
            ports: plugin.ports.clone(),
            rate: AtomicU32::new(48000f32.to_bits()),
            to_ui: Ring::new(512 << 10),
            from_ui: Ring::new(512 << 10),
            ui_open: AtomicBool::new(false),
        });
        Ok(Instance {
            live: None,
            plugin,
            cid,
            descs,
            link,
            d,
            want_key: false,
            keeps_more: false,
            waiting: None,
            lib: Arc::new(lib),
        })
    }

    fn extension<T>(&self, uri: &CStr) -> Option<&'static T> {
        // SAFETY: the plug-in's own function; the table it returns has the type its URI stands for and is static.
        unsafe {
            let f = (*self.d).extension_data?;
            f(uri.as_ptr()).cast::<T>().as_ref()
        }
    }

    fn make(&mut self, s: &ProcessSettings) -> Result<Live, String> {
        let p = &self.plugin;
        let n = s.max_block as usize;
        let rate = s.sample_rate as f32;
        self.link.rate.store(rate.to_bits(), Ordering::Relaxed);
        let (ins, outs, keys) = (p.main_audio(true), p.main_audio(false), p.key_audio());
        let keys = if self.want_key { keys } else { Vec::new() };
        let number = |v: &[&Port]| -> Vec<(u32, usize)> {
            v.iter().enumerate().map(|(c, p)| (p.index, c)).collect()
        };
        let ch = Channels::new(n, ins.len(), outs.len(), keys.len());
        let features = Arc::new(Features_::new(
            s.sample_rate,
            s.max_block,
            SEQUENCE_BYTES as u32,
        ));
        features.work.immediate(true);
        let list = features.for_instance();
        // SAFETY: a live descriptor; the path and the features outlive the call, and what the features point at outlives the
        // plug-in (`Live::features`).
        let h = unsafe {
            let f = (*self.d)
                .instantiate
                .ok_or("its library has no way to make it")?;
            f(
                self.d,
                s.sample_rate,
                c_path(&p.bundle).as_ptr(),
                list.as_ptr(),
            )
        };
        if h.is_null() {
            return Err("the plug-in could not be made (it gave no reason)".into());
        }
        let sequences = |input: bool| -> Vec<Sequence> {
            p.ports
                .iter()
                .filter(|q| q.input == input)
                .filter_map(|q| match q.kind {
                    Kind::Atom { midi, time } => Some(Sequence {
                        port: q.index,
                        midi,
                        time,
                        words: vec![0; (SEQUENCE_BYTES + q.min_bytes as usize).div_ceil(8)]
                            .into_boxed_slice(),
                    }),
                    _ => None,
                })
                .collect()
        };
        let takes_events = p
            .ports
            .iter()
            .any(|q| q.input && matches!(q.kind, Kind::Atom { midi: true, .. }));
        let mut l = Live {
            h,
            d: self.d,
            answers: features.work.buffer(),
            features,
            worker: None,
            active: false,
            settings: *s,
            layout: Layout {
                in_channels: ins.len() as u32,
                out_channels: outs.len() as u32,
                key_channels: keys.len() as u32,
                key_capable: !p.key_audio().is_empty(),
                takes_events,
                latency: 0,
            },
            ch,
            ins: number(&ins),
            keys: number(&keys),
            outs: number(&outs),
            silence: vec![0.0; n].into_boxed_slice(),
            waste: vec![0.0; n].into_boxed_slice(),
            controls: p
                .ports
                .iter()
                .map(|q| match q.role {
                    Role::FreeWheeling => f32::from(u8::from(s.offline)),
                    Role::Enabled => 1.0,
                    Role::Tempo => 120.0,
                    _ => self.link.value(q.index),
                })
                .collect(),
            seq_in: sequences(true),
            seq_out: sequences(false),
            points: Points::default(),
            midi: Vec::with_capacity(MAX_EVENTS),
            out: Vec::with_capacity(MAX_EVENTS),
            notes: Notes::default(),
            ui_buf: self.link.from_ui.buffer(),
            told: None,
            latency_port: p
                .ports
                .iter()
                .find(|q| !q.input && q.kind == Kind::Control && q.role == Role::Latency)
                .map(|q| q.index),
            stats: EventStats::default(),
            problem: false,
        };
        let used: Vec<u32> = [&l.ins, &l.keys, &l.outs]
            .into_iter()
            .flatten()
            .map(|x| x.0)
            .collect();
        for q in &p.ports {
            let i = q.index as usize;
            let to: *mut c_void = match q.kind {
                Kind::Control => (&mut l.controls[i] as *mut f32).cast(),
                Kind::Audio if used.contains(&q.index) => continue,
                Kind::Audio if q.optional => std::ptr::null_mut(),
                Kind::Audio if q.input => l.silence.as_mut_ptr().cast(),
                Kind::Audio => l.waste.as_mut_ptr().cast(),
                Kind::Atom { .. } => {
                    let v = if q.input {
                        &mut l.seq_in
                    } else {
                        &mut l.seq_out
                    };
                    match v.iter_mut().find(|s| s.port == q.index) {
                        Some(s) => {
                            s.begin();
                            s.words.as_mut_ptr().cast()
                        }
                        None => continue,
                    }
                }
                Kind::Other(_) => std::ptr::null_mut(), // only optional ones get here
            };
            l.connect(q.index, to);
        }
        l.connect_audio(0);
        if let Some(w) =
            self.extension::<WorkerInterface>(c"http://lv2plug.in/ns/ext/worker#interface")
        {
            l.features.work.attach(h, w);
        }
        Ok(l)
    }

    fn state_interface(&self) -> Option<&'static StateInterface> {
        self.extension(c"http://lv2plug.in/ns/ext/state#interface")
    }

    fn default_settings(&self) -> Option<Settings> {
        let v: Vec<Property> = self
            .plugin
            .default_state
            .iter()
            .filter_map(|(k, t)| default_property(k, t))
            .collect();
        (!v.is_empty()).then(|| Settings {
            ports: Vec::new(),
            properties: v,
        })
    }

    /// The plug-in must exist and nothing scheduled may be under way.
    fn restore(&mut self, s: &Settings) -> Result<(), String> {
        let state = self.state_interface();
        self.keeps_more |= !s.properties.is_empty();
        let Some(l) = self.live.as_mut() else {
            return Err("the plug-in is not ready".into());
        };
        for (symbol, v) in &s.ports {
            let port = self.link.ports.iter().find(|p| {
                p.input
                    && p.kind == Kind::Control
                    && p.role == Role::Parameter
                    && p.symbol == *symbol
            });
            if let (Some(p), true) = (port, v.is_finite()) {
                l.controls[p.index as usize] = *v;
                self.link.set_value(p.index, *v);
            }
        }
        let Some(restore) = state.and_then(|i| i.restore) else {
            return Ok(());
        };
        let live: Vec<(u32, u32, u32, usize, Vec<u64>)> = s
            .properties
            .iter()
            .filter_map(|p| {
                let (k, t, w) = p.live()?;
                Some((k, t, p.flags, p.data.len(), w))
            })
            .collect();
        if live.len() != s.properties.len() {
            return Err("the saved settings are damaged".into());
        }
        let paths = Paths::new();
        let list = paths.features(&l.features);
        // SAFETY: the plug-in's own function, called while nothing else runs in it; `live` outlives the call.
        let r = unsafe {
            restore(
                l.h,
                retrieve_cb,
                (&live as *const Vec<_>) as *mut c_void,
                0,
                list.as_ptr(),
            )
        };
        l.features.work.deliver(&mut l.answers);
        match r {
            // a plug-in may say that a setting it looks for is missing; it goes on with its own
            0 | 5 => Ok(()),
            // there was nothing to give it, so there is nothing it can have refused (see `collect`)
            _ if live.is_empty() => Ok(()),
            r => Err(format!(
                "the plug-in refused its saved settings (error {r})"
            )),
        }
    }

    fn collect(&mut self) -> Result<Settings, String> {
        let state = self.state_interface();
        let mut s = Settings::default();
        for p in &self.link.ports {
            if p.input && p.kind == Kind::Control && p.role == Role::Parameter {
                s.ports.push((p.symbol.clone(), self.link.value(p.index)));
            }
        }
        let (Some(l), Some(save)) = (self.live.as_mut(), state.and_then(|i| i.save)) else {
            return Ok(s);
        };
        l.features.work.settle();
        let paths = Paths::new();
        let list = paths.features(&l.features);
        let mut saved = Saved {
            properties: Vec::new(),
            refused: None,
        };
        // SAFETY: the plug-in's own function; `saved` outlives the call and is only used by `store_cb`.
        let r = unsafe {
            save(
                l.h,
                store_cb,
                (&mut saved as *mut Saved).cast(),
                STATE_POD | STATE_PORTABLE,
                list.as_ptr(),
            )
        };
        if let Some(why) = saved.refused {
            return Err(why);
        }
        if r != 0 && saved.properties.is_empty() && !self.keeps_more {
            // Some plug-ins that have nothing beyond their ports answer "error" where they mean "nothing" (Carla's gain). One
            // that ever gave or was given more has settings to lose, and then an error is one.
            return Ok(s);
        }
        if r != 0 {
            return Err(format!(
                "the plug-in could not save its settings (error {r})"
            ));
        }
        self.keeps_more |= !saved.properties.is_empty();
        s.properties = saved.properties;
        Ok(s)
    }

    /// Control values the host posted and no block has taken: they are simply the new values of the ports.
    fn take_waiting(&mut self) {
        let link = Arc::clone(&self.link);
        let live = &mut self.live;
        link.params.drain_to_plugin(|pos, v| {
            let i = link.params.id_at(pos);
            let v = link.plain(&link.ports[i as usize], v);
            link.set_value(i, v);
            if let Some(l) = live.as_mut() {
                l.controls[i as usize] = v;
            }
        });
    }
}

fn default_property(key: &str, t: &Term) -> Option<Property> {
    let i = ids();
    let text = |ty: u32, s: &str| {
        let mut b = s.as_bytes().to_vec();
        b.push(0);
        (ty, b)
    };
    let (ty, data) = match t {
        Term::Iri(s) => match super::bundle::file_path(s) {
            Some(p) => text(i.path, &p.to_string_lossy()),
            None => (i.urid, map(s).to_ne_bytes().to_vec()),
        },
        Term::Literal(s, dt, _) => match dt.rsplit(['#', '/']).next().unwrap_or("") {
            "integer" | "int" => (i.int, s.parse::<i32>().ok()?.to_ne_bytes().to_vec()),
            "long" => (i.long, s.parse::<i64>().ok()?.to_ne_bytes().to_vec()),
            "decimal" | "float" => (i.float, s.parse::<f32>().ok()?.to_ne_bytes().to_vec()),
            "double" => (i.double, s.parse::<f64>().ok()?.to_ne_bytes().to_vec()),
            "boolean" => (i.bool_, i32::from(s == "true").to_ne_bytes().to_vec()),
            "Path" => text(i.path, s),
            _ => text(i.string, s),
        },
        Term::Blank(_) => return None,
    };
    Property::new(map(key), ty, STATE_POD | STATE_PORTABLE, &data)
}

// ---- state callbacks ----

struct Saved {
    properties: Vec<Property>,
    refused: Option<String>,
}
unsafe extern "C" fn store_cb(
    h: *mut c_void,
    key: u32,
    value: *const c_void,
    size: usize,
    ty: u32,
    flags: u32,
) -> u32 {
    if h.is_null() || (value.is_null() && size > 0) {
        return 1;
    }
    // SAFETY: the handle is the `Saved` of the running `save`; the plug-in passes `size` bytes.
    let (s, data) = unsafe {
        let data: &[u8] = if size == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(value.cast(), size)
        };
        (&mut *h.cast::<Saved>(), data)
    };
    if flags & STATE_POD == 0 {
        s.refused
            .get_or_insert("the plug-in keeps a setting in a form that cannot be saved".into());
        return 3;
    }
    if size > crate::state::MAX_STATE_BYTES {
        s.refused
            .get_or_insert("the plug-in's settings are too large".into());
        return 6;
    }
    match Property::new(key, ty, flags, data) {
        Some(p) => {
            s.properties.retain(|q| q.key != p.key);
            s.properties.push(p);
            0
        }
        None => {
            s.refused
                .get_or_insert("the plug-in gave a setting that cannot be read".into());
            2
        }
    }
}
unsafe extern "C" fn retrieve_cb(
    h: *mut c_void,
    key: u32,
    size: *mut usize,
    ty: *mut u32,
    flags: *mut u32,
) -> *const c_void {
    if h.is_null() {
        return std::ptr::null();
    }
    // SAFETY: the handle is the list of the running `restore`; the out pointers are valid or null.
    unsafe {
        let v = &*(h as *const Vec<(u32, u32, u32, usize, Vec<u64>)>);
        let Some((_, t, f, n, w)) = v.iter().find(|p| p.0 == key) else {
            return std::ptr::null();
        };
        for (p, x) in [(ty, *t), (flags, *f)] {
            if !p.is_null() {
                *p = x;
            }
        }
        if !size.is_null() {
            *size = *n;
        }
        w.as_ptr().cast()
    }
}

extern "C" {
    fn strdup(s: *const c_char) -> *mut c_char;
    fn free(p: *mut c_void);
}
/// Files a plug-in refers to keep their absolute path in the project.
unsafe extern "C" fn same_path(_: *mut c_void, p: *const c_char) -> *mut c_char {
    if p.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: NUL-terminated; the copy is freed by the plug-in with `free_path` or, in older ones, `free`.
    unsafe { strdup(p) }
}
unsafe extern "C" fn free_path(_: *mut c_void, p: *mut c_char) {
    // SAFETY: made by `strdup`, or null.
    unsafe { free(p.cast()) }
}
struct Paths(Box<MapPath>, Box<FreePath>);
impl Paths {
    fn new() -> Paths {
        Paths(
            Box::new(MapPath {
                handle: super::host::some_handle(),
                abstract_path: same_path,
                absolute_path: same_path,
            }),
            Box::new(FreePath {
                handle: super::host::some_handle(),
                free_path,
            }),
        )
    }
    fn features(&self, f: &Features_) -> List {
        let mut v = f.for_state();
        v.push((
            c"http://lv2plug.in/ns/ext/state#mapPath",
            (&*self.0 as *const MapPath).cast(),
        ));
        v.push((
            c"http://lv2plug.in/ns/ext/state#freePath",
            (&*self.1 as *const FreePath).cast(),
        ));
        List::new(v)
    }
}

impl Live {
    fn connect(&self, port: u32, to: *mut c_void) {
        // SAFETY: a live instance; the buffer outlives it or is replaced before it goes.
        unsafe {
            if let Some(f) = (*self.d).connect_port {
                f(self.h, port, to)
            }
        }
    }
    fn connect_audio(&mut self, at: usize) {
        let m = self.ch.max;
        for i in 0..self.ins.len() {
            let (p, c) = self.ins[i];
            let to = self.ch.input[c * m + at..].as_mut_ptr();
            self.connect(p, to.cast());
        }
        for i in 0..self.keys.len() {
            let (p, c) = self.keys[i];
            let to = self.ch.key[c * m + at..].as_mut_ptr();
            self.connect(p, to.cast());
        }
        for i in 0..self.outs.len() {
            let (p, c) = self.outs[i];
            let to = self.ch.output[c * m + at..].as_mut_ptr();
            self.connect(p, to.cast());
        }
    }
    fn activate(&mut self, on: bool) {
        if self.active == on {
            return;
        }
        // SAFETY: a live instance.
        unsafe {
            let f = if on {
                (*self.d).activate
            } else {
                (*self.d).deactivate
            };
            if let Some(f) = f {
                f(self.h)
            }
        }
        self.active = on;
    }
    fn run(&mut self, frames: u32) {
        // SAFETY: a live, active instance whose ports are connected to buffers of at least `frames`.
        unsafe {
            if let Some(f) = (*self.d).run {
                f(self.h, frames)
            }
        }
        self.features.work.deliver(&mut self.answers);
    }

    /// The transport as a `time:Position` object, when it is not what the plug-in already expects.
    fn position(&mut self, t: Transport, n: usize) -> Option<([u8; 200], usize)> {
        let next = t.position_frames + if t.playing { n as i64 } else { 0 };
        let same = self.told.is_some_and(|(o, at)| {
            at == t.position_frames
                && Transport {
                    position_frames: 0,
                    beat: None,
                    ..o
                } == Transport {
                    position_frames: 0,
                    beat: None,
                    ..t
                }
        });
        self.told = Some((t, next));
        if same {
            return None;
        }
        let i = ids();
        let mut b = [0u8; 200];
        let mut at = 0;
        let mut put = |v: &[u8]| {
            b[at..at + v.len()].copy_from_slice(v);
            at += v.len();
        };
        let unit = t.denominator.max(1);
        let per_bar = t.numerator.max(1) as f64;
        let beats = t.quarter_notes(self.settings.sample_rate) * unit as f64 / 4.0;
        put(&0u32.to_ne_bytes());
        put(&i.position.to_ne_bytes());
        // key, context, size, type, value padded to 8 bytes
        let mut prop = |key: u32, ty: u32, v: &[u8]| {
            put(&key.to_ne_bytes());
            put(&0u32.to_ne_bytes());
            put(&(v.len() as u32).to_ne_bytes());
            put(&ty.to_ne_bytes());
            let mut w = [0u8; 8];
            w[..v.len()].copy_from_slice(v);
            put(&w);
        };
        let speed = f32::from(u8::from(t.playing));
        prop(i.time_frame, i.long, &t.position_frames.to_ne_bytes());
        prop(i.speed, i.float, &speed.to_ne_bytes());
        prop(
            i.bar,
            i.long,
            &((beats / per_bar).floor() as i64).to_ne_bytes(),
        );
        prop(
            i.bar_beat,
            i.float,
            &(beats.rem_euclid(per_bar) as f32).to_ne_bytes(),
        );
        prop(i.beat_unit, i.int, &unit.to_ne_bytes());
        prop(i.beats_per_bar, i.float, &(per_bar as f32).to_ne_bytes());
        prop(i.bpm, i.float, &(t.tempo as f32).to_ne_bytes());
        Some((b, at))
    }

    fn process(
        &mut self,
        link: &Link,
        block: &mut Block<'_, '_>,
        events: &[MidiEvent],
        key: &[&[f32]],
    ) -> Result<(), ProcessError> {
        let n = self.ch.load(block, key)?;
        if n == 0 {
            return Ok(());
        }
        self.activate(true);
        // values from the host, unless automation speaks for the parameter in this block
        let (controls, points) = (&mut self.controls, &self.points);
        link.params.drain_to_plugin(|pos, v| {
            let i = link.params.id_at(pos);
            if !points.has(i) {
                let v = link.plain(&link.ports[i as usize], v);
                controls[i as usize] = v;
                link.set_value(i, v);
            }
        });
        for p in link
            .ports
            .iter()
            .filter(|p| p.role == Role::Tempo && p.input)
        {
            self.controls[p.index as usize] = block.transport.tempo as f32;
        }
        self.midi.clear();
        if self.layout.takes_events {
            let mut last = 0;
            for e in events {
                last = e.offset.min(n as u32 - 1).max(last);
                let (midi, stats) = (&mut self.midi, &mut self.stats);
                self.notes.messages(e, |m| {
                    if midi.len() < midi.capacity() {
                        let mut b = [0u8; 3];
                        b[..m.len()].copy_from_slice(m);
                        midi.push((last, b, m.len()));
                    } else {
                        stats.dropped_in = stats.dropped_in.saturating_add(1);
                    }
                });
            }
        } else {
            self.stats.ignored = self.stats.ignored.saturating_add(events.len() as u32);
        }
        let position = if self.seq_in.iter().any(|s| s.time) {
            self.position(block.transport, n)
        } else {
            None
        };
        self.points.sort();
        let i = ids();
        let (mut at, mut next_point, mut next_event, mut cut) = (0u32, 0usize, 0usize, false);
        while (at as usize) < n {
            let end = self.points.piece(&mut next_point, at, n as u32, |port, v| {
                self.controls[port as usize] = v;
                link.set_value(port, v);
            });
            for s in self.seq_in.iter_mut() {
                s.begin();
                if at == 0 {
                    if let (Some((b, len)), true) = (&position, s.time) {
                        s.push(0, i.object, &b[..*len]);
                    }
                }
            }
            if at == 0 {
                while let Some((port, words, len)) = link.from_ui.pop(&mut self.ui_buf) {
                    // an atom with its header, as the window wrote it
                    if let (Some(s), true) =
                        (self.seq_in.iter_mut().find(|s| s.port == port), len >= 8)
                    {
                        // SAFETY: the words as bytes; `len` of them were written.
                        let b =
                            unsafe { std::slice::from_raw_parts(words.as_ptr().cast::<u8>(), len) };
                        s.push(0, words[1], &b[8..]);
                    }
                }
            }
            while let Some((offset, m, len)) = self.midi.get(next_event) {
                if *offset >= end {
                    break;
                }
                for s in self.seq_in.iter_mut().filter(|s| s.midi) {
                    if !s.push(offset - at, i.midi, &m[..*len]) {
                        self.stats.dropped_in = self.stats.dropped_in.saturating_add(1);
                    }
                }
                next_event += 1;
            }
            for s in self.seq_out.iter_mut() {
                s.offer();
            }
            if at > 0 {
                cut = true;
                self.connect_audio(at as usize);
            }
            self.run(end - at);
            let ui = link.ui_open.load(Ordering::Relaxed);
            let (out, stats) = (&mut self.out, &mut self.stats);
            for s in self.seq_out.iter_mut() {
                let port = s.port;
                s.each(|frame, ty, atom| {
                    if ty == i.midi {
                        let offset = at.saturating_add(frame).min(n as u32 - 1);
                        match from_midi(offset, &atom[8..]) {
                            Some(e) if out.len() < out.capacity() => out.push(e),
                            Some(_) => stats.dropped_out = stats.dropped_out.saturating_add(1),
                            None => stats.other_out = stats.other_out.saturating_add(1),
                        }
                    }
                    if ui {
                        link.to_ui.push(port, atom); // a window that is behind misses some
                    }
                });
            }
            at = end;
        }
        if cut {
            self.connect_audio(0);
        }
        for p in link
            .ports
            .iter()
            .filter(|p| !p.input && p.kind == Kind::Control)
        {
            let v = self.controls[p.index as usize];
            if v.is_finite() && v.to_bits() != link.values[p.index as usize].load(Ordering::Relaxed)
            {
                link.set_value(p.index, v);
                if let Some(pos) = link.params.position_of(p.index) {
                    link.params.post_from_plugin(pos, link.normal(p, v));
                }
            }
        }
        let l = self.latency();
        if l != self.layout.latency {
            self.layout.latency = l;
            link.params.add_restart(RESTART_LATENCY_CHANGED);
        }
        self.ch.store(block, n)
    }

    fn latency(&self) -> u32 {
        self.latency_port
            .map(|p| self.controls[p as usize])
            .filter(|v| v.is_finite())
            .map_or(0, |v| v.clamp(0.0, 1e7) as u32)
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.features.work.finish();
        if let Some(t) = self.worker.take() {
            let _ = t.join(); // nothing of the plug-in may run while it is taken down
        }
        self.activate(false);
        // SAFETY: made by `instantiate`, taken down once.
        unsafe {
            if let Some(f) = (*self.d).cleanup {
                f(self.h)
            }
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
        // what is set now is carried over to the new instance
        if self.live.is_some() {
            self.take_waiting();
            self.waiting = Some(self.collect()?);
        }
        let first = self.waiting.is_none();
        self.unprepare()?;
        let l = self.make(s)?;
        self.live = Some(l);
        if first {
            if let Some(d) = self.default_settings() {
                self.restore(&d)?;
            }
        }
        if let Some(w) = self.waiting.take() {
            self.restore(&w)?;
        }
        let l = self.live.as_mut().ok_or("the plug-in is not ready")?;
        l.features.work.immediate(s.offline);
        if !s.offline {
            l.worker = l.features.work.start();
        }
        if l.latency_port.is_some() {
            // a run of no frames is how LV2 lets a host ask for the latency
            l.activate(true);
            for q in l.seq_in.iter_mut() {
                q.begin();
            }
            for q in l.seq_out.iter_mut() {
                q.offer();
            }
            l.run(0);
            l.layout.latency = l.latency();
        }
        Ok(l.layout)
    }
    fn unprepare(&mut self) -> Result<(), String> {
        self.live = None;
        Ok(())
    }
    fn parameters(&self) -> &[ParameterDesc] {
        &self.descs
    }
    fn param_handle(&self) -> ParamHandle {
        ParamHandle(Arc::clone(&self.link.params))
    }
    fn get_normalized(&self, id: u32) -> Option<f64> {
        self.link.params.position_of(id)?;
        let p = &self.link.ports[id as usize];
        Some(self.link.normal(p, self.link.value(id)))
    }
    fn set_normalized(&mut self, id: u32, value: f64) -> Result<(), String> {
        let pos = self
            .link
            .params
            .position_of(id)
            .ok_or_else(|| format!("no parameter {id}"))?;
        let p = &self.link.ports[id as usize];
        if value.is_nan() || !p.input {
            return Err("the value cannot be set".into());
        }
        self.link.set_value(id, self.link.plain(p, value));
        self.link.params.post_to_plugin(pos, value.clamp(0.0, 1.0));
        Ok(())
    }
    fn value_string(&self, id: u32, normalized: f64) -> Option<String> {
        self.link.params.position_of(id)?;
        let p = &self.link.ports[id as usize];
        let v = self.link.plain(p, normalized);
        if p.toggled {
            return Some(if v > 0.0 { "On" } else { "Off" }.into());
        }
        if let Some((_, l)) = p.points.iter().find(|x| x.0 == v) {
            return Some(l.clone());
        }
        let n = if p.integer || v.abs() >= 1000.0 {
            format!("{v:.0}")
        } else if v.abs() >= 10.0 {
            format!("{v:.1}")
        } else {
            format!("{v:.2}")
        };
        Some(if p.unit.is_empty() {
            n
        } else {
            format!("{n} {}", p.unit)
        })
    }
    fn queue_param_point(&mut self, id: u32, offset: u32, normalized: f64) -> bool {
        let Some(l) = self.live.as_mut() else {
            return false;
        };
        if self.link.params.position_of(id).is_none()
            || normalized.is_nan()
            || offset >= l.settings.max_block
        {
            return false;
        }
        let p = &self.link.ports[id as usize];
        // a meter takes no value, which is no error
        !p.input || l.points.add(offset, id, self.link.plain(p, normalized))
    }
    fn process_with_key(
        &mut self,
        block: &mut Block<'_, '_>,
        events: &[MidiEvent],
        key: &[&[f32]],
    ) -> Result<(), ProcessError> {
        let Some(l) = self.live.as_mut() else {
            return Err(ProcessError::NotPrepared);
        };
        l.out.clear();
        let r = l.process(&self.link, block, events, key);
        l.points.clear();
        if r.is_err() {
            for c in block.output.iter_mut() {
                c.fill(0.0);
            }
            l.problem |= r == Err(ProcessError::BadOutput);
        }
        r
    }
    fn output_events(&self) -> &[MidiEvent] {
        self.live.as_ref().map_or(&[], |l| &l.out)
    }
    fn stop_processing(&mut self) {
        if let Some(l) = self.live.as_mut() {
            l.activate(false); // the next block activates it, which clears what it was playing
            l.notes = Notes::default();
            l.told = None;
        }
    }
    fn save_state(&mut self) -> Result<PluginState, String> {
        self.take_waiting();
        let s = match (&self.live, &self.waiting) {
            (None, Some(w)) => w.clone(),
            _ => self.collect()?,
        };
        Ok(PluginState {
            class_id: self.cid,
            component: s.to_bytes(),
            controller: None,
        })
    }
    fn load_state(&mut self, s: &PluginState) -> Result<(), String> {
        if s.class_id != self.cid {
            return Err("the saved settings belong to a different plug-in".into());
        }
        let s = Settings::from_bytes(&s.component).ok_or("the saved settings are damaged")?;
        if self.live.is_none() {
            self.waiting = Some(s);
            return Ok(());
        }
        let offline = self.live.as_ref().is_some_and(|l| l.settings.offline);
        if let Some(l) = &self.live {
            l.features.work.settle();
            l.features.work.immediate(true); // files are loaded before this returns
        }
        let r = self.restore(&s);
        if let Some(l) = &self.live {
            l.features.work.immediate(offline);
        }
        self.link.params.discard_pending_to_plugin();
        r
    }
    fn refresh_latency(&mut self) -> Option<u32> {
        self.live.as_ref().map(|l| l.layout.latency)
    }
    fn tail_samples(&self) -> u32 {
        self.live
            .as_ref()
            .map_or(0, |l| (l.settings.sample_rate * TAIL_SECONDS) as u32)
    }
    fn parameter_flushes(&self) -> u64 {
        0 // a control value needs no `run` to count as set
    }
    fn take_problem(&mut self) -> bool {
        self.live
            .as_mut()
            .is_some_and(|l| std::mem::take(&mut l.problem))
    }
    fn take_event_stats(&mut self) -> EventStats {
        self.live
            .as_mut()
            .map_or_else(EventStats::default, |l| std::mem::take(&mut l.stats))
    }
    fn sounding_notes(&self) -> usize {
        self.live.as_ref().map_or(0, |l| l.notes.count())
    }
    fn editor_source(&self) -> Option<Box<dyn EditorSource>> {
        let l = self.live.as_ref()?;
        if self.plugin.uis.is_empty() {
            return None;
        }
        // SAFETY: a live descriptor.
        let data = unsafe { (*self.d).extension_data };
        Some(Box::new(super::ui::Source {
            link: Arc::clone(&self.link),
            uis: self.plugin.uis.clone(),
            plugin: self.plugin.uri.clone(),
            instance: HandlePtr(l.h),
            data,
            features: Arc::clone(&l.features),
            lib: Arc::clone(&self.lib),
        }))
    }
}
