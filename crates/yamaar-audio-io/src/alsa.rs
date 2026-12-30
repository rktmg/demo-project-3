//! Linux back-end: ALSA, loaded at run time with `dlopen("libasound.so.2")` (no build-time dependency, no crate).
//! Uses only the simple PCM API: `snd_pcm_open`, `snd_pcm_set_params`, `snd_pcm_writei`, `snd_pcm_recover`, `snd_pcm_delay`,
//! and the name-hint API for enumeration. Float32 output when the device accepts it, otherwise 16-bit with TPDF dither.
//! Listing: ALSA names one sound card many times (`hw`, `plughw`, `front`, `sysdefault`, `dmix`…). The list has one entry per
//! physical card and device, under ALSA's own description and in ALSA's order; see [`reduce`].
//! Status: tested against ALSA's built-in `null` device; NOT tested with real hardware.
//! Unsafe is confined to this file: FFI calls through function pointers that were resolved by `dlsym` and are never unloaded.
#![allow(unsafe_code)]

use crate::capture::{CaptureStream, ReadReport, Source};
use crate::device::*;
use crate::error::{AudioError, AudioResult};
use crate::pump::{PumpStream, Sink, WriteReport};
use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use yamaar_media::{quantize, DitherRng, SampleFormat};

#[link(name = "dl")]
extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn free(p: *mut c_void);
}
const RTLD_NOW: c_int = 2;
const SND_PCM_STREAM_PLAYBACK: c_int = 0;
const SND_PCM_STREAM_CAPTURE: c_int = 1;
const SND_PCM_FORMAT_S16_LE: c_int = 2;
const SND_PCM_FORMAT_FLOAT_LE: c_int = 14;
const SND_PCM_ACCESS_RW_INTERLEAVED: c_int = 3;
const EPIPE: c_int = 32;
const EAGAIN: c_int = 11;
const SND_PCM_NONBLOCK: c_int = 1;
/// Sample rates and buffer sizes that are asked from the device (the device says yes or no to each).
const RATE_CANDIDATES: [u32; 9] = [
    8000, 22050, 32000, 44100, 48000, 88200, 96000, 176400, 192000,
];
const BUFFER_CANDIDATES: [u32; 10] = [16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192];

type Pcm = *mut c_void;

#[derive(Clone, Copy)]
struct Api {
    open: unsafe extern "C" fn(*mut Pcm, *const c_char, c_int, c_int) -> c_int,
    close: unsafe extern "C" fn(Pcm) -> c_int,
    set_params: unsafe extern "C" fn(Pcm, c_int, c_int, u32, u32, c_int, u32) -> c_int,
    writei: unsafe extern "C" fn(Pcm, *const c_void, c_ulong) -> c_long,
    readi: unsafe extern "C" fn(Pcm, *mut c_void, c_ulong) -> c_long,
    recover: unsafe extern "C" fn(Pcm, c_int, c_int) -> c_int,
    prepare: unsafe extern "C" fn(Pcm) -> c_int,
    drop_: unsafe extern "C" fn(Pcm) -> c_int,
    delay: unsafe extern "C" fn(Pcm, *mut c_long) -> c_int,
    strerror: unsafe extern "C" fn(c_int) -> *const c_char,
    hint: unsafe extern "C" fn(c_int, *const c_char, *mut *mut *mut c_void) -> c_int,
    hint_get: unsafe extern "C" fn(*const c_void, *const c_char) -> *mut c_char,
    hint_free: unsafe extern "C" fn(*mut *mut c_void) -> c_int,
    hw_malloc: unsafe extern "C" fn(*mut *mut c_void) -> c_int,
    hw_free: unsafe extern "C" fn(*mut c_void),
    hw_any: unsafe extern "C" fn(Pcm, *mut c_void) -> c_int,
    hw_test_rate: unsafe extern "C" fn(Pcm, *mut c_void, u32, c_int) -> c_int,
    hw_test_period: unsafe extern "C" fn(Pcm, *mut c_void, c_ulong, c_int) -> c_int,
    hw_channels_max: unsafe extern "C" fn(*const c_void, *mut c_uint) -> c_int,
}

fn api() -> AudioResult<Api> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(load)
        .clone()
        .map_err(AudioError::BackendUnavailable)
}

