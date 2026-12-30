//! macOS back-end: AudioToolbox AudioQueue output and input (C API, linked as a system framework; no crates).
//! Float32 interleaved buffers; the queue converts to the hardware format. The callback runs on the queue's own thread.
//! Devices are discovered with CoreAudio's property calls (`mac_devices.rs` reads the answers) and chosen by their UID
//! (kAudioQueueProperty_CurrentDevice). A queue without a chosen device plays through the system default and follows it.
//! Capture (CP08bm): AudioQueueNewInput, float32 interleaved. The queue pushes buffers from
//! its own thread into a bounded `Handoff`; `CaptureStream`'s blocking `Source` reads from it. The queue keeps running while the
//! stream is paused (the stale audio is thrown away on restart). A bundled app needs NSMicrophoneUsageDescription in its
//! Info.plist, and the user must allow microphone access, otherwise macOS delivers silence.
//!
//! A queue that stops asking for audio without an error is noticed after 2 s (`watchdog.rs`) and reported as a failed stream,
//! which the application opens again.
//!
//! STATUS: WRITTEN, NEVER LINKED OR RUN (no Mac was available). It is type-checked for macOS from Linux, and on Linux via the
//! `check-foreign-backends` feature. Treat every line as unverified until it has run on a Mac.
#![allow(unsafe_code)]

use crate::capture::{CaptureStream, ReadReport, Source};
use crate::device::*;
use crate::error::{AudioError, AudioResult};
use crate::handoff::{Handoff, Popped};
use crate::mac_devices::{self as md, Hal};
use crate::watchdog::Watchdog;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::sync::Arc;
use std::time::{Duration, Instant};

type Queue = *mut c_void;
type OsStatus = i32;

#[repr(C)]
struct AudioStreamBasicDescription {
    sample_rate: f64,
    format_id: u32,
    format_flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels_per_frame: u32,
    bits_per_channel: u32,
    reserved: u32,
}

#[repr(C)]
struct AudioQueueBuffer {
    capacity: u32,
    data: *mut c_void,
    byte_size: u32,
    user_data: *mut c_void,
    packet_desc_capacity: u32,
    packet_descs: *mut c_void,
    packet_desc_count: u32,
}

type OutputCallback = extern "C" fn(*mut c_void, Queue, *mut AudioQueueBuffer);
/// (user data, queue, filled buffer, start time, packet count, packet descriptions)
type InputProc =
    extern "C" fn(*mut c_void, Queue, *mut AudioQueueBuffer, *const c_void, u32, *const c_void);

#[cfg_attr(target_os = "macos", link(name = "AudioToolbox", kind = "framework"))]
extern "C" {
    fn AudioQueueNewOutput(
        fmt: *const AudioStreamBasicDescription,
        cb: OutputCallback,
        user: *mut c_void,
        run_loop: *mut c_void,
        mode: *const c_void,
        flags: u32,
        out: *mut Queue,
    ) -> OsStatus;
    fn AudioQueueNewInput(
        fmt: *const AudioStreamBasicDescription,
        cb: InputProc,
        user: *mut c_void,
        run_loop: *mut c_void,
        mode: *const c_void,
        flags: u32,
        out: *mut Queue,
    ) -> OsStatus;
    fn AudioQueueSetProperty(q: Queue, id: u32, data: *const c_void, size: u32) -> OsStatus;
    fn AudioQueueStop(q: Queue, immediate: u8) -> OsStatus;
    fn AudioQueueAllocateBuffer(q: Queue, bytes: u32, out: *mut *mut AudioQueueBuffer) -> OsStatus;
    fn AudioQueueEnqueueBuffer(
        q: Queue,
        buf: *mut AudioQueueBuffer,
        num_descs: u32,
        descs: *const c_void,
    ) -> OsStatus;
    fn AudioQueueStart(q: Queue, start_time: *const c_void) -> OsStatus;
    fn AudioQueuePause(q: Queue) -> OsStatus;
    fn AudioQueueDispose(q: Queue, immediate: u8) -> OsStatus;
}

type CfString = *const c_void;

#[repr(C)]
struct PropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

