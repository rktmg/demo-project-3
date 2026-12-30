//! Windows, the older way: winmm `waveOut` for playback and `waveIn` for capture (available on every Windows version, plain C API).
//! Devices are discovered and identified through the MMDevice API (`mmdevice.rs`): full names, a stable endpoint id, the
//! adapter. `DRV_QUERYFUNCTIONINSTANCEID` tells which winmm number an endpoint has at the moment it is opened. Where that API
//! does not answer, the winmm list itself is used (names cut to 31 characters, ids that are numbers).
//! Four 16-bit PCM buffers are queued; an event signals completed buffers. Audio is float → 16-bit with TPDF dither.
//! Limits: latency is ~ 4 periods (use period 256–512 for ~20–40 ms);
//! Used where WASAPI does not open a device (`windows.rs`). No exclusive mode, no ASIO (excluded by licence policy).
//! Capture (CP08bm): four 16-bit buffers are kept queued on `waveIn`; `read_period` waits for the next one in order.
//! Channel names are "channel N" (winmm has no per-channel names).
//!
//! STATUS: built for Windows and run UNDER WINE ONLY (`tests/windows_devices.rs`), never on Windows. It is also type-checked on
//! Linux via the `check-foreign-backends` feature. Treat it as unverified until it has run on Windows.
#![allow(unsafe_code)]

use crate::capture::{pcm16_to_f32, CaptureStream, ReadReport, Source};
use crate::device::*;
use crate::error::{AudioError, AudioResult};
use crate::mmdevice;
use crate::pump::{PumpStream, Sink, WriteReport};
use crate::win_devices::{describe, BACKEND, ENDPOINT};
use std::ffi::c_void;
use yamaar_media::{quantize, DitherRng, SampleFormat};

type Hwo = *mut c_void;
type Hwi = *mut c_void;

#[repr(C, packed)]
struct WaveFormatEx {
    format_tag: u16,
    channels: u16,
    samples_per_sec: u32,
    avg_bytes_per_sec: u32,
    block_align: u16,
    bits_per_sample: u16,
    cb_size: u16,
}

#[repr(C)]
struct WaveHdr {
    data: *mut u8,
    buffer_length: u32,
    bytes_recorded: u32,
    user: usize,
    flags: u32,
    loops: u32,
    next: *mut WaveHdr,
    reserved: usize,
}

#[repr(C)]
struct WaveOutCapsW {
    mid: u16,
    pid: u16,
    driver_version: u32,
    name: [u16; 32],
    formats: u32,
    channels: u16,
    reserved1: u16,
    support: u32,
}

#[repr(C)]
struct WaveInCapsW {
    mid: u16,
    pid: u16,
    driver_version: u32,
    name: [u16; 32],
    formats: u32,
    channels: u16,
    reserved1: u16,
}

#[cfg_attr(target_os = "windows", link(name = "winmm"))]
extern "system" {
    fn waveOutGetNumDevs() -> u32;
    fn waveOutGetDevCapsW(id: usize, caps: *mut WaveOutCapsW, size: u32) -> u32;
    fn waveOutOpen(
        h: *mut Hwo,
        id: u32,
        fmt: *const WaveFormatEx,
        callback: usize,
        instance: usize,
        flags: u32,
    ) -> u32;
    fn waveOutMessage(id: usize, msg: u32, a: usize, b: usize) -> u32;
    fn waveInMessage(id: usize, msg: u32, a: usize, b: usize) -> u32;
    fn waveOutPrepareHeader(h: Hwo, hdr: *mut WaveHdr, size: u32) -> u32;
    fn waveOutUnprepareHeader(h: Hwo, hdr: *mut WaveHdr, size: u32) -> u32;
    fn waveOutWrite(h: Hwo, hdr: *mut WaveHdr, size: u32) -> u32;
    fn waveOutReset(h: Hwo) -> u32;
    fn waveOutClose(h: Hwo) -> u32;
    fn waveInGetNumDevs() -> u32;
    fn waveInGetDevCapsW(id: usize, caps: *mut WaveInCapsW, size: u32) -> u32;
    fn waveInOpen(
        h: *mut Hwi,
        id: u32,
        fmt: *const WaveFormatEx,
        callback: usize,
        instance: usize,
        flags: u32,
    ) -> u32;
    fn waveInPrepareHeader(h: Hwi, hdr: *mut WaveHdr, size: u32) -> u32;
    fn waveInUnprepareHeader(h: Hwi, hdr: *mut WaveHdr, size: u32) -> u32;
    fn waveInAddBuffer(h: Hwi, hdr: *mut WaveHdr, size: u32) -> u32;
    fn waveInStart(h: Hwi) -> u32;
    fn waveInReset(h: Hwi) -> u32;
    fn waveInClose(h: Hwi) -> u32;
}

