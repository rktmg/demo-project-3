//! Windows: streams through WASAPI in shared mode, event driven, 32-bit float. They run on the same `PumpStream` /
//! `CaptureStream` threads as every other blocking device; this file is only the `Sink` and the `Source`.
//!
//! * Windows converts the sample rate and the channels itself (`AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM`).
//! * WASAPI does not move a stream when the default device changes, and it ends every stream of a device that is reset (sleep
//!   and wake, another format chosen in the system's settings). [`Relay`] deals with both: the control thread opens the device
//!   again, or the new default, and the audio thread takes it between two periods. The engine only waits; it is not stopped.
//! * A stream on a chosen device only ever goes back to that device. When it is not there any more, the stream fails.
//! * No exclusive mode, no ASIO.
//!
//! STATUS: run UNDER WINE ONLY, never on Windows.
//! Unsafe is confined to calls through COM tables with the documented slots and signatures.
#![allow(unsafe_code)]

use crate::capture::{ReadReport, Source};
use crate::device::*;
use crate::error::{AudioError, AudioResult};
use crate::mmdevice::{endpoint, CoTaskMemFree, Com, ComThread, Guid, Hresult, Ptr};
use crate::pump::{Sink, WriteReport};
use crate::relay::Relay;
use crate::win_devices::ENDPOINT;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::Arc;
use std::time::{Duration, Instant};

const IID_CLIENT: Guid = Guid(
    0x1CB9_AD4C,
    0xDBFA,
    0x4C32,
    [0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2],
);
const IID_RENDER: Guid = Guid(
    0xF294_ACFC,
    0x3146,
    0x4483,
    [0xA7, 0xBF, 0xAD, 0xDC, 0xA7, 0xC2, 0x60, 0xE2],
);
const IID_CAPTURE: Guid = Guid(
    0xC8AD_BD64,
    0xE71E,
    0x48A0,
    [0xA4, 0xDE, 0x18, 0x5C, 0x39, 0x5C, 0xD3, 0x17],
);
/// KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
const FLOAT: Guid = Guid(3, 0, 0x10, [0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71]);

/// EVENTCALLBACK | AUTOCONVERTPCM | SRC_DEFAULT_QUALITY
const FLAGS: u32 = 0x0004_0000 | 0x8000_0000 | 0x0800_0000;
const INVALIDATED: Hresult = 0x8889_0004_u32 as i32;
const RESOURCES_INVALIDATED: Hresult = 0x8889_0026_u32 as i32;
const NO_SERVICE: Hresult = 0x8889_0010_u32 as i32;
/// Our own: the device takes nothing although it reports no error.
const STALLED: Hresult = -1;
const E_ABORT: Hresult = 0x8000_4004_u32 as i32;
const IN_USE: Hresult = 0x8889_000A_u32 as i32;
const ACCESS_DENIED: Hresult = 0x8007_0005_u32 as i32;
const DISCONTINUITY: u32 = 1;
const SILENT: u32 = 2;
/// A device that takes or gives nothing for this long has failed.
const STUCK: Duration = Duration::from_secs(5);

/// `WAVEFORMATEXTENSIBLE`
#[repr(C, packed)]
struct Format {
    tag: u16,
    channels: u16,
    rate: u32,
    bytes_per_second: u32,
    block: u16,
    bits: u16,
    extra: u16,
    valid_bits: u16,
    mask: u32,
    sub: Guid,
}

fn format(cfg: StreamConfig) -> Format {
    let block = cfg.channels * 4;
    Format {
        tag: 0xFFFE,
        channels: cfg.channels,
        rate: cfg.sample_rate,
        bytes_per_second: cfg.sample_rate * u32::from(block),
        block,
        bits: 32,
        extra: 22,
        valid_bits: 32,
        // front centre, or front left and right; more channels carry no positions
        mask: match cfg.channels {
            1 => 4,
            2 => 3,
            _ => 0,
        },
        sub: FLOAT,
    }
}

#[cfg_attr(target_os = "windows", link(name = "kernel32"))]
extern "system" {
    fn CreateEventW(attrs: Ptr, manual: i32, initial: i32, name: *const u16) -> Ptr;
    fn WaitForSingleObject(h: Ptr, ms: u32) -> u32;
    fn CloseHandle(h: Ptr) -> i32;
}

struct Event(Ptr);