#[cfg_attr(target_os = "macos", link(name = "CoreAudio", kind = "framework"))]
extern "C" {
    fn AudioObjectGetPropertyDataSize(
        object: u32,
        address: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
    ) -> OsStatus;
    fn AudioObjectGetPropertyData(
        object: u32,
        address: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> OsStatus;
}

#[cfg_attr(target_os = "macos", link(name = "CoreFoundation", kind = "framework"))]
extern "C" {
    fn CFStringCreateWithBytes(
        alloc: *const c_void,
        bytes: *const u8,
        len: isize,
        encoding: u32,
        external: u8,
    ) -> CfString;
    fn CFStringGetLength(s: CfString) -> isize;
    fn CFStringGetCString(s: CfString, buf: *mut u8, size: isize, encoding: u32) -> u8;
    fn CFRelease(p: *const c_void);
}
const CF_UTF8: u32 = 0x0800_0100;
const CURRENT_DEVICE: u32 = md::code(b"aqcd");

/// CoreAudio itself.
struct System;

impl Hal for System {
    fn data(&self, object: u32, selector: u32, scope: u32) -> Option<Vec<u8>> {
        let a = PropertyAddress {
            selector,
            scope,
            element: 0,
        };
        let mut size = 0u32;
        // SAFETY: valid address and out-pointer; an object without the property answers with an error.
        let r =
            unsafe { AudioObjectGetPropertyDataSize(object, &a, 0, std::ptr::null(), &mut size) };
        if r != 0 || size == 0 || size > 1 << 20 {
            return None;
        }
        // u64 elements: the answer can hold doubles and pointers
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        // SAFETY: `buf` has room for `size` bytes; the call writes at most that many and stores the real number.
        let r = unsafe {
            AudioObjectGetPropertyData(
                object,
                &a,
                0,
                std::ptr::null(),
                &mut size,
                buf.as_mut_ptr() as *mut c_void,
            )
        };
        if r != 0 {
            return None;
        }
        let mut b: Vec<u8> = buf.iter().flat_map(|w| w.to_ne_bytes()).collect();
        b.truncate(size as usize);
        Some(b)
    }

    fn text(&self, object: u32, selector: u32) -> Option<String> {
        let a = PropertyAddress {
            selector,
            scope: md::GLOBAL,
            element: 0,
        };
        let mut s: CfString = std::ptr::null();
        let mut size = std::mem::size_of::<CfString>() as u32;
        // SAFETY: the property is a CFStringRef, which the caller owns afterwards; the string is copied out and released.
        unsafe {
            let r = AudioObjectGetPropertyData(
                object,
                &a,
                0,
                std::ptr::null(),
                &mut size,
                &mut s as *mut CfString as *mut c_void,
            );
            if r != 0 || s.is_null() {
                return None;
            }
            let mut buf = vec![0u8; CFStringGetLength(s).max(0) as usize * 4 + 1];
            let ok = CFStringGetCString(s, buf.as_mut_ptr(), buf.len() as isize, CF_UTF8);
            CFRelease(s);
            if ok == 0 {
                return None;
            }
            let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            buf.truncate(end);
            String::from_utf8(buf).ok()
        }
    }
}

/// Makes the queue use the device `id` (our id, with the UID in it). On an error the queue is disposed by the caller.
fn select_device(q: Queue, id: &str) -> AudioResult<()> {
    let gone = || AudioError::DeviceNotFound(id.to_string());
    if md::find(&System, id).is_none() {
        return Err(gone());
    }
    let uid = id.strip_prefix(md::PREFIX).unwrap_or(id);
    // SAFETY: a CFString made from valid UTF-8, passed by address as the property wants it, and released afterwards.
    let r = unsafe {
        let s = CFStringCreateWithBytes(
            std::ptr::null(),
            uid.as_ptr(),
            uid.len() as isize,
            CF_UTF8,
            0,
        );
        if s.is_null() {
            return Err(gone());
        }
        let r = AudioQueueSetProperty(
            q,
            CURRENT_DEVICE,
            &s as *const CfString as *const c_void,
            std::mem::size_of::<CfString>() as u32,
        );
        CFRelease(s);
        r
    };
    if r != 0 {
        return Err(AudioError::OpenFailed(format!(
            "the device could not be selected (status {r})"
        )));
    }
    Ok(())
}

/// The device id to select; `None` for the system default (also under the id earlier versions saved).
fn chosen(id: Option<&str>) -> Option<&str> {
    id.filter(|i| *i != "default")
}

const K_AUDIO_FORMAT_LINEAR_PCM: u32 = 0x6C70_636D; // 'lpcm'
const K_FLAG_IS_FLOAT: u32 = 1;
const K_FLAG_IS_PACKED: u32 = 8;
const NBUF: usize = 3;
const DRIVER: &str = "coreaudio";
/// Periods of captured audio the hand-off can hold before it starts dropping input.
const INPUT_QUEUE_PERIODS: usize = 8;

pub struct CoreAudioBackend;

impl CoreAudioBackend {
    pub fn new() -> CoreAudioBackend {
        CoreAudioBackend
    }
}

impl Default for CoreAudioBackend {
    fn default() -> Self {
        Self::new()
    }
}

fn no_answer() -> AudioError {
    AudioError::BackendUnavailable("CoreAudio did not list its devices".into())
}

/// State handed to the queue callback. Lives in a Box that outlives the queue.
struct Ctx {
    cb: Box<dyn AudioCallback>,
    channels: usize,
    poisoned: AtomicBool,
    callbacks: AtomicU64,
}

fn fill(ctx: &mut Ctx, buf: *mut AudioQueueBuffer) {
    // SAFETY: `buf` is a live buffer allocated by AudioQueueAllocateBuffer; `data` holds `capacity` bytes of f32.
    unsafe {
        let b = &mut *buf;
        let n = b.capacity as usize / 4;
        let samples = std::slice::from_raw_parts_mut(b.data as *mut f32, n);
        if ctx.poisoned.load(Relaxed)
            || catch_unwind(AssertUnwindSafe(|| ctx.cb.process(samples, ctx.channels))).is_err()
        {
            ctx.poisoned.store(true, Relaxed);
            samples.fill(0.0);
        }
        b.byte_size = b.capacity;
    }
    ctx.callbacks.fetch_add(1, Relaxed);
}

extern "C" fn on_buffer(user: *mut c_void, q: Queue, buf: *mut AudioQueueBuffer) {
    // SAFETY: `user` is the Ctx pointer given to AudioQueueNewOutput; it is valid until AudioQueueDispose returns.
    let ctx = unsafe { &mut *(user as *mut Ctx) };
    fill(ctx, buf);
    // SAFETY: re-enqueue the buffer we just filled.
    unsafe { AudioQueueEnqueueBuffer(q, buf, 0, std::ptr::null()) };
}

struct CaStream {
    cfg: StreamConfig,
    q: Queue,
    ctx: Box<Ctx>,
    bufs: Vec<*mut AudioQueueBuffer>,
    primed: bool,
    err: Option<AudioError>,
    /// The chosen device; `None` = the system default, which the queue follows without saying which one it is.
    device: Option<String>,
    started: bool,
    watchdog: Watchdog,
}

// SAFETY: the queue handle and buffers are only touched from control calls (start/stop/drop) and the queue's own thread via the callback.
unsafe impl Send for CaStream {}

impl OutputStream for CaStream {
    fn start(&mut self) -> AudioResult<()> {
        if !self.primed {
            for &b in &self.bufs {
                fill(&mut self.ctx, b);
                // SAFETY: valid queue and buffer.
                let r = unsafe { AudioQueueEnqueueBuffer(self.q, b, 0, std::ptr::null()) };
                if r != 0 {
                    return Err(AudioError::StreamFailed(format!(
                        "AudioQueueEnqueueBuffer status {r}"
                    )));
                }
            }
            self.primed = true;
        }
        // SAFETY: valid queue.
        let r = unsafe { AudioQueueStart(self.q, std::ptr::null()) };
        if r != 0 {
            let e = AudioError::StreamFailed(format!("AudioQueueStart status {r}"));
            self.err = Some(e.clone());
            return Err(e);
        }
        self.started = true;
        self.watchdog.reset();
        Ok(())
    }
    fn stop(&mut self) -> AudioResult<()> {
        self.started = false;
        self.watchdog.reset();
        // SAFETY: valid queue; pause keeps the buffers queued so start() resumes.
        let r = unsafe { AudioQueuePause(self.q) };
        if r != 0 {
            return Err(AudioError::StreamFailed(format!(
                "AudioQueuePause status {r}"
            )));
        }
        Ok(())
    }
    fn config(&self) -> StreamConfig {
        self.cfg
    }
    fn latency_frames(&self) -> u32 {
        // Not queried from the device: nominal queued audio.
        self.cfg.period_frames * NBUF as u32
    }
    fn latency_source(&self) -> LatencySource {
        LatencySource::Estimated
    }
    fn device_id(&self) -> Option<String> {
        self.device.clone()
    }
    fn driver(&self) -> &'static str {
        DRIVER
    }
    fn xruns(&self) -> u64 {
        0
    }
    fn take_error(&mut self) -> Option<AudioError> {
        if self.ctx.poisoned.load(Relaxed) && self.err.is_none() {
            self.err = Some(AudioError::CallbackPanicked);
        }
        // a queue can stop asking for audio without an error (its device was reset or taken away): nothing else would tell
        if self.started
            && self
                .watchdog
                .stalled(self.ctx.callbacks.load(Relaxed), Instant::now())
        {
            self.started = false;
            self.err.get_or_insert_with(|| {
                AudioError::StreamFailed("the output device stopped asking for audio".into())
            });
        }
        self.err.take()
    }
}