#[cfg_attr(target_os = "windows", link(name = "kernel32"))]
extern "system" {
    fn CreateEventW(
        attrs: *mut c_void,
        manual_reset: i32,
        initial: i32,
        name: *const u16,
    ) -> *mut c_void;
    fn WaitForSingleObject(h: *mut c_void, ms: u32) -> u32;
    fn CloseHandle(h: *mut c_void) -> i32;
}

const WAVE_MAPPER: u32 = 0xFFFF_FFFF;
const WAVE_FORMAT_PCM: u16 = 1;
const CALLBACK_EVENT: u32 = 0x0005_0000;
const WHDR_DONE: u32 = 0x1;
const WHDR_INQUEUE: u32 = 0x10;
const MMSYSERR_BADDEVICEID: u32 = 2;
const MMSYSERR_ALLOCATED: u32 = 4;
const WAVERR_BADFORMAT: u32 = 32;
const NBUF: usize = 4;
const WAVE_FORMAT_QUERY: u32 = 1;
const DRV_QUERYFUNCTIONINSTANCEID: u32 = 0x811;
const DRV_QUERYFUNCTIONINSTANCEIDSIZE: u32 = 0x812;
/// Output id of the wave mapper, as earlier versions saved it.
const DEFAULT_OUTPUT_ID: &str = "winmm:default";
const RATES: [u32; 9] = [
    8000, 22050, 32000, 44100, 48000, 88200, 96000, 176400, 192000,
];
const BUFFERS: [u32; 7] = [64, 128, 256, 512, 1024, 2048, 4096];
/// Input id of the Windows wave mapper ("whatever the user chose as the recording device").
const DEFAULT_INPUT_ID: &str = "winmm:in:default";

pub struct WinmmBackend;

impl WinmmBackend {
    pub fn new() -> WinmmBackend {
        WinmmBackend
    }
}

impl Default for WinmmBackend {
    fn default() -> Self {
        Self::new()
    }
}

/// The wave mapper does not say which device it uses.
fn info(id: Option<&str>) -> StreamInfo {
    match id.filter(|i| !matches!(*i, DEFAULT_OUTPUT_ID | DEFAULT_INPUT_ID)) {
        Some(id) => StreamInfo::fixed("winmm", id),
        None => StreamInfo {
            driver: "winmm",
            ..Default::default()
        },
    }
}

/// The endpoint id of winmm device `n`.
fn instance_id(d: Direction, n: u32) -> Option<String> {
    // SAFETY: documented messages for a device number; both functions have the same signature.
    let ask = |m: u32, a: usize, b: usize| unsafe {
        match d {
            Direction::Output => waveOutMessage(n as usize, m, a, b),
            Direction::Input => waveInMessage(n as usize, m, a, b),
        }
    };
    let mut bytes = 0u32;
    if ask(
        DRV_QUERYFUNCTIONINSTANCEIDSIZE,
        &mut bytes as *mut u32 as usize,
        0,
    ) != 0
        || !(2..=4096).contains(&bytes)
    {
        return None;
    }
    let mut buf = vec![0u16; bytes as usize / 2 + 1];
    if ask(
        DRV_QUERYFUNCTIONINSTANCEID,
        buf.as_mut_ptr() as usize,
        bytes as usize,
    ) != 0
    {
        return None;
    }
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end])).filter(|s| !s.is_empty())
}

fn count(d: Direction) -> u32 {
    // SAFETY: simple queries.
    unsafe {
        match d {
            Direction::Output => waveOutGetNumDevs(),
            Direction::Input => waveInGetNumDevs(),
        }
    }
}

