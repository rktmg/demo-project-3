//! A capture stream driven by a dedicated thread that reads one period of audio from a blocking [`Source`] (ALSA
//! `snd_pcm_readi`, test sources) and hands it to the [`InputCallback`]. The period buffer is allocated once, before the
//! thread starts; the loop does not allocate. A panic in the callback is caught: the error is recorded and the stream
//! stops calling the callback. Mirror of `pump.rs` for the input direction.

use crate::device::{InputCallback, InputStream, LatencySource, StreamConfig, StreamInfo};
use crate::error::{AudioError, AudioResult};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// What a capture device must provide. Called only from the capture thread.
pub trait Source: Send + 'static {
    /// Called when the stream (re)starts, e.g. to re-prepare a device that over-ran while stopped.
    fn prepare(&mut self) -> AudioResult<()>;
    /// Fill one period (interleaved f32) from the device. Blocks until the device has delivered it.
    fn read_period(&mut self, interleaved: &mut [f32]) -> AudioResult<ReadReport>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ReadReport {
    pub xruns: u32,
    pub latency_frames: u32,
    /// True when `latency_frames` was read from the device (not computed from buffer sizes).
    pub measured: bool,
}

struct Flags {
    running: AtomicBool,
    quit: AtomicBool,
    xruns: AtomicU64,
    latency_measured: AtomicBool,
    latency: AtomicU32,
    error: Mutex<Option<AudioError>>,
}

pub struct CaptureStream {
    cfg: StreamConfig,
    flags: Arc<Flags>,
    thread: Option<JoinHandle<()>>,
    info: StreamInfo,
}

impl CaptureStream {
    pub fn new(
        cfg: StreamConfig,
        mut source: Box<dyn Source>,
        mut callback: Box<dyn InputCallback>,
    ) -> CaptureStream {
        let flags = Arc::new(Flags {
            running: AtomicBool::new(false),
            quit: AtomicBool::new(false),
            xruns: AtomicU64::new(0),
            latency_measured: AtomicBool::new(false),
            latency: AtomicU32::new(0),
            error: Mutex::new(None),
        });
        let f = flags.clone();
        let channels = cfg.channels as usize;
        let mut buf = vec![0.0f32; cfg.period_frames as usize * channels];
        let set_error = |f: &Flags, e: AudioError| {
            *f.error.lock().unwrap_or_else(|x| x.into_inner()) = Some(e);
            f.running.store(false, Release);
        };
        let thread = std::thread::Builder::new()
            .name("yamaar-capture".into())
            .spawn(move || {
                // HI-5: the capture thread has to keep up with the device as well
                crate::rt_priority::elevate_current_thread(cfg.period_frames, cfg.sample_rate);
                let mut was_running = false;
                let mut poisoned = false;
                while !f.quit.load(Acquire) {
                    if !f.running.load(Acquire) || poisoned {
                        was_running = false;
                        std::thread::sleep(Duration::from_millis(2));
                        continue;
                    }
                    if !was_running {
                        if let Err(e) = source.prepare() {
                            set_error(&f, e);
                            continue;
                        }
                        was_running = true;
                    }
                    match source.read_period(&mut buf) {
                        Ok(rep) => {
                            if rep.xruns > 0 {
                                f.xruns.fetch_add(rep.xruns as u64, Relaxed);
                            }
                            f.latency_measured.store(rep.measured, Relaxed);
                            f.latency.store(rep.latency_frames, Relaxed);
                        }
                        Err(e) => {
                            set_error(&f, e);
                            continue;
                        }
                    }
                    if catch_unwind(AssertUnwindSafe(|| callback.process(&buf, channels))).is_err()
                    {
                        poisoned = true;
                        set_error(&f, AudioError::CallbackPanicked);
                    }
                }
            })
            .expect("spawn capture thread");
        CaptureStream {
            cfg,
            flags,
            thread: Some(thread),
            info: StreamInfo::default(),
        }
    }
}

impl CaptureStream {
    pub fn with_info(mut self, info: StreamInfo) -> Self {
        self.info = info;
        self
    }
}

impl InputStream for CaptureStream {
    fn device_id(&self) -> Option<String> {
        self.info.device.as_ref()?()
    }
    fn driver(&self) -> &'static str {
        self.info.driver
    }
    fn start(&mut self) -> AudioResult<()> {
        if let Some(e) = self
            .flags
            .error
            .lock()
            .unwrap_or_else(|x| x.into_inner())
            .clone()
        {
            return Err(e);
        }
        self.flags.running.store(true, Release);
        Ok(())
    }
    fn stop(&mut self) -> AudioResult<()> {
        self.flags.running.store(false, Release);
        Ok(())
    }
    fn config(&self) -> StreamConfig {
        self.cfg
    }
    fn latency_frames(&self) -> u32 {
        self.flags.latency.load(Relaxed)
    }
    fn latency_source(&self) -> LatencySource {
        if self.flags.latency.load(Relaxed) == 0 {
            LatencySource::Unknown
        } else if self.flags.latency_measured.load(Relaxed) {
            LatencySource::Measured
        } else {
            LatencySource::Estimated
        }
    }
    fn xruns(&self) -> u64 {
        self.flags.xruns.load(Relaxed)
    }
    fn take_error(&mut self) -> Option<AudioError> {
        self.flags
            .error
            .lock()
            .unwrap_or_else(|x| x.into_inner())
            .take()
    }
}