impl Drop for CaStream {
    fn drop(&mut self) {
        // SAFETY: immediate dispose stops callbacks before the Ctx box is freed (field drop order: q is disposed here first).
        unsafe { AudioQueueDispose(self.q, 1) };
    }
}

impl AudioBackend for CoreAudioBackend {
    fn name(&self) -> &'static str {
        "coreaudio-audioqueue"
    }
    fn naming(&self) -> crate::labels::Naming {
        crate::labels::Naming::Mac
    }
    fn list_devices(&self) -> AudioResult<Vec<DeviceInfo>> {
        md::list(&System, Direction::Output).ok_or_else(no_answer)
    }
    fn list_inputs(&self) -> AudioResult<Vec<DeviceInfo>> {
        md::list(&System, Direction::Input).ok_or_else(no_answer)
    }
    fn capabilities(&self, id: Option<&str>) -> AudioResult<Capabilities> {
        let o = match chosen(id) {
            Some(i) => md::find(&System, i),
            None => md::default_device(&System, Direction::Output),
        };
        o.map(|o| md::capabilities(&System, o))
            .ok_or_else(|| AudioError::DeviceNotFound(id.unwrap_or("default output").into()))
    }
    fn canonical_id(&self, d: Direction, id: &str) -> Option<Canonical> {
        if id != "default" {
            return None;
        }
        match d {
            Direction::Output => Some(Canonical::Default),
            Direction::Input => md::list(&System, d)?
                .into_iter()
                .find(|x| x.is_default)
                .map(|x| Canonical::Device(x.id)),
        }
    }
    fn input_channel_names(&self, id: Option<&str>) -> AudioResult<Vec<String>> {
        let o = match chosen(id) {
            Some(i) => md::find(&System, i),
            None => md::default_device(&System, Direction::Input),
        }
        .ok_or_else(|| AudioError::DeviceNotFound(id.unwrap_or("default input").into()))?;
        let n = md::channels(&System, o, Direction::Input).clamp(1, MAX_CAPTURE_CHANNELS.into());
        Ok((1..=n).map(|k| format!("channel {k}")).collect())
    }
    fn open_input(
        &self,
        device_id: Option<&str>,
        config: StreamConfig,
        callback: Box<dyn InputCallback>,
    ) -> AudioResult<Box<dyn InputStream>> {
        config.validate()?;
        let source = self.open_audio_queue_input(chosen(device_id), config)?;
        let info = match chosen(device_id) {
            Some(id) => StreamInfo::fixed(DRIVER, id),
            None => StreamInfo {
                driver: DRIVER,
                ..Default::default()
            },
        };
        Ok(Box::new(
            CaptureStream::new(config, Box::new(source), callback).with_info(info),
        ))
    }
    fn open_output(
        &self,
        device_id: Option<&str>,
        config: StreamConfig,
        callback: Box<dyn AudioCallback>,
    ) -> AudioResult<Box<dyn OutputStream>> {
        config.validate()?;
        let ch = config.channels as u32;
        let asbd = AudioStreamBasicDescription {
            sample_rate: config.sample_rate as f64,
            format_id: K_AUDIO_FORMAT_LINEAR_PCM,
            format_flags: K_FLAG_IS_FLOAT | K_FLAG_IS_PACKED,
            bytes_per_packet: 4 * ch,
            frames_per_packet: 1,
            bytes_per_frame: 4 * ch,
            channels_per_frame: ch,
            bits_per_channel: 32,
            reserved: 0,
        };
        let mut ctx = Box::new(Ctx {
            cb: callback,
            channels: config.channels as usize,
            poisoned: AtomicBool::new(false),
            callbacks: AtomicU64::new(0),
        });
        let mut q: Queue = std::ptr::null_mut();
        // SAFETY: valid ASBD; `ctx` is heap-allocated and outlives the queue (disposed in CaStream::drop before the box is freed).
        let r = unsafe {
            AudioQueueNewOutput(
                &asbd,
                on_buffer,
                &mut *ctx as *mut Ctx as *mut c_void,
                std::ptr::null_mut(),
                std::ptr::null(),
                0,
                &mut q,
            )
        };
        if r != 0 {
            return Err(AudioError::OpenFailed(format!(
                "AudioQueueNewOutput status {r} (format not accepted or no output device)"
            )));
        }
        if let Some(Err(e)) = chosen(device_id).map(|d| select_device(q, d)) {
            // SAFETY: dispose what was created; no buffer is queued yet.
            unsafe { AudioQueueDispose(q, 1) };
            return Err(e);
        }
        let bytes = config.period_frames * ch * 4;
        let mut bufs = Vec::with_capacity(NBUF);
        for _ in 0..NBUF {
            let mut b: *mut AudioQueueBuffer = std::ptr::null_mut();
            // SAFETY: valid queue and out-pointer.
            let r = unsafe { AudioQueueAllocateBuffer(q, bytes, &mut b) };
            if r != 0 || b.is_null() {
                // SAFETY: dispose what was created.
                unsafe { AudioQueueDispose(q, 1) };
                return Err(AudioError::OpenFailed(format!(
                    "AudioQueueAllocateBuffer status {r}"
                )));
            }
            bufs.push(b);
        }
        Ok(Box::new(CaStream {
            cfg: config,
            q,
            ctx,
            bufs,
            primed: false,
            err: None,
            device: chosen(device_id).map(str::to_string),
            started: false,
            watchdog: Watchdog::new(Duration::from_secs_f64(
                f64::from(config.period_frames) * NBUF as f64 / f64::from(config.sample_rate),
            )),
        }))
    }
}

