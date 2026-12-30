//! Recorder core (port of the JUCE `Engine/Recorder`): captures input channels on the audio thread into a lock-free
//! ring, a background writer thread streams them to WAV files, one file per armed track and take.
//!
//! * `capture` is the audio-thread entry: no allocation, no blocking, no logging. A block that does not fit (slow
//!   disk) is dropped and counted; the writer fills the gap with silence so the take stays in time.
//! * A transport jump (seek) ends the take and starts a new one; a pause (not rolling) does not.
//! * Files are numbered "<base> Take <n>.wav" and an existing file is never overwritten; headers are flushed about
//!   once a second so a crash keeps the audio; a take longer than the file limit continues in a new file.
//!
//! `session` decides what a finished pass means for the project (inputs, take placement, messages).
//! Status: UNIT TESTED (crates/yamaar-tests/tests/recorder.rs). The free-disk check takes its
//! free-space source from the application. Count-in, pre-roll and monitoring live elsewhere; the app wiring (arm button,
//! record button, transport) is in the shell.

mod placement;
mod ring;
pub mod session;
mod writer;

pub use placement::{place_take, TakePlacement};

use ring::{Marker, Markers, Ring};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, AtomicU8, Ordering::*};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use yamaar_media::SampleFormat;

const IDLE: u8 = 0;
const CAPTURING: u8 = 1;
const STOP_REQUESTED: u8 = 2;
const STOPPED: u8 = 3;

/// Frames per live-view peak.
pub const PEAK_FRAMES: usize = 256;
const MARKER_CAPACITY: usize = 1024;
const MIN_RATE: f64 = 8000.0;
const MAX_RATE: f64 = 768000.0;

/// One track to record: input channel(s) of the device and where its files go.
#[derive(Clone, Debug)]
pub struct RecordInput {
    pub track_id: u64,
    pub left: usize,
    /// `None` = a mono file.
    pub right: Option<usize>,
    pub folder: PathBuf,
    pub base_name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecordedFile {
    pub track_id: u64,
    pub file: PathBuf,
    pub channels: usize,
    pub frames: u64,
    pub peak: f32,
    /// Empty = fine; otherwise what went wrong (the file keeps what was written before).
    pub error: String,
}

/// One take: every armed track has a file of the same length.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedPass {
    pub start_frame: i64,
    pub frames: i64,
    pub dropped_frames: i64,
    pub files: Vec<RecordedFile>,
}

/// What the UI draws while recording.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveView {
    pub active: bool,
    pub start_frame: i64,
    pub frames: i64,
    pub track_ids: Vec<u64>,
    /// `peaks[input][k]` = largest |sample| (clamped to 1) of frames `k*PEAK_FRAMES ..` of that input.
    pub peaks: Vec<Vec<f32>>,
}

/// The state shared between the audio thread, the writer thread and the controlling thread.
struct Session {
    ring: Ring,
    markers: Markers,
    slot_channels: Vec<usize>,
    rate: u32,
    expected_next: AtomicI64,
    dropped_since_marker: AtomicU64,
    unmarked_drop: AtomicU64,
}

struct Shared {
    state: AtomicU8,
    session: Mutex<Option<Arc<Session>>>,
    dropped: AtomicU64,
    ring_seconds_bits: AtomicU64,
    writer_delay_ms: AtomicU32,
    max_frames_per_file: AtomicU64,
    finished: Mutex<Vec<RecordedPass>>,
    live: Mutex<LiveView>,
}

/// Answers how many bytes are free for a folder (`None`: cannot tell). The recorder does not know the operating system;
/// the application hands in the real one.
pub type FreeSpaceFn = fn(&std::path::Path) -> Option<u64>;

/// Recording is refused below this much free space (the original: 64 MiB).
pub const DEFAULT_MIN_FREE_BYTES: u64 = 64 * 1024 * 1024;

pub struct Recorder {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
    min_free_bytes: AtomicU64,
    free_space: Mutex<Option<FreeSpaceFn>>,
}

impl Default for Recorder {
    fn default() -> Self {
        Self::new()
    }
}