impl Event {
    fn wait(&self) {
        // SAFETY: a live event handle.
        unsafe { WaitForSingleObject(self.0, 50) };
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: closed once.
        unsafe { CloseHandle(self.0) };
    }
}

fn failed(what: &str, r: Hresult) -> AudioError {
    match r {
        INVALIDATED => AudioError::DeviceNotFound(format!("{what}: the device is not connected")),
        IN_USE => AudioError::OpenFailed(format!("{what}: another program uses the device alone")),
        ACCESS_DENIED => AudioError::OpenFailed(format!(
            "{what}: Windows does not allow it (for a microphone: Settings > Privacy > Microphone)"
        )),
        r => AudioError::OpenFailed(format!("{what} (error {:#010x})", r as u32)),
    }
}

/// `IMMDevice::Activate` of an audio client.
fn activate(dev: &Com) -> AudioResult<Com> {
    type Activate = unsafe extern "system" fn(Ptr, *const Guid, u32, Ptr, *mut Ptr) -> Hresult;
    let mut r = 0;
    Com::made(|p| {
        // SAFETY: documented call, no activation parameters.
        r = unsafe { dev.method::<Activate>(3)(dev.0, &IID_CLIENT, 23, std::ptr::null_mut(), p) };
        r
    })
    .ok_or_else(|| failed("the device did not open", r))
}

type Simple = unsafe extern "system" fn(Ptr) -> Hresult;
type Get32 = unsafe extern "system" fn(Ptr, *mut u32) -> Hresult;

/// An initialised, stopped stream on one endpoint. Field order: the service is released before the client.
struct Client {
    service: Com,
    client: Com,
    event: Event,
    /// Frames the endpoint buffer holds.
    size: u32,
    latency: u32,
    endpoint: String,
}

// SAFETY: these objects may be used from any thread (they are made for a separate audio thread); one thread uses them at a time.
unsafe impl Send for Client {}

impl Client {
    fn open(d: Direction, id: Option<&str>, cfg: StreamConfig) -> AudioResult<Client> {
        let (dev, endpoint) = endpoint(d, id).ok_or_else(|| {
            AudioError::DeviceNotFound(id.unwrap_or("there is no default device").to_string())
        })?;
        let client = activate(&dev)?;
        let f = format(cfg);
        // three periods, at least 20 ms, in units of 100 ns
        let frames = u64::from(cfg.period_frames * 3).max(u64::from(cfg.sample_rate / 50));
        let duration = (frames * 10_000_000 / u64::from(cfg.sample_rate)) as i64;
        type Initialize = unsafe extern "system" fn(
            Ptr,
            u32,
            u32,
            i64,
            i64,
            *const Format,
            *const Guid,
        ) -> Hresult;
        // SAFETY: shared mode (0) with a valid format; no session.
        let r = unsafe {
            client.method::<Initialize>(3)(client.0, 0, FLAGS, duration, 0, &f, std::ptr::null())
        };
        if r < 0 {
            return Err(failed("the format was not accepted", r));
        }
        // SAFETY: an automatic event without a name.
        let event = Event(unsafe { CreateEventW(std::ptr::null_mut(), 0, 0, std::ptr::null()) });
        if event.0.is_null() {
            return Err(AudioError::OpenFailed("CreateEventW failed".into()));
        }
        let (mut size, mut late) = (0u32, 0i64);
        let iid = match d {
            Direction::Output => &IID_RENDER,
            Direction::Input => &IID_CAPTURE,
        };
        type SetEvent = unsafe extern "system" fn(Ptr, Ptr) -> Hresult;
        type Latency = unsafe extern "system" fn(Ptr, *mut i64) -> Hresult;
        type Service = unsafe extern "system" fn(Ptr, *const Guid, *mut Ptr) -> Hresult;
        // SAFETY: SetEventHandle, GetBufferSize, GetStreamLatency of an initialised client, with valid out-pointers.
        let r = unsafe {
            client.method::<Latency>(5)(client.0, &mut late);
            client.method::<SetEvent>(13)(client.0, event.0)
                .min(client.method::<Get32>(4)(client.0, &mut size))
        };
        if r < 0 || size == 0 {
            return Err(failed("the device gave no buffer", r));
        }
        // SAFETY: GetService of an initialised client.
        let service = Com::made(|p| unsafe { client.method::<Service>(14)(client.0, iid, p) })
            .ok_or_else(|| AudioError::OpenFailed("the device gave no audio service".into()))?;
        Ok(Client {
            service,
            client,
            event,
            size,
            latency: (late.max(0) as u64 * u64::from(cfg.sample_rate) / 10_000_000) as u32,
            endpoint,
        })
    }