fn load() -> Result<Api, String> {
    let name = CString::new("libasound.so.2").unwrap();
    // SAFETY: plain dlopen of a system library by name; the handle is intentionally never closed.
    let h = unsafe { dlopen(name.as_ptr(), RTLD_NOW) };
    if h.is_null() {
        return Err(
            "libasound.so.2 (ALSA) could not be loaded; install the ALSA runtime library".into(),
        );
    }
    macro_rules! sym {
        ($n:literal) => {{
            let c = CString::new($n).unwrap();
            // SAFETY: dlsym on a live handle; the signature is declared in `Api` to match the ALSA C prototype.
            let p = unsafe { dlsym(h, c.as_ptr()) };
            if p.is_null() {
                return Err(format!("ALSA symbol {} not found", $n));
            }
            // SAFETY: the pointer came from dlsym for this exact C function.
            unsafe { std::mem::transmute(p) }
        }};
    }
    Ok(Api {
        open: sym!("snd_pcm_open"),
        close: sym!("snd_pcm_close"),
        set_params: sym!("snd_pcm_set_params"),
        writei: sym!("snd_pcm_writei"),
        readi: sym!("snd_pcm_readi"),
        recover: sym!("snd_pcm_recover"),
        prepare: sym!("snd_pcm_prepare"),
        drop_: sym!("snd_pcm_drop"),
        delay: sym!("snd_pcm_delay"),
        strerror: sym!("snd_strerror"),
        hint: sym!("snd_device_name_hint"),
        hint_get: sym!("snd_device_name_get_hint"),
        hint_free: sym!("snd_device_name_free_hint"),
        hw_malloc: sym!("snd_pcm_hw_params_malloc"),
        hw_free: sym!("snd_pcm_hw_params_free"),
        hw_any: sym!("snd_pcm_hw_params_any"),
        hw_test_rate: sym!("snd_pcm_hw_params_test_rate"),
        hw_test_period: sym!("snd_pcm_hw_params_test_period_size"),
        hw_channels_max: sym!("snd_pcm_hw_params_get_channels_max"),
    })
}