/// State handed to the input callback. Lives in a Box that outlives the queue.
struct InCtx {
    handoff: Arc<Handoff>,
}

extern "C" fn on_input(
    user: *mut c_void,
    q: Queue,
    buf: *mut AudioQueueBuffer,
    _start: *const c_void,
    _packets: u32,
    _descs: *const c_void,
) {
    // SAFETY: `user` is the InCtx pointer given to AudioQueueNewInput; it is valid until AudioQueueDispose returns.
    let ctx = unsafe { &*(user as *const InCtx) };
    // SAFETY: `buf` is a live buffer allocated by AudioQueueAllocateBuffer; `data` holds `byte_size` bytes of f32.
    unsafe {
        let b = &*buf;
        let n = (b.byte_size as usize / 4).min(b.capacity as usize / 4);
        ctx.handoff
            .push(std::slice::from_raw_parts(b.data as *const f32, n));
        // Hand the buffer back to the queue to be filled again.
        AudioQueueEnqueueBuffer(q, buf, 0, std::ptr::null());
    }
}

struct CaInputSource {
    q: Queue,
    _ctx: Box<InCtx>,
    handoff: Arc<Handoff>,
    bufs: Vec<*mut AudioQueueBuffer>,
    channels: usize,
    frames: usize,
    started: bool,
}