impl Drop for CaptureStream {
    fn drop(&mut self) {
        self.flags.quit.store(true, Release);
        self.info.cancel.store(true, Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// 16-bit PCM → f32 in [-1, 1). Shared by every back-end whose device delivers integers.
#[cfg_attr(
    not(any(target_os = "windows", feature = "check-foreign-backends")),
    allow(dead_code)
)]
pub(crate) fn pcm16_to_f32(src: &[i16], dst: &mut [f32]) {
    for (o, i) in dst.iter_mut().zip(src) {
        *o = *i as f32 / 32768.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn pcm16_converts_full_scale_and_silence() {
        let mut out = [9.0f32; 4];
        pcm16_to_f32(&[0, 16384, -32768, 32767], &mut out);
        assert_eq!(out[0], 0.0);
        assert_eq!(out[1], 0.5);
        assert_eq!(out[2], -1.0);
        assert!((out[3] - 0.999_97).abs() < 1e-5);
    }

    /// Delivers a ramp, one period at a time, like a device would.
    struct Ramp {
        next: f32,
        prepares: Arc<AtomicUsize>,
        fail_after: Option<usize>,
        reads: usize,
    }
    impl Source for Ramp {
        fn prepare(&mut self) -> AudioResult<()> {
            self.prepares.fetch_add(1, SeqCst);
            Ok(())
        }
        fn read_period(&mut self, b: &mut [f32]) -> AudioResult<ReadReport> {
            self.reads += 1;
            if self.fail_after.is_some_and(|n| self.reads > n) {
                return Err(AudioError::StreamFailed("unplugged".into()));
            }
            for v in b.iter_mut() {
                *v = self.next;
                self.next += 1.0;
            }
            std::thread::sleep(Duration::from_millis(1));
            Ok(ReadReport {
                xruns: (self.reads == 2) as u32,
                latency_frames: 96,
                measured: false,
            })
        }
    }
    struct Collect {
        got: Arc<Mutex<Vec<f32>>>,
        panic_on: Option<usize>,
        calls: usize,
    }
    impl InputCallback for Collect {
        fn process(&mut self, input: &[f32], _c: usize) {
            self.calls += 1;
            if self.panic_on == Some(self.calls) {
                panic!("callback bug");
            }
            self.got.lock().unwrap().extend_from_slice(input);
        }
    }
    fn cfg() -> StreamConfig {
        StreamConfig {
            sample_rate: 48000,
            channels: 2,
            period_frames: 64,
        }
    }
    fn wait(cond: impl Fn() -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < end {
            if cond() {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("condition not reached");
    }
    fn stream(
        fail_after: Option<usize>,
        panic_on: Option<usize>,
    ) -> (CaptureStream, Arc<Mutex<Vec<f32>>>, Arc<AtomicUsize>) {
        let got = Arc::new(Mutex::new(Vec::new()));
        let prepares = Arc::new(AtomicUsize::new(0));
        let s = CaptureStream::new(
            cfg(),
            Box::new(Ramp {
                next: 0.0,
                prepares: prepares.clone(),
                fail_after,
                reads: 0,
            }),
            Box::new(Collect {
                got: got.clone(),
                panic_on,
                calls: 0,
            }),
        );
        (s, got, prepares)
    }

    #[test]
    fn nothing_is_read_until_start_and_the_device_data_arrives_in_order() {
        let (mut s, got, prepares) = stream(None, None);
        std::thread::sleep(Duration::from_millis(20));
        assert!(got.lock().unwrap().is_empty());
        s.start().unwrap();
        wait(|| got.lock().unwrap().len() >= 64 * 2 * 5);
        s.stop().unwrap();
        assert_eq!(prepares.load(SeqCst), 1);
        let v = got.lock().unwrap().clone();
        assert!(v.iter().enumerate().all(|(i, x)| *x == i as f32)); // no frame lost or reordered
        assert_eq!(s.config(), cfg());
        assert_eq!(s.latency_frames(), 96);
        assert_eq!(s.xruns(), 1);
    }

    #[test]
    fn stop_halts_the_callback_and_start_prepares_the_device_again() {
        let (mut s, got, prepares) = stream(None, None);
        s.start().unwrap();
        wait(|| !got.lock().unwrap().is_empty());
        s.stop().unwrap();
        std::thread::sleep(Duration::from_millis(15));
        let n = got.lock().unwrap().len();
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(got.lock().unwrap().len(), n);
        s.start().unwrap();
        wait(|| got.lock().unwrap().len() > n);
        assert_eq!(prepares.load(SeqCst), 2);
    }

    #[test]
    fn a_device_failure_is_reported_once_and_stops_the_stream() {
        let (mut s, got, _) = stream(Some(3), None);
        s.start().unwrap();
        wait(|| s.flags.error.lock().map(|e| e.is_some()).unwrap_or(false));
        let n = got.lock().unwrap().len();
        assert_eq!(n, 3 * 64 * 2);
        assert!(matches!(s.take_error(), Some(AudioError::StreamFailed(_))));
        assert!(s.take_error().is_none());
    }

    #[test]
    fn a_panicking_callback_is_contained_and_stops_further_calls() {
        let (mut s, got, _) = stream(None, Some(2));
        s.start().unwrap();
        wait(|| s.flags.error.lock().map(|e| e.is_some()).unwrap_or(false));
        assert_eq!(s.take_error(), Some(AudioError::CallbackPanicked));
        let n = got.lock().unwrap().len();
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(got.lock().unwrap().len(), n);
        assert_eq!(n, 64 * 2); // only the first period was delivered
    }
}