impl Recorder {
    pub fn new() -> Recorder {
        Recorder {
            shared: Arc::new(Shared {
                state: AtomicU8::new(IDLE),
                session: Mutex::new(None),
                dropped: AtomicU64::new(0),
                ring_seconds_bits: AtomicU64::new(8.0f64.to_bits()),
                writer_delay_ms: AtomicU32::new(0),
                max_frames_per_file: AtomicU64::new(u64::MAX),
                finished: Mutex::new(Vec::new()),
                live: Mutex::new(LiveView::default()),
            }),
            thread: Mutex::new(None),
            min_free_bytes: AtomicU64::new(DEFAULT_MIN_FREE_BYTES),
            free_space: Mutex::new(None),
        }
    }

    /// How the recorder asks for free disk space. Without one it does not check.
    pub fn set_free_space_source(&self, f: FreeSpaceFn) {
        if let Ok(mut g) = self.free_space.lock() {
            *g = Some(f);
        }
    }
    /// Recording is refused when a folder has less than this many bytes free (default 64 MiB).
    pub fn set_min_free_bytes(&self, bytes: u64) {
        self.min_free_bytes.store(bytes, Relaxed);
    }

    /// Seconds of audio the ring holds (default 8, at least 4096 frames).
    pub fn set_ring_seconds(&self, s: f64) {
        self.shared.ring_seconds_bits.store(s.to_bits(), Relaxed);
    }
    /// Test hook: the writer sleeps this long after every piece (a very slow disk).
    pub fn set_writer_delay_ms(&self, ms: u32) {
        self.shared.writer_delay_ms.store(ms, Relaxed);
    }
    /// A take longer than this continues in a new file at the same timeline position.
    pub fn set_max_frames_per_file(&self, n: u64) {
        self.shared.max_frames_per_file.store(n.max(1), Relaxed);
    }

    /// Starts capturing. `num_inputs` is how many input channels the device has.
    pub fn start(
        &self,
        inputs: &[RecordInput],
        num_inputs: usize,
        sample_rate: f64,
        format: SampleFormat,
    ) -> Result<(), String> {
        let mut thread = self.thread.lock().map_err(|_| "recorder is broken")?;
        if self.shared.state.load(Acquire) != IDLE {
            return Err("The previous recording is still being written to disk.".into());
        }
        if let Some(h) = thread.take() {
            let _ = h.join();
        }
        if inputs.is_empty() {
            return Err("No track to record.".into());
        }
        if !(MIN_RATE..=MAX_RATE).contains(&sample_rate) {
            return Err("The audio device has no valid sample rate.".into());
        }
        for i in inputs {
            if i.left >= num_inputs || i.right.is_some_and(|r| r >= num_inputs) {
                return Err(
                    "The selected input channel is not available on this audio device.".into(),
                );
            }
        }
        for i in inputs {
            if std::fs::create_dir_all(&i.folder).is_err() {
                return Err(format!(
                    "The recordings folder could not be created: {}",
                    i.folder.display()
                ));
            }
            let source = self.free_space.lock().ok().and_then(|g| *g);
            if let Some(free) = source.and_then(|f| f(&i.folder)) {
                if free < self.min_free_bytes.load(Relaxed) {
                    return Err(format!(
                        "There is not enough free disk space to record ({} MB free).",
                        free / (1024 * 1024)
                    ));
                }
            }
        }
        let mut slot_channels: Vec<usize> = Vec::new();
        for ch in inputs
            .iter()
            .flat_map(|i| std::iter::once(i.left).chain(i.right))
        {
            if !slot_channels.contains(&ch) {
                slot_channels.push(ch);
            }
        }
        let rate = sample_rate.round() as u32;
        let ring_seconds = f64::from_bits(self.shared.ring_seconds_bits.load(Relaxed));
        let capacity = ((ring_seconds * sample_rate).ceil().max(0.0) as usize).max(4096);
        let session = Arc::new(Session {
            ring: Ring::new(capacity, slot_channels.len()),
            markers: Markers::new(MARKER_CAPACITY),
            slot_channels,
            rate,
            expected_next: AtomicI64::new(i64::MIN),
            dropped_since_marker: AtomicU64::new(0),
            unmarked_drop: AtomicU64::new(0),
        });
        self.shared.dropped.store(0, Relaxed);
        if let Ok(mut live) = self.shared.live.lock() {
            *live = LiveView {
                active: true,
                track_ids: inputs.iter().map(|i| i.track_id).collect(),
                peaks: vec![Vec::new(); inputs.len()],
                ..LiveView::default()
            };
        }
        match self.shared.session.lock() {
            Ok(mut g) => *g = Some(session.clone()),
            Err(_) => return Err("recorder is broken".into()),
        }
        let w = writer::Writer::new(self.shared.clone(), session, inputs.to_vec(), format);
        self.shared.state.store(CAPTURING, Release);
        *thread = Some(std::thread::spawn(move || w.run()));
        Ok(())
    }