    fn call(&self, slot: usize) -> Hresult {
        // SAFETY: Start (10), Stop (11) and Reset (12) take no arguments.
        unsafe { self.client.method::<Simple>(slot)(self.client.0) }
    }

    fn start(&self) -> AudioResult<()> {
        match self.call(10) {
            r if r < 0 => Err(lost(r)),
            _ => Ok(()),
        }
    }

    fn rewind(&self) {
        self.call(11);
        self.call(12);
    }

    /// Frames waiting in the endpoint buffer.
    fn padding(&self) -> Result<u32, Hresult> {
        let mut n = 0;
        // SAFETY: GetCurrentPadding.
        let r = unsafe { self.client.method::<Get32>(6)(self.client.0, &mut n) };
        if r < 0 {
            Err(r)
        } else {
            Ok(n)
        }
    }
}

fn lost(r: Hresult) -> AudioError {
    AudioError::StreamFailed(match r {
        INVALIDATED => "the device was disconnected".into(),
        STALLED => "the audio device stopped consuming audio".into(),
        r => format!("the device failed (error {:#010x})", r as u32),
    })
}

/// Failures after which the same device can usually be opened again.
fn is_reset(r: Hresult) -> bool {
    matches!(
        r,
        INVALIDATED | RESOURCES_INVALIDATED | NO_SERVICE | STALLED
    )
}

/// An open output as the control thread knows it.
pub(crate) struct Kept {
    relay: Arc<Relay<Client>>,
    /// The chosen endpoint; `None` = whatever is the default.
    chosen: Option<String>,
    cfg: StreamConfig,
}

impl Kept {
    /// False when the stream was closed.
    pub(crate) fn is_open(&self) -> bool {
        Arc::strong_count(&self.relay) > 1
    }

    pub(crate) fn is_broken(&self) -> bool {
        self.relay.is_broken()
    }

    /// Control thread: `present` are the endpoints there are, `default` the default one.
    pub(crate) fn tend(&self, now: Instant, present: &[&str], default: Option<&str>) {
        let target = match &self.chosen {
            Some(id) => present.iter().copied().find(|p| p == id),
            None => default,
        };
        self.relay.tend(now, target, |id| {
            Client::open(Direction::Output, Some(id), self.cfg).ok()
        });
    }
}

pub(crate) struct WasapiSink {
    client: Client,
    relay: Arc<Relay<Client>>,
    cancel: Arc<AtomicBool>,
    channels: usize,
    started: bool,
    com: Option<ComThread>,
    /// Test support: the next write fails with this code, as if Windows had said so.
    #[cfg(test)]
    fault: Arc<std::sync::atomic::AtomicI32>,
}

/// Opens an output (`None` = the default one), with what the control thread needs to look after it.
pub(crate) fn open_sink(
    id: Option<&str>,
    cfg: StreamConfig,
) -> AudioResult<(WasapiSink, Kept, StreamInfo)> {
    let client = Client::open(Direction::Output, id, cfg)?;
    let cancel = Arc::new(AtomicBool::new(false));
    let relay = Arc::new(Relay::new(&client.endpoint, cancel.clone()));
    // not the stream's owner: the relay must go with the stream
    let place = Arc::downgrade(&relay);
    let info = StreamInfo {
        driver: "wasapi",
        device: Some(Arc::new(move || {
            Some(format!("{ENDPOINT}{}", place.upgrade()?.active()))
        })),
        cancel: cancel.clone(),
    };
    let kept = Kept {
        relay: relay.clone(),
        chosen: id.map(str::to_string),
        cfg,
    };
    let sink = WasapiSink {
        client,
        relay,
        cancel,
        channels: usize::from(cfg.channels),
        started: false,
        com: None,
        #[cfg(test)]
        fault: Arc::default(),
    };
    Ok((sink, kept, info))
}