fn number_prefix(d: Direction) -> &'static str {
    match d {
        Direction::Output => "winmm:",
        Direction::Input => "winmm:in:",
    }
}

/// The number the device `id` has now; the wave mapper for the default.
fn device_number(d: Direction, id: Option<&str>) -> AudioResult<u32> {
    let Some(id) = id.filter(|i| !matches!(*i, DEFAULT_OUTPUT_ID | DEFAULT_INPUT_ID)) else {
        return Ok(WAVE_MAPPER);
    };
    let n = match id.strip_prefix(ENDPOINT) {
        Some(ep) => (0..count(d)).find(|n| instance_id(d, *n).as_deref() == Some(ep)),
        None => id
            .strip_prefix(number_prefix(d))
            .and_then(|n| n.parse().ok()),
    };
    n.ok_or_else(|| AudioError::DeviceNotFound(id.to_string()))
}

/// The active endpoints, or winmm's own list when the endpoint service does not answer.
fn devices(d: Direction) -> Vec<DeviceInfo> {
    if let Some(e) = mmdevice::endpoints(d) {
        return e.iter().map(describe).collect();
    }
    (0..count(d))
        .filter_map(|n| {
            let name = match d {
                Direction::Output => output_caps(n)?.name,
                Direction::Input => input_caps(n)?.name,
            };
            let len = name.iter().position(|c| *c == 0).unwrap_or(32);
            Some(DeviceInfo {
                id: format!("{}{n}", number_prefix(d)),
                name: String::from_utf16_lossy(&name[..len]),
                backend: BACKEND,
                // the wave mapper prefers the first device
                is_default: n == 0,
                ..Default::default()
            })
        })
        .collect()
}

fn pcm16(rate: u32, channels: u16) -> WaveFormatEx {
    WaveFormatEx {
        format_tag: WAVE_FORMAT_PCM,
        channels,
        samples_per_sec: rate,
        avg_bytes_per_sec: rate * u32::from(channels) * 2,
        block_align: channels * 2,
        bits_per_sample: 16,
        cb_size: 0,
    }
}

/// Asks the device which of the usual rates it opens with (nothing is opened by the question).
fn ask_rates(d: Direction, id: Option<&str>) -> AudioResult<Capabilities> {
    let n = device_number(d, id)?;
    if n == WAVE_MAPPER && count(d) == 0 {
        return Err(AudioError::DeviceNotFound("no audio device".into()));
    }
    let channels = match (d, n) {
        (Direction::Input, n) if n != WAVE_MAPPER => {
            input_caps(n).map_or(2, |c| c.channels.clamp(1, 2))
        }
        _ => 2,
    };
    let accepts = |rate: &u32| {
        let f = pcm16(*rate, channels);
        // SAFETY: a query with a valid format and no handle, event or callback.
        let r = unsafe {
            match d {
                Direction::Output => {
                    waveOutOpen(std::ptr::null_mut(), n, &f, 0, 0, WAVE_FORMAT_QUERY)
                }
                Direction::Input => {
                    waveInOpen(std::ptr::null_mut(), n, &f, 0, 0, WAVE_FORMAT_QUERY)
                }
            }
        };
        r == 0
    };
    Ok(Capabilities {
        sample_rates: RATES.iter().copied().filter(accepts).collect(),
        buffer_sizes: BUFFERS.to_vec(),
    })
}

fn output_caps(id: u32) -> Option<WaveOutCapsW> {
    let mut caps = WaveOutCapsW {
        mid: 0,
        pid: 0,
        driver_version: 0,
        name: [0; 32],
        formats: 0,
        channels: 0,
        reserved1: 0,
        support: 0,
    };
    // SAFETY: valid out-struct of the declared size.
    let r = unsafe {
        waveOutGetDevCapsW(
            id as usize,
            &mut caps,
            std::mem::size_of::<WaveOutCapsW>() as u32,
        )
    };
    (r == 0).then_some(caps)
}

struct WinmmSink {
    h: Hwo,
    event: *mut c_void,
    // Boxed on purpose: the driver keeps pointers to these headers, so their addresses must never move.
    #[allow(clippy::vec_box)]
    hdrs: Vec<Box<WaveHdr>>,
    _bufs: Vec<Box<[i16]>>,
    channels: usize,
    frames: usize,
    dither: DitherRng,
    started: bool,
}

