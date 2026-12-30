//! A stream driven by a dedicated thread that fills a period of audio with the callback and writes it to a blocking [`Sink`]
//! (ALSA `snd_pcm_writei`, winmm buffer queue, test sinks). The period buffer is allocated once, before the thread starts;
//! the loop itself does not allocate. A panic in the callback is caught: the period is silenced, the error is recorded and the
//! stream stops calling the callback.

use crate::device::{AudioCallback, LatencySource, OutputStream, StreamConfig, StreamInfo};
use crate::error::{AudioError, AudioResult};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// What a device must provide for a pump stream. Called only from the pump thread.
pub trait Sink: Send + 'static {
    /// Called when the stream (re)starts, e.g. to re-prepare a device that under-ran while stopped.
    fn prepare(&mut self) -> AudioResult<()>;
    /// Hand one period (interleaved f32) to the device. Blocks until the device has accepted it.
    /// Returns the number of under-runs recovered during this write and the current output latency in frames.
    fn write_period(&mut self, interleaved: &[f32]) -> AudioResult<WriteReport>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WriteReport {
    pub xruns: u32,
    pub latency_frames: u32,
    /// True when `latency_frames` was read from the device (not computed from buffer sizes).
    pub measured: bool,
}

struct Flags {
    running: AtomicBool,
    quit: AtomicBool,
    xruns: AtomicU64,
    latency: AtomicU32,
    latency_measured: AtomicBool,
    error: Mutex<Option<AudioError>>,
}

pub struct PumpStream {
    cfg: StreamConfig,
    flags: Arc<Flags>,
    thread: Option<JoinHandle<()>>,
    info: StreamInfo,
    /// Optional hook so the engine can learn the device latency.
    pub latency_hook: Option<Arc<dyn Fn(u32) + Send + Sync>>,
}

impl PumpStream {
    pub fn new(
        cfg: StreamConfig,
        mut sink: Box<dyn Sink>,
        mut callback: Box<dyn AudioCallback>,
        latency_hook: Option<Arc<dyn Fn(u32) + Send + Sync>>,
    ) -> PumpStream {
        let flags = Arc::new(Flags {
            running: AtomicBool::new(false),
            quit: AtomicBool::new(false),
            xruns: AtomicU64::new(0),
            latency: AtomicU32::new(0),
            latency_measured: AtomicBool::new(false),
            error: Mutex::new(None),
        });
        let f = flags.clone();
        let hook = latency_hook.clone();
        let channels = cfg.channels as usize;
        let mut buf = vec![0.0f32; cfg.period_frames as usize * channels];
        let thread = std::thread::Builder::new()
            .name("yamaar-audio".into())
            .spawn(move || {
                // HI-5: real-time scheduling for the thread that renders and writes the audio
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
                        if let Err(e) = sink.prepare() {
                            *f.error.lock().unwrap_or_else(|x| x.into_inner()) = Some(e);
                            f.running.store(false, Release);
                            continue;
                        }
                        was_running = true;
                    }
                    let ok =
                        catch_unwind(AssertUnwindSafe(|| callback.process(&mut buf, channels)))
                            .is_ok();
                    if !ok {
                        buf.fill(0.0);
                        poisoned = true;
                        *f.error.lock().unwrap_or_else(|x| x.into_inner()) =
                            Some(AudioError::CallbackPanicked);
                        f.running.store(false, Release);
                        continue;
                    }
                    match sink.write_period(&buf) {
                        Ok(rep) => {
                            if rep.xruns > 0 {
                                f.xruns.fetch_add(rep.xruns as u64, Relaxed);
                            }
                            f.latency_measured.store(rep.measured, Relaxed);
                            if f.latency.swap(rep.latency_frames, Relaxed) != rep.latency_frames {
                                if let Some(h) = &hook {
                                    h(rep.latency_frames);
                                }
                            }
                        }
                        Err(e) => {
                            *f.error.lock().unwrap_or_else(|x| x.into_inner()) = Some(e);
                            f.running.store(false, Release);
                        }
                    }
                }
            })
            .expect("spawn audio thread");
        PumpStream {
            cfg,
            flags,
            thread: Some(thread),
            info: StreamInfo::default(),
            latency_hook,
        }
    }
}