// SAFETY: the queue handle and buffers are only touched from the capture thread (prepare/read) and the queue's own thread via the callback.
unsafe impl Send for CaInputSource {}

impl Source for CaInputSource {
    fn prepare(&mut self) -> AudioResult<()> {
        // Anything captured while the stream was paused is stale.
        self.handoff.clear();
        if self.started {
            return Ok(());
        }
        for &b in &self.bufs {
            // SAFETY: valid queue and buffer.
            let r = unsafe { AudioQueueEnqueueBuffer(self.q, b, 0, std::ptr::null()) };
            if r != 0 {
                return Err(AudioError::StreamFailed(format!(
                    "AudioQueueEnqueueBuffer status {r}"
                )));
            }
        }
        // SAFETY: valid queue with buffers enqueued.
        let r = unsafe { AudioQueueStart(self.q, std::ptr::null()) };
        if r != 0 {
            return Err(AudioError::StreamFailed(format!(
                "AudioQueueStart status {r}"
            )));
        }
        self.started = true;
        Ok(())
    }

    fn read_period(&mut self, interleaved: &mut [f32]) -> AudioResult<ReadReport> {
        match self
            .handoff
            .pop_exact(interleaved, Duration::from_millis(2000))
        {
            Popped::TimedOut => Err(AudioError::StreamFailed(
                "the audio device stopped delivering input (is microphone access allowed?)".into(),
            )),
            Popped::Filled { dropped } => Ok(ReadReport {
                xruns: (dropped > 0) as u32,
                latency_frames: (self.handoff.len() / self.channels.max(1) + self.frames) as u32,
                measured: false,
            }),
        }
    }
}