// SAFETY: the handles are used only from the single pump thread after construction.
unsafe impl Send for WinmmSink {}

impl WinmmSink {
    fn queued(&self) -> usize {
        // SAFETY: reading a flag word that the driver updates; volatile read of a valid, aligned u32.
        self.hdrs
            .iter()
            .filter(|h| unsafe { std::ptr::read_volatile(&h.flags) } & WHDR_INQUEUE != 0)
            .count()
    }
}

impl Sink for WinmmSink {
    fn prepare(&mut self) -> AudioResult<()> {
        // SAFETY: valid open handle; returns all queued buffers to us.
        unsafe { waveOutReset(self.h) };
        self.started = false;
        Ok(())
    }

    fn write_period(&mut self, interleaved: &[f32]) -> AudioResult<WriteReport> {
        let mut waited = 0;
        let idx = loop {
            let free = self
                .hdrs
                .iter()
                .position(|h| (unsafe { std::ptr::read_volatile(&h.flags) }) & WHDR_INQUEUE == 0);
            if let Some(i) = free {
                break i;
            }
            // SAFETY: valid event handle.
            unsafe { WaitForSingleObject(self.event, 50) };
            waited += 1;
            if waited > 200 {
                return Err(AudioError::StreamFailed(
                    "the audio device stopped consuming buffers".into(),
                ));
            }
        };
        let queued_before = self.queued();
        let hdr = &mut self.hdrs[idx];
        // SAFETY: `data` points to this header's own buffer of `frames*channels` i16, not in the queue.
        let dst = unsafe {
            std::slice::from_raw_parts_mut(hdr.data as *mut i16, self.frames * self.channels)
        };
        for (o, i) in dst.iter_mut().zip(interleaved) {
            *o = quantize(*i, SampleFormat::Pcm16, Some(&mut self.dither)) as i16;
        }
        hdr.buffer_length = (self.frames * self.channels * 2) as u32;
        // SAFETY: header was prepared with waveOutPrepareHeader and is not queued.
        let r = unsafe {
            waveOutWrite(
                self.h,
                &mut **hdr as *mut WaveHdr,
                std::mem::size_of::<WaveHdr>() as u32,
            )
        };
        if r != 0 {
            return Err(AudioError::StreamFailed(format!(
                "waveOutWrite failed (MMRESULT {r})"
            )));
        }
        let xrun = self.started && queued_before == 0;
        self.started = true;
        Ok(WriteReport {
            xruns: xrun as u32,
            latency_frames: ((queued_before + 1) * self.frames) as u32,
            measured: false,
        })
    }
}

impl Drop for WinmmSink {
    fn drop(&mut self) {
        // SAFETY: handles are valid and released exactly once, in the documented order (reset, unprepare, close).
        unsafe {
            waveOutReset(self.h);
            for h in self.hdrs.iter_mut() {
                waveOutUnprepareHeader(
                    self.h,
                    &mut **h as *mut WaveHdr,
                    std::mem::size_of::<WaveHdr>() as u32,
                );
            }
            waveOutClose(self.h);
            CloseHandle(self.event);
        }
    }
}