    /// Audio thread. `inputs[c][first .. first+frames]` are the captured samples of input channel c; they play at
    /// transport frame `transport_frame`. Nothing is recorded while the transport is not `rolling`.
    pub fn capture(
        &self,
        inputs: &[&[f32]],
        first: usize,
        frames: usize,
        transport_frame: i64,
        rolling: bool,
    ) {
        let sh = &*self.shared;
        let st = sh.state.load(Acquire);
        if st == STOP_REQUESTED {
            let _ = sh
                .state
                .compare_exchange(STOP_REQUESTED, STOPPED, AcqRel, Relaxed);
            return;
        }
        if st != CAPTURING || !rolling || frames == 0 {
            return;
        }
        // try_lock: start() / the writer only hold this while the recorder is not capturing, so it never fails here
        let Ok(guard) = sh.session.try_lock() else {
            return;
        };
        let Some(s) = guard.as_ref() else {
            return;
        };
        let jump = transport_frame != s.expected_next.load(Relaxed);
        let no_room = (s.ring.free() as usize) < frames;
        let pos = s.ring.published();
        if no_room
            || (jump
                && !s.markers.push(Marker {
                    ring_frame: pos,
                    transport: transport_frame,
                    after_drop: s.dropped_since_marker.load(Relaxed) > 0,
                }))
        {
            sh.dropped.fetch_add(frames as u64, Relaxed);
            s.dropped_since_marker.fetch_add(frames as u64, Relaxed);
            s.unmarked_drop.fetch_add(frames as u64, Relaxed);
            return;
        }
        if jump {
            s.dropped_since_marker.store(0, Relaxed);
        }
        s.unmarked_drop.store(0, Relaxed);
        s.ring.push(inputs, &s.slot_channels, first, frames);
        s.expected_next
            .store(transport_frame + frames as i64, Relaxed);
    }

    /// Asks the audio thread to stop: its next `capture` call acknowledges.
    pub fn request_stop(&self) {
        let _ = self
            .shared
            .state
            .compare_exchange(CAPTURING, STOP_REQUESTED, AcqRel, Relaxed);
    }

    /// The audio device stopped (no more `capture` calls): finishes the recording.
    pub fn audio_stopped(&self) {
        for from in [CAPTURING, STOP_REQUESTED] {
            let _ = self
                .shared
                .state
                .compare_exchange(from, STOPPED, AcqRel, Relaxed);
        }
    }

    pub fn is_capturing(&self) -> bool {
        self.shared.state.load(Acquire) == CAPTURING
    }
    /// Capturing, or finished capturing but still writing to disk.
    pub fn is_busy(&self) -> bool {
        self.shared.state.load(Acquire) != IDLE
    }
    /// Frames dropped since `start` (every one is filled with silence in the take).
    pub fn dropped_frames(&self) -> u64 {
        self.shared.dropped.load(Relaxed)
    }
    pub fn take_finished_passes(&self) -> Vec<RecordedPass> {
        self.shared
            .finished
            .lock()
            .map(|mut v| std::mem::take(&mut *v))
            .unwrap_or_default()
    }
    pub fn live_view(&self) -> LiveView {
        self.shared
            .live
            .lock()
            .map(|l| l.clone())
            .unwrap_or_default()
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.request_stop();
        self.audio_stopped();
        if let Ok(mut t) = self.thread.lock() {
            if let Some(h) = t.take() {
                let _ = h.join();
            }
        }
    }
}