impl PumpStream {
    pub fn with_info(mut self, info: StreamInfo) -> Self {
        self.info = info;
        self
    }
}

impl OutputStream for PumpStream {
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
        // no figure yet (the stream has not written a period) is Unknown, not a zero latency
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

impl Drop for PumpStream {
    fn drop(&mut self) {
        self.flags.quit.store(true, Release);
        self.info.cancel.store(true, Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct Counter(Arc<AtomicUsize>);
    impl AudioCallback for Counter {
        fn process(&mut self, out: &mut [f32], _c: usize) {
            out.fill(0.25);
            self.0.fetch_add(1, SeqCst);
        }
    }
    struct Capture {
        got: Arc<Mutex<Vec<f32>>>,
        fail_after: Option<usize>,
        writes: usize,
        prepares: Arc<AtomicUsize>,
    }
    impl Sink for Capture {
        fn prepare(&mut self) -> AudioResult<()> {
            self.prepares.fetch_add(1, SeqCst);
            Ok(())
        }
        fn write_period(&mut self, b: &[f32]) -> AudioResult<WriteReport> {
            self.writes += 1;
            if self.fail_after.is_some_and(|n| self.writes > n) {
                return Err(AudioError::StreamFailed("unplugged".into()));
            }
            self.got.lock().unwrap().extend_from_slice(b);
            std::thread::sleep(Duration::from_millis(1));
            Ok(WriteReport {
                xruns: (self.writes == 2) as u32,
                latency_frames: 1024,
                measured: true,
            })
        }
    }
    fn cfg() -> StreamConfig {
        StreamConfig {
            sample_rate: 48000,
            channels: 2,
            period_frames: 64,
        }
    }
    /// Hands out a fixed script of write reports; the last one repeats.
    struct Scripted {
        script: Vec<WriteReport>,
        next: usize,
    }
    impl Sink for Scripted {
        fn prepare(&mut self) -> AudioResult<()> {
            Ok(())
        }
        fn write_period(&mut self, _b: &[f32]) -> AudioResult<WriteReport> {
            let r = self.script[self.next.min(self.script.len() - 1)];
            self.next += 1;
            std::thread::sleep(Duration::from_millis(1));
            Ok(r)
        }
    }

    #[test]
    fn the_latency_source_is_unknown_until_written_then_follows_what_the_sink_reports() {
        // before any period is written there is no figure at all
        let mut measured = PumpStream::new(
            cfg(),
            Box::new(Scripted {
                script: vec![WriteReport {
                    xruns: 0,
                    latency_frames: 256,
                    measured: true,
                }],
                next: 0,
            }),
            Box::new(Counter(Arc::new(AtomicUsize::new(0)))),
            None,
        );
        assert_eq!(measured.latency_source(), LatencySource::Unknown);
        assert_eq!(measured.latency_frames(), 0);
        measured.start().unwrap();
        wait(|| measured.latency_frames() == 256);
        assert_eq!(measured.latency_source(), LatencySource::Measured);

        // the same stream shape, reported as computed from the buffers
        let mut estimated = PumpStream::new(
            cfg(),
            Box::new(Scripted {
                script: vec![WriteReport {
                    xruns: 0,
                    latency_frames: 512,
                    measured: false,
                }],
                next: 0,
            }),
            Box::new(Counter(Arc::new(AtomicUsize::new(0)))),
            None,
        );
        estimated.start().unwrap();
        wait(|| estimated.latency_frames() == 512);
        assert_eq!(estimated.latency_source(), LatencySource::Estimated);
    }

    fn wait(cond: impl Fn() -> bool) {
        // up to 10 s: a loaded CI runner can starve the pump thread for a while; a true condition returns at once
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < end {
            if cond() {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("condition not reached");
    }

    #[test]
    fn nothing_plays_until_start_and_stop_halts_the_callback() {
        let calls = Arc::new(AtomicUsize::new(0));
        let got = Arc::new(Mutex::new(Vec::new()));
        let prepares = Arc::new(AtomicUsize::new(0));
        let sink = Capture {
            got: got.clone(),
            fail_after: None,
            writes: 0,
            prepares: prepares.clone(),
        };
        let mut s = PumpStream::new(
            cfg(),
            Box::new(sink),
            Box::new(Counter(calls.clone())),
            None,
        );
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(calls.load(SeqCst), 0);
        s.start().unwrap();
        wait(|| calls.load(SeqCst) >= 5);
        s.stop().unwrap();
        std::thread::sleep(Duration::from_millis(15));
        let n = calls.load(SeqCst);
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(calls.load(SeqCst), n, "no callbacks while stopped");
        assert_eq!(prepares.load(SeqCst), 1);
        s.start().unwrap();
        wait(|| calls.load(SeqCst) > n + 2);
        assert_eq!(prepares.load(SeqCst), 2, "device re-prepared on restart");
        assert!(got.lock().unwrap().iter().all(|x| *x == 0.25));
        assert!(s.xruns() >= 1);
        assert_eq!(s.latency_frames(), 1024);
    }

    #[test]
    fn sink_failure_is_reported_and_stops_the_stream() {
        let calls = Arc::new(AtomicUsize::new(0));
        let sink = Capture {
            got: Arc::new(Mutex::new(Vec::new())),
            fail_after: Some(3),
            writes: 0,
            prepares: Arc::new(AtomicUsize::new(0)),
        };
        let mut s = PumpStream::new(
            cfg(),
            Box::new(sink),
            Box::new(Counter(calls.clone())),
            None,
        );
        s.start().unwrap();
        wait(|| s.flags.error.lock().unwrap().is_some());
        let n = calls.load(SeqCst);
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(
            calls.load(SeqCst),
            n,
            "callback stops after the device failed"
        );
        assert_eq!(
            s.take_error(),
            Some(AudioError::StreamFailed("unplugged".into()))
        );
        assert_eq!(s.take_error(), None);
    }

    struct Panicker;
    impl AudioCallback for Panicker {
        fn process(&mut self, _o: &mut [f32], _c: usize) {
            panic!("boom");
        }
    }
    #[test]
    fn callback_panic_is_contained() {
        let got = Arc::new(Mutex::new(Vec::new()));
        let sink = Capture {
            got: got.clone(),
            fail_after: None,
            writes: 0,
            prepares: Arc::new(AtomicUsize::new(0)),
        };
        let mut s = PumpStream::new(cfg(), Box::new(sink), Box::new(Panicker), None);
        s.start().unwrap();
        wait(|| s.flags.error.lock().unwrap().is_some());
        assert_eq!(s.take_error(), Some(AudioError::CallbackPanicked));
        assert!(
            got.lock().unwrap().is_empty(),
            "no garbage reached the device"
        );
        drop(s); // joins cleanly
    }

    #[test]
    fn drop_joins_the_thread_even_while_running() {
        let calls = Arc::new(AtomicUsize::new(0));
        let sink = Capture {
            got: Arc::new(Mutex::new(Vec::new())),
            fail_after: None,
            writes: 0,
            prepares: Arc::new(AtomicUsize::new(0)),
        };
        let mut s = PumpStream::new(
            cfg(),
            Box::new(sink),
            Box::new(Counter(calls.clone())),
            None,
        );
        s.start().unwrap();
        wait(|| calls.load(SeqCst) > 1);
        drop(s);
        let n = calls.load(SeqCst);
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(calls.load(SeqCst), n);
    }
}