impl AudioBackend for WinmmBackend {
    fn name(&self) -> &'static str {
        "winmm"
    }

    fn naming(&self) -> crate::labels::Naming {
        crate::labels::Naming::Windows
    }

    fn list_devices(&self) -> AudioResult<Vec<DeviceInfo>> {
        Ok(devices(Direction::Output))
    }

    fn list_inputs(&self) -> AudioResult<Vec<DeviceInfo>> {
        Ok(devices(Direction::Input))
    }

    fn capabilities(&self, id: Option<&str>) -> AudioResult<Capabilities> {
        ask_rates(Direction::Output, id)
    }

    fn input_capabilities(&self, id: &str) -> AudioResult<Capabilities> {
        ask_rates(Direction::Input, Some(id))
    }

    /// Earlier versions saved winmm numbers: such an id means the device that has the number now, as it did then.
    fn canonical_id(&self, d: Direction, id: &str) -> Option<Canonical> {
        match (d, id) {
            (Direction::Output, DEFAULT_OUTPUT_ID) => return Some(Canonical::Default),
            (Direction::Input, DEFAULT_INPUT_ID) => {
                return devices(d)
                    .into_iter()
                    .find(|x| x.is_default)
                    .map(|x| Canonical::Device(x.id))
            }
            _ => {}
        }
        let n: u32 = id.strip_prefix(number_prefix(d))?.parse().ok()?;
        // counting also makes winmm find its devices, which asking for one of them alone does not
        if n >= count(d) {
            return None;
        }
        instance_id(d, n).map(|e| Canonical::Device(format!("{ENDPOINT}{e}")))
    }

    fn input_channel_names(&self, device_id: Option<&str>) -> AudioResult<Vec<String>> {
        let n = match device_number(Direction::Input, device_id)? {
            // The wave mapper has no capabilities of its own: offer a stereo pair.
            WAVE_MAPPER => 2,
            id => input_caps(id)
                .ok_or_else(|| AudioError::DeviceNotFound(device_id.unwrap_or("").to_string()))?
                .channels
                .clamp(1, MAX_CAPTURE_CHANNELS),
        };
        Ok((1..=n).map(|k| format!("channel {k}")).collect())
    }

    fn open_input(
        &self,
        device_id: Option<&str>,
        config: StreamConfig,
        callback: Box<dyn InputCallback>,
    ) -> AudioResult<Box<dyn InputStream>> {
        config.validate()?;
        let source = self.open_wave_in(device_id, config)?;
        Ok(Box::new(
            CaptureStream::new(config, Box::new(source), callback).with_info(info(device_id)),
        ))
    }

    fn open_output(
        &self,
        device_id: Option<&str>,
        config: StreamConfig,
        callback: Box<dyn AudioCallback>,
    ) -> AudioResult<Box<dyn OutputStream>> {
        config.validate()?;
        let id = device_number(Direction::Output, device_id)?;
        let channels = config.channels as usize;
        let fmt = pcm16(config.sample_rate, config.channels);
        // SAFETY: event creation with default security, auto-reset, initially non-signalled.
        let event = unsafe { CreateEventW(std::ptr::null_mut(), 0, 0, std::ptr::null()) };
        if event.is_null() {
            return Err(AudioError::OpenFailed("CreateEventW failed".into()));
        }
        let mut h: Hwo = std::ptr::null_mut();
        // SAFETY: valid out-pointer and format; CALLBACK_EVENT makes the driver signal `event` when a buffer completes.
        let r = unsafe { waveOutOpen(&mut h, id, &fmt, event as usize, 0, CALLBACK_EVENT) };
        if r != 0 {
            // SAFETY: event created above.
            unsafe { CloseHandle(event) };
            return Err(match r {
                MMSYSERR_BADDEVICEID => {
                    AudioError::DeviceNotFound(device_id.unwrap_or("default").to_string())
                }
                MMSYSERR_ALLOCATED => AudioError::OpenFailed("device is in use".into()),
                WAVERR_BADFORMAT => AudioError::InvalidConfig(format!(
                    "{} Hz / {} channels / 16-bit not supported by the device",
                    config.sample_rate, config.channels
                )),
                other => AudioError::OpenFailed(format!("waveOutOpen failed (MMRESULT {other})")),
            });
        }
        let frames = config.period_frames as usize;
        let mut bufs: Vec<Box<[i16]>> = (0..NBUF)
            .map(|_| vec![0i16; frames * channels].into_boxed_slice())
            .collect();
        let mut hdrs: Vec<Box<WaveHdr>> = Vec::with_capacity(NBUF);
        for b in bufs.iter_mut() {
            let mut hdr = Box::new(WaveHdr {
                data: b.as_mut_ptr() as *mut u8,
                buffer_length: (frames * channels * 2) as u32,
                bytes_recorded: 0,
                user: 0,
                flags: 0,
                loops: 0,
                next: std::ptr::null_mut(),
                reserved: 0,
            });
            // SAFETY: valid handle and header; buffer outlives the header (both owned by the sink).
            let pr = unsafe {
                waveOutPrepareHeader(
                    h,
                    &mut *hdr as *mut WaveHdr,
                    std::mem::size_of::<WaveHdr>() as u32,
                )
            };
            if pr != 0 {
                // SAFETY: cleanup of what was created above.
                unsafe {
                    waveOutClose(h);
                    CloseHandle(event);
                }
                return Err(AudioError::OpenFailed(format!(
                    "waveOutPrepareHeader failed (MMRESULT {pr})"
                )));
            }
            hdrs.push(hdr);
        }
        let sink = WinmmSink {
            h,
            event,
            hdrs,
            _bufs: bufs,
            channels,
            frames,
            dither: DitherRng::new(0x2468_ACE1),
            started: false,
        };
        Ok(Box::new(
            PumpStream::new(config, Box::new(sink), callback, None).with_info(info(device_id)),
        ))
    }
}