impl Drop for CaInputSource {
    fn drop(&mut self) {
        // SAFETY: immediate stop + dispose end the callbacks before `_ctx` is freed (Drop::drop runs before the fields drop).
        unsafe {
            AudioQueueStop(self.q, 1);
            AudioQueueDispose(self.q, 1);
        }
    }
}

impl CoreAudioBackend {
    fn open_audio_queue_input(
        &self,
        device: Option<&str>,
        config: StreamConfig,
    ) -> AudioResult<CaInputSource> {
        let ch = config.channels as u32;
        let asbd = AudioStreamBasicDescription {
            sample_rate: config.sample_rate as f64,
            format_id: K_AUDIO_FORMAT_LINEAR_PCM,
            format_flags: K_FLAG_IS_FLOAT | K_FLAG_IS_PACKED,
            bytes_per_packet: 4 * ch,
            frames_per_packet: 1,
            bytes_per_frame: 4 * ch,
            channels_per_frame: ch,
            bits_per_channel: 32,
            reserved: 0,
        };
        let frames = config.period_frames as usize;
        let channels = config.channels as usize;
        let handoff = Arc::new(Handoff::new(frames * channels * INPUT_QUEUE_PERIODS));
        let mut ctx = Box::new(InCtx {
            handoff: handoff.clone(),
        });
        let mut q: Queue = std::ptr::null_mut();
        // SAFETY: valid ASBD; `ctx` is heap-allocated and outlives the queue (disposed in CaInputSource::drop before the box is freed).
        let r = unsafe {
            AudioQueueNewInput(
                &asbd,
                on_input,
                &mut *ctx as *mut InCtx as *mut c_void,
                std::ptr::null_mut(),
                std::ptr::null(),
                0,
                &mut q,
            )
        };
        if r != 0 {
            return Err(AudioError::OpenFailed(format!(
                "AudioQueueNewInput status {r} (format not accepted, no input device or microphone access denied)"
            )));
        }
        if let Some(Err(e)) = device.map(|d| select_device(q, d)) {
            // SAFETY: dispose what was created; no buffer is queued yet.
            unsafe { AudioQueueDispose(q, 1) };
            return Err(e);
        }
        let bytes = config.period_frames * ch * 4;
        let mut bufs = Vec::with_capacity(NBUF);
        for _ in 0..NBUF {
            let mut b: *mut AudioQueueBuffer = std::ptr::null_mut();
            // SAFETY: valid queue and out-pointer.
            let r = unsafe { AudioQueueAllocateBuffer(q, bytes, &mut b) };
            if r != 0 || b.is_null() {
                // SAFETY: dispose what was created.
                unsafe { AudioQueueDispose(q, 1) };
                return Err(AudioError::OpenFailed(format!(
                    "AudioQueueAllocateBuffer status {r}"
                )));
            }
            bufs.push(b);
        }
        Ok(CaInputSource {
            q,
            _ctx: ctx,
            handoff,
            bufs,
            channels,
            frames,
            started: false,
        })
    }
}