fn err_text(a: &Api, code: c_int) -> String {
    // SAFETY: snd_strerror returns a pointer to a static NUL-terminated string.
    unsafe {
        let p = (a.strerror)(code);
        if p.is_null() {
            format!("error {code}")
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}

pub struct AlsaBackend;

impl AlsaBackend {
    pub fn new() -> AlsaBackend {
        AlsaBackend
    }
}

impl Default for AlsaBackend {
    fn default() -> Self {
        Self::new()
    }
}

struct AlsaSink {
    api: Api,
    pcm: Pcm,
    channels: usize,
    frames: usize,
    float: bool,
    i16buf: Vec<i16>,
    dither: DitherRng,
}

// SAFETY: the PCM handle is only used from the single pump thread after construction.
unsafe impl Send for AlsaSink {}

impl Sink for AlsaSink {
    fn prepare(&mut self) -> AudioResult<()> {
        // SAFETY: valid open PCM handle.
        let r = unsafe { (self.api.prepare)(self.pcm) };
        if r < 0 {
            return Err(AudioError::StreamFailed(format!(
                "snd_pcm_prepare: {}",
                err_text(&self.api, r)
            )));
        }
        Ok(())
    }

    fn write_period(&mut self, interleaved: &[f32]) -> AudioResult<WriteReport> {
        let (ptr, bytes_per_frame): (*const u8, usize) = if self.float {
            (interleaved.as_ptr() as *const u8, 4 * self.channels)
        } else {
            for (o, i) in self.i16buf.iter_mut().zip(interleaved) {
                *o = quantize(*i, SampleFormat::Pcm16, Some(&mut self.dither)) as i16;
            }
            (self.i16buf.as_ptr() as *const u8, 2 * self.channels)
        };
        let mut off = 0usize;
        let mut rep = WriteReport::default();
        let mut spins = 0;
        while off < self.frames {
            // SAFETY: `ptr` points to `frames * bytes_per_frame` valid bytes; we pass the remaining frame count and advanced offset.
            let r = unsafe {
                (self.api.writei)(
                    self.pcm,
                    ptr.add(off * bytes_per_frame) as *const c_void,
                    (self.frames - off) as c_ulong,
                )
            };
            if r >= 0 {
                off += r as usize;
                continue;
            }
            let e = r as c_int;
            if e == -EAGAIN {
                spins += 1;
                if spins > 5000 {
                    return Err(AudioError::StreamFailed(
                        "device did not accept audio (EAGAIN)".into(),
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
                continue;
            }
            // SAFETY: valid handle; recover handles under-run (EPIPE) and suspend.
            let rc = unsafe { (self.api.recover)(self.pcm, e, 1) };
            if rc < 0 {
                return Err(AudioError::StreamFailed(format!(
                    "snd_pcm_writei: {}",
                    err_text(&self.api, rc)
                )));
            }
            if e == -EPIPE {
                rep.xruns += 1;
            }
        }
        let mut d: c_long = 0;
        // SAFETY: valid handle and out-pointer.
        if unsafe { (self.api.delay)(self.pcm, &mut d) } >= 0 && d > 0 {
            rep.latency_frames = d as u32;
            rep.measured = true;
        }
        Ok(rep)
    }
}

impl Drop for AlsaSink {
    fn drop(&mut self) {
        // SAFETY: valid handle, closed exactly once.
        unsafe {
            (self.api.drop_)(self.pcm);
            (self.api.close)(self.pcm);
        }
    }
}

/// Opens `name` for playback or capture and sets float32 (or, if the device refuses, 16-bit) interleaved parameters.
/// Returns the handle and whether the samples are float.
fn open_pcm(a: &Api, name: &str, stream: c_int, config: StreamConfig) -> AudioResult<(Pcm, bool)> {
    let cname = CString::new(name).map_err(|_| AudioError::DeviceNotFound(name.to_string()))?;
    let mut pcm: Pcm = std::ptr::null_mut();
    // SAFETY: valid out-pointer and C string.
    let r = unsafe { (a.open)(&mut pcm, cname.as_ptr(), stream, 0) };
    if r < 0 {
        let text = err_text(a, r);
        return Err(if r == -2 || r == -19 {
            AudioError::DeviceNotFound(format!("{name}: {text}"))
        } else {
            AudioError::OpenFailed(format!("{name}: {text}"))
        });
    }
    let latency_us = ((config.period_frames as u64 * 3 * 1_000_000) / config.sample_rate as u64)
        .max(20_000) as u32;
    let set = |format: c_int| {
        // SAFETY: valid open handle.
        unsafe {
            (a.set_params)(
                pcm,
                format,
                SND_PCM_ACCESS_RW_INTERLEAVED,
                config.channels as u32,
                config.sample_rate,
                1,
                latency_us,
            )
        }
    };
    let mut float = true;
    let mut rc = set(SND_PCM_FORMAT_FLOAT_LE);
    if rc < 0 {
        float = false;
        rc = set(SND_PCM_FORMAT_S16_LE);
    }
    if rc < 0 {
        let text = err_text(a, rc);
        // SAFETY: handle opened above, closed once.
        unsafe { (a.close)(pcm) };
        return Err(AudioError::InvalidConfig(format!(
            "{name}: {} Hz, {} channels: {text}",
            config.sample_rate, config.channels
        )));
    }
    Ok((pcm, float))
}

struct AlsaSource {
    api: Api,
    pcm: Pcm,
    channels: usize,
    frames: usize,
    float: bool,
    i16buf: Vec<i16>,
}

// SAFETY: the PCM handle is only used from the single capture thread after construction.
unsafe impl Send for AlsaSource {}

impl Source for AlsaSource {
    fn prepare(&mut self) -> AudioResult<()> {
        // SAFETY: valid open PCM handle. A capture stream starts when it is prepared and read from.
        let r = unsafe { (self.api.prepare)(self.pcm) };
        if r < 0 {
            return Err(AudioError::StreamFailed(format!(
                "snd_pcm_prepare: {}",
                err_text(&self.api, r)
            )));
        }
        Ok(())
    }

    fn read_period(&mut self, out: &mut [f32]) -> AudioResult<ReadReport> {
        let bytes_per_frame = if self.float { 4 } else { 2 } * self.channels;
        let ptr: *mut u8 = if self.float {
            out.as_mut_ptr() as *mut u8
        } else {
            self.i16buf.as_mut_ptr() as *mut u8
        };
        let mut off = 0usize;
        let mut rep = ReadReport::default();
        let mut spins = 0;
        while off < self.frames {
            // SAFETY: `ptr` points to `frames * bytes_per_frame` writable bytes; the offset and remaining count stay inside it.
            let r = unsafe {
                (self.api.readi)(
                    self.pcm,
                    ptr.add(off * bytes_per_frame) as *mut c_void,
                    (self.frames - off) as c_ulong,
                )
            };
            if r >= 0 {
                off += r as usize;
                continue;
            }
            let e = r as c_int;
            if e == -EAGAIN {
                spins += 1;
                if spins > 5000 {
                    return Err(AudioError::StreamFailed(
                        "device did not deliver audio (EAGAIN)".into(),
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
                continue;
            }
            // SAFETY: valid handle; recover handles over-run (EPIPE) and suspend.
            let rc = unsafe { (self.api.recover)(self.pcm, e, 1) };
            if rc < 0 {
                return Err(AudioError::StreamFailed(format!(
                    "snd_pcm_readi: {}",
                    err_text(&self.api, rc)
                )));
            }
            if e == -EPIPE {
                rep.xruns += 1;
            }
        }
        if !self.float {
            crate::capture::pcm16_to_f32(&self.i16buf, out);
        }
        let mut d: c_long = 0;
        // SAFETY: valid handle and out-pointer.
        if unsafe { (self.api.delay)(self.pcm, &mut d) } >= 0 && d > 0 {
            rep.latency_frames = d as u32;
            rep.measured = true;
        }
        Ok(rep)
    }
}

impl Drop for AlsaSource {
    fn drop(&mut self) {
        // SAFETY: valid handle, closed exactly once.
        unsafe {
            (self.api.drop_)(self.pcm);
            (self.api.close)(self.pcm);
        }
    }
}

/// PCM names whose `DEV=` is the card's own device number.
const DIRECT: [&str; 4] = ["hw", "plughw", "dmix", "dsnoop"];
/// Names alsa-lib and its plug-ins define that are converters, sinks to nothing or bridges, not devices.
const PSEUDO: [&str; 13] = [
    "null",
    "samplerate",
    "samplerate_best",
    "samplerate_medium",
    "speexrate",
    "speex",
    "lavrate",
    "jack",
    "oss",
    "pulse",
    "pipewire",
    "upmix",
    "vdownmix",
];

/// The card (its id, or its number as text) and device a PCM name means, e.g. `front:CARD=PCH,DEV=0` or `hw:1,0`.
/// The device is `None` where the name counts differently (`hdmi:CARD=NVidia,DEV=1` is the second HDMI socket).
pub fn card_and_device(pcm: &str) -> Option<(String, Option<u32>)> {
    let (prefix, args) = pcm.split_once(':')?;
    let (mut card, mut dev) = (None, None);
    for (i, a) in args.split(',').enumerate() {
        let a = a.trim();
        match a.split_once('=') {
            Some(("CARD", v)) => card = Some(v.to_string()),
            Some(("DEV", v)) => dev = v.parse().ok(),
            Some(_) => {}
            None if i == 0 && !a.is_empty() => card = Some(a.to_string()),
            None if i == 1 => dev = a.parse().ok(),
            None => {}
        }
    }
    let card = card?;
    let known = DIRECT.contains(&prefix);
    let first =
        matches!(prefix, "sysdefault" | "front" | "default") || prefix.starts_with("surround");
    Some(if known || (first && dev.unwrap_or(0) == 0) {
        (card, Some(dev.unwrap_or(0)))
    } else {
        (card, None)
    })
}

/// A sound card as the kernel shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub number: u32,
    pub id: String,
    /// USB devices: `vendor:product:serial`, or `vendor:product@port` without a serial number of its own. ALSA's own number and
    /// id depend on the order in which devices are plugged in; this does not.
    pub usb: Option<String>,
}

/// Number and id of every sound card (`/proc/asound/cards`: " 0 [PCH            ]: HDA-Intel - HDA Intel PCH").
fn parse_cards(text: &str) -> Vec<(u32, String)> {
    text.lines()
        .filter_map(|l| {
            let (n, rest) = l.split_once('[')?;
            let (id, _) = rest.split_once(']')?;
            Some((n.trim().parse().ok()?, id.trim().to_string()))
        })
        .collect()
}

pub fn cards() -> Vec<Card> {
    cards_in(Path::new("/"))
}

/// The cards of the system whose `/proc` and `/sys` are below `root`.
fn cards_in(root: &Path) -> Vec<Card> {
    let text = std::fs::read_to_string(root.join("proc/asound/cards")).unwrap_or_default();
    // (number, id, vendor:product, serial, port)
    type Usb = (String, String, String);
    let found: Vec<(u32, String, Option<Usb>)> = parse_cards(&text)
        .into_iter()
        .map(|(n, id)| {
            // the card belongs to an interface of the USB device: its folder is one up
            let usb = std::fs::canonicalize(root.join(format!("sys/class/sound/card{n}/device")))
                .ok()
                .and_then(|i| {
                    let d = i.parent()?;
                    let read = |f: &str| {
                        std::fs::read_to_string(d.join(f))
                            .map(|t| t.trim().to_string())
                            .ok()
                    };
                    let kind = format!("{}:{}", read("idVendor")?, read("idProduct")?);
                    let port = d.file_name()?.to_string_lossy().into_owned();
                    Some((kind, read("serial").unwrap_or_default(), port))
                });
            (n, id, usb)
        })
        .collect();
    let twins = |u: &Usb| {
        found
            .iter()
            .filter(|f| f.2.as_ref().is_some_and(|x| (&x.0, &x.1) == (&u.0, &u.1)))
            .count()
            > 1
    };
    found
        .iter()
        .map(|(number, id, usb)| Card {
            number: *number,
            id: id.clone(),
            usb: usb.as_ref().map(|u| {
                // some makers give every unit the same serial number: then only the port tells them apart
                if u.1.is_empty() || twins(u) {
                    format!("{}@{}", u.0, u.2)
                } else {
                    format!("{}:{}", u.0, u.1)
                }
            }),
        })
        .collect()
}

/// The card given by id or number.
pub fn find_card<'a>(cards: &'a [Card], card: &str) -> Option<&'a Card> {
    let n = card.parse::<u32>().ok();
    cards
        .iter()
        .find(|c| c.id == card)
        .or_else(|| cards.iter().find(|c| Some(c.number) == n))
}

const USB_ID: &str = "alsa-usb:";

/// The id of device `dev` of a card: by the USB device where there is one, else by ALSA's card id.
pub fn device_id(cards: &[Card], card: &str, dev: u32) -> String {
    match find_card(cards, card) {
        Some(Card { usb: Some(u), .. }) => format!("{USB_ID}{u},DEV={dev}"),
        Some(c) => format!("plughw:CARD={},DEV={dev}", c.id),
        None => format!("plughw:CARD={card},DEV={dev}"),
    }
}

/// The PCM name an id means now; `None` when its USB device is not plugged in.
pub fn pcm_name(cards: &[Card], id: &str) -> Option<String> {
    let Some(rest) = id.strip_prefix(USB_ID) else {
        return Some(id.to_string());
    };
    let (usb, dev) = rest.rsplit_once(",DEV=")?;
    let card = cards.iter().find(|c| c.usb.as_deref() == Some(usb))?;
    Some(format!("plughw:CARD={},DEV={dev}", card.id))
}

fn locate(id: Option<&str>) -> AudioResult<String> {
    let id = id.unwrap_or("default");
    if !id.starts_with(USB_ID) {
        return Ok(id.to_string());
    }
    pcm_name(&cards(), id).ok_or_else(|| AudioError::DeviceNotFound(id.to_string()))
}

/// The words of the user's and the system's own ALSA configuration, without comments. alsa-lib and its plug-ins keep theirs
/// elsewhere, so a PCM that belongs to no card and is not named here is one of their converters.
fn configured_words(files: &[PathBuf]) -> Vec<String> {
    let mut v = Vec::new();
    for f in files {
        for l in std::fs::read_to_string(f).unwrap_or_default().lines() {
            let l = l.split('#').next().unwrap_or("");
            let word = |c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
            v.extend(l.split(word).filter(|w| !w.is_empty()).map(str::to_string));
        }
    }
    v
}

fn configuration_files() -> Vec<PathBuf> {
    let mut v = vec![PathBuf::from("/etc/asound.conf")];
    if let Some(h) = std::env::var_os("HOME").map(PathBuf::from) {
        v.push(h.join(".asoundrc"));
        v.push(h.join(".config/alsa/asoundrc"));
    }
    v
}

/// One entry per physical card and device from ALSA's list of PCM names, in ALSA's order. The entry is opened through
/// `plughw` (the hardware, with format conversion). A name that belongs to no card is a virtual device when somebody set it up
/// in a configuration file (`configured`), otherwise a converter, a bridge or a sink to nothing.
fn reduce(hints: Vec<(String, String)>, cards: &[Card], configured: &[String]) -> Vec<DeviceInfo> {
    // cards for which the exact device is known from at least one name: their other names are the same devices again
    let exact: Vec<String> = hints
        .iter()
        .filter(|h| DIRECT.contains(&h.0.split(':').next().unwrap_or("")))
        .filter_map(|h| card_and_device(&h.0).map(|c| c.0))
        .collect();
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for (pcm, desc) in hints {
        let mut d = DeviceInfo {
            id: pcm.clone(),
            name: desc.clone(),
            backend: "alsa",
            ..Default::default()
        };
        match card_and_device(&pcm) {
            None if pcm == "default" => {
                d.is_default = true;
                d.kind = DeviceKind::DefaultAlias;
            }
            None => {
                d.kind = if !PSEUDO.contains(&pcm.as_str()) && configured.contains(&pcm) {
                    DeviceKind::Virtual
                } else {
                    DeviceKind::Pseudo
                };
            }
            Some((card, dev)) => {
                if !DIRECT.contains(&pcm.split(':').next().unwrap_or("")) && exact.contains(&card) {
                    continue;
                }
                if let Some(n) = dev {
                    d.id = device_id(cards, &card, n);
                }
                if seen.contains(&d.id) {
                    continue;
                }
                seen.push(d.id.clone());
                d.kind = if desc.to_uppercase().contains("HDMI") || pcm.starts_with("hdmi") {
                    DeviceKind::Hdmi
                } else if find_card(cards, &card).is_some_and(|c| c.usb.is_some()) {
                    DeviceKind::Usb
                } else {
                    DeviceKind::Unknown
                };
                d.adapter = card;
            }
        }
        out.push(d);
    }
    out
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").trim().to_string()
}

impl AlsaBackend {
    /// (PCM name, first line of its description) of one direction from ALSA's name hints (a hint without direction serves both).
    fn hints(&self, want_input: bool) -> AudioResult<Vec<(String, String)>> {
        let a = api()?;
        let iface = CString::new("pcm").unwrap();
        let (k_name, k_desc, k_ioid) = (
            CString::new("NAME").unwrap(),
            CString::new("DESC").unwrap(),
            CString::new("IOID").unwrap(),
        );
        let mut hints: *mut *mut c_void = std::ptr::null_mut();
        // SAFETY: documented ALSA name-hint API; `hints` is freed with snd_device_name_free_hint below.
        let r = unsafe { (a.hint)(-1, iface.as_ptr(), &mut hints) };
        if r < 0 {
            return Err(AudioError::BackendUnavailable(format!(
                "snd_device_name_hint: {}",
                err_text(&a, r)
            )));
        }
        let mut out = Vec::new();
        let mut i = 0;
        // SAFETY: `hints` is a NULL-terminated array; each string from get_hint is malloc'd and freed with `free`.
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
                let Some(name) = get(&k_name) else { continue };
                let io = get(&k_ioid);
                // "Input" = capture only, "Output" = playback only, no IOID = both
                if (io.as_deref() == Some("Input")) != want_input && io.is_some() {
                    continue;
                }
                let desc = get(&k_desc)
                    .map(|d| first_line(&d))
                    .filter(|d| !d.is_empty())
                    .unwrap_or_else(|| name.clone());
                out.push((name, desc));
            }
            (a.hint_free)(hints);
        }
        Ok(out)
    }
    /// What the hardware accepts: `plughw` converts and would say yes to everything, so the plain `hw` device is asked.
    fn device_capabilities(&self, name: &str, stream: c_int) -> AudioResult<Capabilities> {
        if let Some(hw) = name.strip_prefix("plug").filter(|n| n.starts_with("hw:")) {
            match self.query_capabilities(hw, stream) {
                Ok(c) if !c.sample_rates.is_empty() && !c.buffer_sizes.is_empty() => return Ok(c),
                _ => {}
            }
        }
        self.query_capabilities(name, stream)
    }

    /// Opens the device without blocking and asks it which of the candidate rates and period sizes it accepts.
    fn query_capabilities(&self, name: &str, stream: c_int) -> AudioResult<Capabilities> {
        let a = api()?;
        let cname = CString::new(name).map_err(|_| AudioError::DeviceNotFound(name.to_string()))?;
        let mut pcm: Pcm = std::ptr::null_mut();
        // SAFETY: valid out-pointer and C string; non-blocking so a busy device fails at once instead of hanging.
        let r = unsafe { (a.open)(&mut pcm, cname.as_ptr(), stream, SND_PCM_NONBLOCK) };
        if r < 0 {
            let text = err_text(&a, r);
            return Err(if r == -2 || r == -19 {
                AudioError::DeviceNotFound(format!("{name}: {text}"))
            } else {
                AudioError::OpenFailed(format!("{name}: {text}"))
            });
        }
        let mut hw: *mut c_void = std::ptr::null_mut();
        // SAFETY: allocates a hw_params object, freed below; `pcm` is open.
        let mut rc = unsafe { (a.hw_malloc)(&mut hw) };
        if rc >= 0 {
            // SAFETY: `hw` and `pcm` are valid.
            rc = unsafe { (a.hw_any)(pcm, hw) };
        }
        let result = if rc < 0 {
            Err(AudioError::OpenFailed(format!(
                "{name}: {}",
                err_text(&a, rc)
            )))
        } else {
            let mut caps = Capabilities::default();
            for rate in RATE_CANDIDATES {
                // SAFETY: valid handles; the test does not change `hw`.
                if unsafe { (a.hw_test_rate)(pcm, hw, rate, 0) } == 0 {
                    caps.sample_rates.push(rate);
                }
            }
            for size in BUFFER_CANDIDATES {
                // SAFETY: as above.
                if unsafe { (a.hw_test_period)(pcm, hw, size as c_ulong, 0) } == 0 {
                    caps.buffer_sizes.push(size);
                }
            }
            Ok(caps)
        };
        // SAFETY: each handle was created above and is released exactly once.
        unsafe {
            if !hw.is_null() {
                (a.hw_free)(hw);
            }
            (a.close)(pcm);
        }
        result
    }
}

impl AlsaBackend {
    /// How many capture channels the device offers (`snd_pcm_hw_params_get_channels_max`, like JUCE's
    /// `getDeviceNumChannels`; plug PCMs report thousands, so the answer is clamped).
    fn query_max_input_channels(&self, name: &str) -> AudioResult<u16> {
        let a = api()?;
        let cname = CString::new(name).map_err(|_| AudioError::DeviceNotFound(name.to_string()))?;
        let mut pcm: Pcm = std::ptr::null_mut();
        // SAFETY: valid out-pointer and C string; non-blocking so a busy device fails at once instead of hanging.
        let r = unsafe {
            (a.open)(
                &mut pcm,
                cname.as_ptr(),
                SND_PCM_STREAM_CAPTURE,
                SND_PCM_NONBLOCK,
            )
        };
        if r < 0 {
            return Err(AudioError::OpenFailed(format!(
                "{name}: {}",
                err_text(&a, r)
            )));
        }
        let mut hw: *mut c_void = std::ptr::null_mut();
        // SAFETY: allocates a hw_params object, freed below; `pcm` is open.
        let mut rc = unsafe { (a.hw_malloc)(&mut hw) };
        if rc >= 0 {
            // SAFETY: `hw` and `pcm` are valid.
            rc = unsafe { (a.hw_any)(pcm, hw) };
        }
        let mut max: c_uint = 0;
        if rc >= 0 {
            // SAFETY: `hw` holds the device's parameter space; `max` is a valid out-pointer.
            rc = unsafe { (a.hw_channels_max)(hw, &mut max) };
        }
        // SAFETY: each handle was created above and is released exactly once.
        unsafe {
            if !hw.is_null() {
                (a.hw_free)(hw);
            }
            (a.close)(pcm);
        }
        if rc < 0 {
            return Err(AudioError::OpenFailed(format!(
                "{name}: {}",
                err_text(&a, rc)
            )));
        }
        Ok(max.min(u32::from(MAX_CAPTURE_CHANNELS)) as u16)
    }
}

impl AudioBackend for AlsaBackend {
    fn name(&self) -> &'static str {
        "alsa"
    }

    /// "channel 1" ... "channel N": the names JUCE's ALSA device gives its inputs.
    fn input_channel_names(&self, device_id: Option<&str>) -> AudioResult<Vec<String>> {
        let n = self.query_max_input_channels(&locate(device_id)?)?;
        Ok((1..=n).map(|k| format!("channel {k}")).collect())
    }

    fn list_devices(&self) -> AudioResult<Vec<DeviceInfo>> {
        Ok(reduce(
            self.hints(false)?,
            &cards(),
            &configured_words(&configuration_files()),
        ))
    }

    fn list_inputs(&self) -> AudioResult<Vec<DeviceInfo>> {
        Ok(reduce(
            self.hints(true)?,
            &cards(),
            &configured_words(&configuration_files()),
        ))
    }

    fn capabilities(&self, device_id: Option<&str>) -> AudioResult<Capabilities> {
        self.device_capabilities(&locate(device_id)?, SND_PCM_STREAM_PLAYBACK)
    }

    fn input_capabilities(&self, device_id: &str) -> AudioResult<Capabilities> {
        self.device_capabilities(&locate(Some(device_id))?, SND_PCM_STREAM_CAPTURE)
    }

    fn open_input(
        &self,
        device_id: Option<&str>,
        config: StreamConfig,
        callback: Box<dyn InputCallback>,
    ) -> AudioResult<Box<dyn InputStream>> {
        config.validate()?;
        let a = api()?;
        let (pcm, float) = open_pcm(&a, &locate(device_id)?, SND_PCM_STREAM_CAPTURE, config)?;
        let frames = config.period_frames as usize;
        let channels = config.channels as usize;
        let source = AlsaSource {
            api: a,
            pcm,
            channels,
            frames,
            float,
            i16buf: vec![0; frames * channels],
        };
        Ok(Box::new(
            CaptureStream::new(config, Box::new(source), callback)
                .with_info(StreamInfo::fixed("alsa", device_id.unwrap_or("default"))),
        ))
    }

    fn open_output(
        &self,
        device_id: Option<&str>,
        config: StreamConfig,
        callback: Box<dyn AudioCallback>,
    ) -> AudioResult<Box<dyn OutputStream>> {
        config.validate()?;
        let a = api()?;
        let (pcm, float) = open_pcm(&a, &locate(device_id)?, SND_PCM_STREAM_PLAYBACK, config)?;
        let frames = config.period_frames as usize;
        let channels = config.channels as usize;
        let sink = AlsaSink {
            api: a,
            pcm,
            channels,
            frames,
            float,
            i16buf: vec![0; frames * channels],
            dither: DitherRng::new(0x1234_5678),
        };
        Ok(Box::new(
            PumpStream::new(config, Box::new(sink), callback, None)
                .with_info(StreamInfo::fixed("alsa", device_id.unwrap_or("default"))),
        ))
    }
}

fn _assert_send(_: Arc<()>) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(number: u32, id: &str, usb: Option<&str>) -> Card {
        Card {
            number,
            id: id.into(),
            usb: usb.map(str::to_string),
        }
    }

    fn h(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    /// The names alsa-lib 1.2 gives for a laptop codec, an HDMI card and a USB interface (written from its documentation and
    /// configuration files; no such machine was available).
    #[test]
    fn one_entry_per_physical_device_in_alsas_order() {
        let hints = h(&[
            (
                "null",
                "Discard all samples (playback) or generate zero samples (capture)",
            ),
            (
                "default",
                "Default ALSA Output (currently PipeWire Media Server)",
            ),
            ("hw:CARD=PCH,DEV=0", "HDA Intel PCH, ALC257 Analog"),
            ("plughw:CARD=PCH,DEV=0", "HDA Intel PCH, ALC257 Analog"),
            ("sysdefault:CARD=PCH", "HDA Intel PCH, ALC257 Analog"),
            ("front:CARD=PCH,DEV=0", "HDA Intel PCH, ALC257 Analog"),
            ("surround51:CARD=PCH,DEV=0", "HDA Intel PCH, ALC257 Analog"),
            ("dmix:CARD=PCH,DEV=0", "HDA Intel PCH, ALC257 Analog"),
            ("hw:CARD=PCH,DEV=3", "HDA Intel PCH, HDMI 0"),
            ("hdmi:CARD=PCH,DEV=0", "HDA Intel PCH, HDMI 0"),
            ("hw:CARD=USB,DEV=0", "Scarlett 2i2 USB, USB Audio"),
            ("usbstream:CARD=USB", "Scarlett 2i2 USB"),
            ("studio_mix", "A PCM from asound.conf"),
            ("a52", "A converter that is in no list of ours"),
        ]);
        let cards = [
            card(0, "PCH", None),
            card(1, "USB", Some("1235:8210:Y7ABC")),
        ];
        let v = reduce(hints, &cards, &["studio_mix".into(), "null".into()]);
        let got: Vec<(&str, &str, DeviceKind)> = v
            .iter()
            .map(|d| (d.id.as_str(), d.name.as_str(), d.kind))
            .collect();
        use DeviceKind::*;
        assert_eq!(
            got,
            [
                (
                    "null",
                    "Discard all samples (playback) or generate zero samples (capture)",
                    Pseudo
                ),
                (
                    "default",
                    "Default ALSA Output (currently PipeWire Media Server)",
                    DefaultAlias
                ),
                (
                    "plughw:CARD=PCH,DEV=0",
                    "HDA Intel PCH, ALC257 Analog",
                    Unknown
                ),
                ("plughw:CARD=PCH,DEV=3", "HDA Intel PCH, HDMI 0", Hdmi),
                (
                    "alsa-usb:1235:8210:Y7ABC,DEV=0",
                    "Scarlett 2i2 USB, USB Audio",
                    Usb
                ),
                ("studio_mix", "A PCM from asound.conf", Virtual),
                ("a52", "A converter that is in no list of ours", Pseudo),
            ]
        );
    }

    /// Older alsa-lib does not list `hw` names: the other names must still give each device once.
    #[test]
    fn older_lists_without_hw_names_still_give_each_device_once() {
        let v = reduce(
            h(&[
                ("sysdefault:CARD=PCH", "HDA Intel PCH, ALC257 Analog"),
                ("front:CARD=PCH,DEV=0", "HDA Intel PCH, ALC257 Analog"),
                ("hdmi:CARD=PCH,DEV=0", "HDA Intel PCH, HDMI 0"),
                ("hdmi:CARD=PCH,DEV=1", "HDA Intel PCH, HDMI 1"),
            ]),
            &[],
            &[],
        );
        let ids: Vec<&str> = v.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "plughw:CARD=PCH,DEV=0",
                "hdmi:CARD=PCH,DEV=0",
                "hdmi:CARD=PCH,DEV=1"
            ]
        );
    }

    #[test]
    fn a_pcm_name_is_traced_to_its_card() {
        let c = |s: &str| card_and_device(s);
        assert_eq!(c("hw:1,2"), Some(("1".into(), Some(2))));
        assert_eq!(c("plughw:PCH"), Some(("PCH".into(), Some(0))));
        assert_eq!(c("front:CARD=PCH,DEV=0"), Some(("PCH".into(), Some(0))));
        assert_eq!(c("hdmi:CARD=NVidia,DEV=1"), Some(("NVidia".into(), None)));
        assert_eq!(c("default"), None);
        let cards = parse_cards(
            " 0 [PCH            ]: HDA-Intel - HDA Intel PCH\n                      HDA Intel PCH at 0xa1 irq 128\n 2 [USB            ]: USB-Audio - Scarlett 2i2 USB\n",
        );
        assert_eq!(cards, [(0, "PCH".to_string()), (2, "USB".to_string())]);
        let cards = [card(0, "PCH", None), card(2, "USB", None)];
        let n = |c: &str| find_card(&cards, c).map(|c| c.number);
        assert_eq!(
            (n("USB"), n("2"), n("nope"), n("1")),
            (Some(2), Some(2), None, None)
        );
    }

    /// A made-up `/proc` and `/sys` with the layout of the kernel: `units` are (card id, port, serial number) in plugging order.
    fn system(name: &str, units: &[(&str, &str, &str)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("yamaar-usb-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("proc/asound")).unwrap();
        let mut text = String::from(" 0 [PCH            ]: HDA-Intel - HDA Intel PCH\n");
        for (i, (id, port, serial)) in units.iter().enumerate() {
            let n = i + 1;
            text += &format!(" {n} [{id:<15}]: USB-Audio - Scarlett 2i2 USB\n");
            let dev = root.join(format!("sys/devices/usb1/{port}"));
            std::fs::create_dir_all(dev.join(format!("{port}:1.0"))).unwrap();
            std::fs::write(dev.join("idVendor"), "1235\n").unwrap();
            std::fs::write(dev.join("idProduct"), "8210\n").unwrap();
            if !serial.is_empty() {
                std::fs::write(dev.join("serial"), format!("{serial}\n")).unwrap();
            }
            let c = root.join(format!("sys/class/sound/card{n}"));
            std::fs::create_dir_all(&c).unwrap();
            std::os::unix::fs::symlink(dev.join(format!("{port}:1.0")), c.join("device")).unwrap();
        }
        std::fs::write(root.join("proc/asound/cards"), text).unwrap();
        root
    }

    /// Two equal interfaces plugged in the other way round swap ALSA's card ids; the saved id still means the same unit.
    #[test]
    fn a_usb_interface_is_the_same_device_whatever_card_id_it_gets() {
        let a = system("a", &[("USB", "1-2", "AAA"), ("USB_1", "1-4", "BBB")]);
        let b = system("b", &[("USB", "1-4", "BBB"), ("USB_1", "3-1", "AAA")]);
        let (first, second) = (cards_in(&a), cards_in(&b));
        assert_eq!(first[0].usb, None);
        let id = device_id(&first, "USB", 0);
        assert_eq!(id, "alsa-usb:1235:8210:AAA,DEV=0");
        assert_eq!(
            pcm_name(&first, &id).as_deref(),
            Some("plughw:CARD=USB,DEV=0")
        );
        assert_eq!(
            pcm_name(&second, &id).as_deref(),
            Some("plughw:CARD=USB_1,DEV=0"),
            "also on another port"
        );
        // without a serial number, or with the same one on both, the port decides
        let c = system("c", &[("USB", "1-2", ""), ("USB_1", "1-4", "")]);
        let d = system("d", &[("USB", "1-4", "000"), ("USB_1", "1-2", "000")]);
        assert_eq!(
            device_id(&cards_in(&c), "USB", 0),
            "alsa-usb:1235:8210@1-2,DEV=0"
        );
        assert_eq!(
            device_id(&cards_in(&d), "USB", 0),
            "alsa-usb:1235:8210@1-4,DEV=0"
        );
        assert_eq!(pcm_name(&cards_in(&a), "alsa-usb:9999:1:X,DEV=0"), None);
        assert_eq!(pcm_name(&[], "hw:1,0").as_deref(), Some("hw:1,0"));
        for r in [a, b, c, d] {
            let _ = std::fs::remove_dir_all(r);
        }
    }

    #[test]
    fn only_what_a_configuration_file_names_is_configured() {
        let f = std::env::temp_dir().join(format!("yamaar-asoundrc-{}", std::process::id()));
        std::fs::write(
            &f,
            "# pcm.old {}\npcm.!studio_mix {\n type dmix # not this\n}\n",
        )
        .unwrap();
        let w = configured_words(&[f.clone(), "/nowhere".into()]);
        assert!(w.contains(&"studio_mix".to_string()));
        assert!(!w.contains(&"old".to_string()) && !w.contains(&"not".to_string()));
        let _ = std::fs::remove_file(f);
    }
}