fn input_caps(id: u32) -> Option<WaveInCapsW> {
    let mut caps = WaveInCapsW {
        mid: 0,
        pid: 0,
        driver_version: 0,
        name: [0; 32],
        formats: 0,
        channels: 0,
        reserved1: 0,
    };
    // SAFETY: valid out-struct of the declared size.
    let r = unsafe {
        waveInGetDevCapsW(
            id as usize,
            &mut caps,
            std::mem::size_of::<WaveInCapsW>() as u32,
        )
    };
    (r == 0).then_some(caps)
}

/// A waveIn device that keeps `NBUF` buffers queued and hands them over one period at a time.
struct WaveInSource {
    h: Hwi,
    event: *mut c_void,
    // Boxed on purpose: the driver keeps pointers to these headers, so their addresses must never move.
    #[allow(clippy::vec_box)]
    hdrs: Vec<Box<WaveHdr>>,
    _bufs: Vec<Box<[i16]>>,
    channels: usize,
    frames: usize,
    /// The header the driver fills next (buffers complete in the order they were added).
    next: usize,
}

// SAFETY: the handles are used only from the single capture thread after construction.
unsafe impl Send for WaveInSource {}

impl WaveInSource {
    fn is_done(&self, i: usize) -> bool {
        // SAFETY: reading a flag word that the driver updates; volatile read of a valid, aligned u32.
        (unsafe { std::ptr::read_volatile(&self.hdrs[i].flags) }) & WHDR_DONE != 0
    }

    fn add(&mut self, i: usize) -> AudioResult<()> {
        let hdr = &mut self.hdrs[i];
        hdr.bytes_recorded = 0;
        hdr.buffer_length = (self.frames * self.channels * 2) as u32;
        // SAFETY: header was prepared with waveInPrepareHeader and is not queued (just returned by the driver).
        let r = unsafe {
            waveInAddBuffer(
                self.h,
                &mut **hdr as *mut WaveHdr,
                std::mem::size_of::<WaveHdr>() as u32,
            )
        };
        if r != 0 {
            return Err(AudioError::StreamFailed(format!(
                "waveInAddBuffer failed (MMRESULT {r})"
            )));
        }
        Ok(())
    }
}

impl Source for WaveInSource {
    fn prepare(&mut self) -> AudioResult<()> {
        // SAFETY: valid open handle; stops recording and returns every queued buffer to us.
        unsafe { waveInReset(self.h) };
        for i in 0..self.hdrs.len() {
            self.add(i)?;
        }
        self.next = 0;
        // SAFETY: valid open handle with buffers queued.
        let r = unsafe { waveInStart(self.h) };
        if r != 0 {
            return Err(AudioError::StreamFailed(format!(
                "waveInStart failed (MMRESULT {r})"
            )));
        }
        Ok(())
    }

    fn read_period(&mut self, interleaved: &mut [f32]) -> AudioResult<ReadReport> {
        let mut waited = 0;
        while !self.is_done(self.next) {
            // SAFETY: valid event handle.
            unsafe { WaitForSingleObject(self.event, 50) };
            waited += 1;
            if waited > 200 {
                return Err(AudioError::StreamFailed(
                    "the audio device stopped delivering input".into(),
                ));
            }
        }
        let done = (0..self.hdrs.len()).filter(|&i| self.is_done(i)).count();
        let i = self.next;
        let samples = (self.hdrs[i].bytes_recorded as usize / 2).min(self.frames * self.channels);
        // SAFETY: `data` points to this header's own buffer of `frames*channels` i16; the driver is finished with it (DONE).
        let src = unsafe { std::slice::from_raw_parts(self.hdrs[i].data as *const i16, samples) };
        pcm16_to_f32(src, interleaved);
        let total = interleaved.len();
        interleaved[samples.min(total)..].fill(0.0);
        self.add(i)?;
        self.next = (i + 1) % self.hdrs.len();
        Ok(ReadReport {
            // Every buffer full means the device had to drop input while we were busy.
            xruns: (done == self.hdrs.len()) as u32,
            latency_frames: (done * self.frames + self.frames) as u32,
            measured: false,
        })
    }
}