impl WasapiSink {
    /// Writes as much of `x` as fits now; the number of frames written.
    fn put(&mut self, x: &[f32], padding: u32) -> Result<usize, Hresult> {
        let n = ((self.client.size - padding.min(self.client.size)) as usize)
            .min(x.len() / self.channels);
        if n == 0 {
            return Ok(0);
        }
        type GetBuffer = unsafe extern "system" fn(Ptr, u32, *mut *mut u8) -> Hresult;
        type Release = unsafe extern "system" fn(Ptr, u32, u32) -> Hresult;
        let s = &self.client.service;
        let mut p: *mut u8 = std::ptr::null_mut();
        // SAFETY: `n` frames fit (asked with GetCurrentPadding); the buffer holds n * channels floats until it is released.
        unsafe {
            let r = s.method::<GetBuffer>(3)(s.0, n as u32, &mut p);
            if r < 0 {
                return Err(r);
            }
            std::ptr::copy_nonoverlapping(x.as_ptr(), p as *mut f32, n * self.channels);
            let r = s.method::<Release>(4)(s.0, n as u32, 0);
            if r < 0 {
                return Err(r);
            }
        }
        Ok(n)
    }

    fn write(&mut self, x: &[f32]) -> Result<WriteReport, Hresult> {
        let mut done = 0;
        let mut rep = WriteReport::default();
        let mut progress = Instant::now();
        #[cfg(test)]
        match self.fault.swap(0, AcqRel) {
            0 => {}
            r => return Err(r),
        }
        loop {
            let padding = self.client.padding()?;
            if self.started && padding == 0 && done == 0 {
                rep.xruns = 1;
            }
            let n = self.put(&x[done * self.channels..], padding)?;
            if n > 0 {
                progress = Instant::now();
            }
            done += n;
            if done * self.channels >= x.len() {
                rep.latency_frames = padding + n as u32 + self.client.latency;
                rep.measured = true;
                return Ok(rep);
            }
            if !self.started {
                // the buffer is full: now it can play
                let r = self.client.call(10);
                if r < 0 {
                    return Err(r);
                }
                self.started = true;
            }
            if progress.elapsed() > STUCK {
                return Err(STALLED);
            }
            if self.cancel.load(Acquire) {
                return Err(E_ABORT);
            }
            self.client.event.wait();
        }
    }
}

impl Sink for WasapiSink {
    fn prepare(&mut self) -> AudioResult<()> {
        if self.com.is_none() {
            self.com = Some(ComThread::enter());
        }
        self.client.rewind();
        self.started = false;
        Ok(())
    }

    fn write_period(&mut self, x: &[f32]) -> AudioResult<WriteReport> {
        let retire = |c: &Client| {
            c.call(11);
        };
        if self.relay.take(&mut self.client, retire) {
            self.started = false;
        }
        let mut tries = 0;
        loop {
            match self.write(x) {
                Ok(r) => return Ok(r),
                Err(r) => {
                    tries += 1;
                    if tries > 3 || !is_reset(r) || !self.relay.await_next(&mut self.client, retire)
                    {
                        return Err(lost(r));
                    }
                    self.started = false;
                }
            }
        }
    }
}

impl Drop for WasapiSink {
    fn drop(&mut self) {
        self.client.call(11);
    }
}

pub(crate) struct WasapiSource {
    client: Client,
    channels: usize,
    /// Captured samples that did not fit into the last period (allocated once, for a whole endpoint buffer).
    rest: Vec<f32>,
    fresh: bool,
    cancel: Arc<AtomicBool>,
    com: Option<ComThread>,
}

/// Opens an input. It is never moved: when its device goes or is reset, the stream fails and the application decides.
pub(crate) fn open_source(
    id: Option<&str>,
    cfg: StreamConfig,
) -> AudioResult<(WasapiSource, StreamInfo)> {
    let client = Client::open(Direction::Input, id, cfg)?;
    let channels = usize::from(cfg.channels);
    let info = StreamInfo::fixed("wasapi", &format!("{ENDPOINT}{}", client.endpoint));
    let source = WasapiSource {
        rest: Vec::with_capacity(client.size as usize * channels),
        client,
        channels,
        fresh: true,
        cancel: info.cancel.clone(),
        com: None,
    };
    Ok((source, info))
}

impl WasapiSource {
    /// Reads one packet into `out`, the surplus into `rest`: (samples written, input was lost); `None` = nothing there yet.
    fn take(&mut self, out: &mut [f32]) -> Result<Option<(usize, bool)>, Hresult> {
        type GetBuffer = unsafe extern "system" fn(
            Ptr,
            *mut *mut u8,
            *mut u32,
            *mut u32,
            *mut u64,
            *mut u64,
        ) -> Hresult;
        type Release = unsafe extern "system" fn(Ptr, u32) -> Hresult;
        let s = &self.client.service;
        let (mut p, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
        // SAFETY: documented call; the two positions are optional.
        let r = unsafe {
            s.method::<GetBuffer>(3)(
                s.0,
                &mut p,
                &mut frames,
                &mut flags,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if r < 0 {
            return Err(r);
        }
        if frames == 0 {
            return Ok(None);
        }
        let n = frames as usize * self.channels;
        let now = n.min(out.len());
        // never more than was reserved, so that this does not allocate
        let later = (n - now).min(self.rest.capacity() - self.rest.len());
        if flags & SILENT != 0 || p.is_null() {
            out[..now].fill(0.0);
            self.rest.resize(self.rest.len() + later, 0.0);
        } else {
            // SAFETY: the packet holds `frames` frames of float32 until it is released.
            let x = unsafe { std::slice::from_raw_parts(p as *const f32, n) };
            out[..now].copy_from_slice(&x[..now]);
            self.rest.extend_from_slice(&x[now..now + later]);
        }
        // SAFETY: gives back exactly the packet that was got.
        let r = unsafe { s.method::<Release>(4)(s.0, frames) };
        if r < 0 {
            return Err(r);
        }
        Ok(Some((now, flags & DISCONTINUITY != 0)))
    }
}

impl Source for WasapiSource {
    fn prepare(&mut self) -> AudioResult<()> {
        if self.com.is_none() {
            self.com = Some(ComThread::enter());
        }
        self.client.rewind();
        self.rest.clear();
        self.fresh = true;
        self.client.start()
    }

    fn read_period(&mut self, out: &mut [f32]) -> AudioResult<ReadReport> {
        let have = self.rest.len().min(out.len());
        out[..have].copy_from_slice(&self.rest[..have]);
        self.rest.drain(..have);
        let mut done = have;
        let mut rep = ReadReport::default();
        let mut progress = Instant::now();
        while done < out.len() {
            match self.take(&mut out[done..]).map_err(lost)? {
                Some((n, gap)) => {
                    done += n;
                    progress = Instant::now();
                    // the first packet after a start always says so
                    rep.xruns += u32::from(gap && !self.fresh);
                    self.fresh = false;
                }
                None if progress.elapsed() > STUCK => {
                    return Err(AudioError::StreamFailed(
                        "the audio device stopped delivering input".into(),
                    ))
                }
                None if self.cancel.load(Acquire) => return Err(lost(E_ABORT)),
                None => self.client.event.wait(),
            }
        }
        let waiting = self.client.padding().unwrap_or(0) as usize + self.rest.len() / self.channels;
        rep.latency_frames = (waiting + out.len() / self.channels) as u32 + self.client.latency;
        rep.measured = true;
        Ok(rep)
    }
}

impl Drop for WasapiSource {
    fn drop(&mut self) {
        self.client.call(11);
    }
}

/// Channels the device itself has (its shared-mode mix format).
pub(crate) fn mix_channels(d: Direction, id: Option<&str>) -> Option<u16> {
    let (dev, _) = endpoint(d, id)?;
    let c = activate(&dev).ok()?;
    let mut p: *mut u16 = std::ptr::null_mut();
    type Mix = unsafe extern "system" fn(Ptr, *mut *mut u16) -> Hresult;
    // SAFETY: GetMixFormat gives a WAVEFORMATEX (the second 16-bit word is the channel count) that is ours to free.
    unsafe {
        if c.method::<Mix>(8)(c.0, &mut p) < 0 || p.is_null() {
            return None;
        }
        let n = *p.add(1);
        CoTaskMemFree(p as Ptr);
        Some(n)
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use crate::mmdevice::endpoints;
    use crate::pump::PumpStream;
    use std::sync::atomic::AtomicU64;

    #[test]
    fn the_format_has_the_size_windows_expects() {
        assert_eq!(std::mem::size_of::<Format>(), 40);
    }

    struct Count(Arc<AtomicU64>);
    impl AudioCallback for Count {
        fn process(&mut self, out: &mut [f32], _: usize) {
            out.fill(0.1);
            self.0.fetch_add(1, Relaxed);
        }
    }

    struct Rig {
        s: PumpStream,
        kept: Kept,
        n: Arc<AtomicU64>,
        fault: Arc<std::sync::atomic::AtomicI32>,
    }

    fn rig(id: Option<&str>) -> Rig {
        let cfg = StreamConfig::default();
        let (sink, kept, info) = open_sink(id, cfg).unwrap();
        let fault = sink.fault.clone();
        let n = Arc::new(AtomicU64::new(0));
        let mut s =
            PumpStream::new(cfg, Box::new(sink), Box::new(Count(n.clone())), None).with_info(info);
        s.start().unwrap();
        Rig { s, kept, n, fault }
    }

    impl Rig {
        /// The application's frames: looks after the stream until the engine was asked `more` times.
        fn run(&mut self, more: u64, present: &[&str], default: Option<&str>) {
            let goal = self.n.load(Relaxed) + more;
            let end = Instant::now() + Duration::from_secs(12);
            while self.n.load(Relaxed) < goal {
                assert!(Instant::now() < end, "the stream stopped");
                self.kept.tend(Instant::now(), present, default);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(self.s.take_error().is_none());
        }
        fn on(&self) -> String {
            self.s.device_id().unwrap()
        }
    }

    /// Two outputs, the default one first.
    fn two() -> Option<(String, String)> {
        let all = endpoints(Direction::Output).unwrap_or_default();
        let from = all.iter().find(|e| e.is_default)?.id.clone();
        let to = all.iter().find(|e| !e.is_default)?.id.clone();
        Some((from, to))
    }

    /// The default changes while a stream plays: it goes on, on the other device, without an error. (Changing the setting itself
    /// needs a person; what follows is what the application does with the answer.)
    #[test]
    fn a_stream_on_the_default_device_moves_without_stopping() {
        let Some((from, to)) = two() else {
            println!("skipped: needs two outputs, one of them the default");
            return;
        };
        let mut r = rig(None);
        let all = [from.as_str(), to.as_str()];
        assert_eq!(r.on(), format!("{ENDPOINT}{from}"));
        for id in [&to, &from, &to] {
            r.run(20, &all, Some(id));
            assert_eq!(r.on(), format!("{ENDPOINT}{id}"));
        }
        // a new default that does not open: the stream stays, and says so
        r.run(20, &all, Some("nothing"));
        assert_eq!(r.on(), format!("{ENDPOINT}{to}"));
    }

    /// Sleep and wake, or another format in the system's settings: Windows ends the stream of a device that is still there.
    /// (The failure is injected; Wine cannot be made to do it.)
    #[test]
    fn a_reset_device_is_opened_again_and_the_engine_goes_on() {
        let Some((from, to)) = two() else {
            println!("skipped: needs two outputs, one of them the default");
            return;
        };
        let all = [from.as_str(), to.as_str()];
        for (chosen, on) in [(None, &from), (Some(to.as_str()), &to)] {
            let mut r = rig(chosen);
            r.run(10, &all, Some(&from));
            for code in [INVALIDATED, RESOURCES_INVALIDATED, NO_SERVICE, STALLED] {
                let before = r.n.load(Relaxed);
                r.fault.store(code, Release);
                r.run(30, &all, Some(&from));
                assert_eq!(r.fault.load(Acquire), 0, "it did fail");
                assert!(r.n.load(Relaxed) > before);
                assert_eq!(r.on(), format!("{ENDPOINT}{on}"), "back on the same device");
            }
        }
    }

    /// A chosen device that is really gone: an error, never the default device in its place.
    #[test]
    fn a_chosen_device_that_is_gone_is_an_error() {
        let Some((from, to)) = two() else {
            println!("skipped: needs two outputs, one of them the default");
            return;
        };
        let mut r = rig(Some(&to));
        r.run(10, &[&from, &to], Some(&from));
        r.fault.store(INVALIDATED, Release);
        let end = Instant::now() + Duration::from_secs(6);
        let e = loop {
            assert!(Instant::now() < end, "no error");
            r.kept.tend(Instant::now(), &[&from], Some(&from));
            if let Some(e) = r.s.take_error() {
                break e;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(e.to_string().contains("disconnected"), "{e}");
        // and closing one that waits does not take long
        let mut r = rig(Some(&to));
        r.run(10, &[&from, &to], Some(&from));
        r.fault.store(INVALIDATED, Release);
        std::thread::sleep(Duration::from_millis(200));
        let t = Instant::now();
        drop(r);
        assert!(
            t.elapsed() < Duration::from_millis(500),
            "{:?}",
            t.elapsed()
        );
    }
}