impl Drop for WaveInSource {
    fn drop(&mut self) {
        // SAFETY: handles are valid and released exactly once, in the documented order (reset, unprepare, close).
        unsafe {
            waveInReset(self.h);
            for h in self.hdrs.iter_mut() {
                waveInUnprepareHeader(
                    self.h,
                    &mut **h as *mut WaveHdr,
                    std::mem::size_of::<WaveHdr>() as u32,
                );
            }
            waveInClose(self.h);
            CloseHandle(self.event);
        }
    }
}

impl WinmmBackend {
    fn open_wave_in(
        &self,
        device_id: Option<&str>,
        config: StreamConfig,
    ) -> AudioResult<WaveInSource> {
        let id = device_number(Direction::Input, device_id)?;
        let channels = config.channels as usize;
        let fmt = pcm16(config.sample_rate, config.channels);
        // SAFETY: event creation with default security, auto-reset, initially non-signalled.
        let event = unsafe { CreateEventW(std::ptr::null_mut(), 0, 0, std::ptr::null()) };
        if event.is_null() {
            return Err(AudioError::OpenFailed("CreateEventW failed".into()));
        }
        let mut h: Hwi = std::ptr::null_mut();
        // SAFETY: valid out-pointer and format; CALLBACK_EVENT makes the driver signal `event` when a buffer completes.
        let r = unsafe { waveInOpen(&mut h, id, &fmt, event as usize, 0, CALLBACK_EVENT) };
        if r != 0 {
            // SAFETY: event created above.
            unsafe { CloseHandle(event) };
            return Err(match r {
                MMSYSERR_BADDEVICEID => {
                    AudioError::DeviceNotFound(device_id.unwrap_or("default").to_string())
                }
                MMSYSERR_ALLOCATED => AudioError::OpenFailed("device is in use".into()),
                WAVERR_BADFORMAT => AudioError::InvalidConfig(format!(
                    "{} Hz / {} channels / 16-bit not supported by the input device",
                    config.sample_rate, config.channels
                )),
                other => AudioError::OpenFailed(format!("waveInOpen failed (MMRESULT {other})")),
            });
        }
        let frames = config.period_frames as usize;
        let mut bufs: Vec<Box<[i16]>> = (0..NBUF)
            .map(|_| vec![0i16; frames * channels].into_boxed_slice())
            .collect();
        let mut source = WaveInSource {
            h,
            event,
            hdrs: Vec::with_capacity(NBUF),
            _bufs: Vec::new(),
            channels,
            frames,
            next: 0,
        };
        for b in bufs.iter_mut() {
            let mut hdr = Box::new(WaveHdr {
                data: b.as_mut_ptr() as *mut u8,
                buffer_length: (frames * channels * 2) as u32,
                bytes_recorded: 0,
                user: 0,
                flags: 0,
                loops: 0,
                next: std::ptr::null_mut(),
                reserved: 0,
            });
            // SAFETY: valid handle and header; the buffer outlives the header (both owned by the source).
            let pr = unsafe {
                waveInPrepareHeader(
                    h,
                    &mut *hdr as *mut WaveHdr,
                    std::mem::size_of::<WaveHdr>() as u32,
                )
            };
            if pr != 0 {
                // `source` owns the handles; dropping it unprepares the headers made so far and closes the device.
                return Err(AudioError::OpenFailed(format!(
                    "waveInPrepareHeader failed (MMRESULT {pr})"
                )));
            }
            source.hdrs.push(hdr);
        }
        source._bufs = bufs;
        Ok(source)
    }
}
