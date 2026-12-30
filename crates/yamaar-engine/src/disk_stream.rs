//! Disk streaming for long audio files: a lock-free single-producer / single-consumer frame ring between a background
//! reader thread and the audio thread.
//!
//! # What streams
//!
//! A [`StreamAsset`] is a linear-PCM file (WAV, AIFF, AU or CAF) on disk whose data is *not* loaded: only its header is parsed. Each clip that plays it in
//! the live engine opens its own [`StreamConsumer`] (own file handle, own worker thread, own ring), so a block read never
//! depends on another clip's position. Other formats, edited clips and files whose rate differs from the engine's are not
//! streamed: they are decoded into memory as before (see [`StreamingSources`]). The offline renderer never streams; it asks
//! [`SourceProvider::audio`](crate::SourceProvider::audio) for the whole buffer exactly as it always did.
//!
//! # Ring protocol (no `unsafe`)
//!
//! Slots are `AtomicU32` holding an `f32` bit pattern, left and right channel at the same slot index, so one frame is one
//! slot index. Ownership is split by counter, all counters are monotonic `u64` frame counts (never reset):
//!
//! * `write` — owned (stored) only by the producer. Frames `[read, write)` are published and owned by the consumer.
//! * `read` — owned only by the consumer. Slots `[write, read + capacity)` are free and owned by the producer.
//!
//! The producer writes only into free slots (`free = capacity - (write - read)`, never more), then publishes with a
//! `Release` store of `write`. The consumer `Acquire`-loads `write`, reads only slots below it, and after copying them
//! out publishes with a `Release` store of `read`; the producer `Acquire`-loads `read` before it reuses a slot. So a slot
//! is never overwritten while unread and never read while being written. A full ring makes the producer wait
//! (back-pressure); nothing is ever overwritten to make room.
//!
//! # Seeking (epoch / ack)
//!
//! A position change is requested by the consumer: it stores the target, then bumps `epoch` (`Release`). The producer
//! notices the new epoch between chunks, throws away any chunk it had read but not yet published, reads from the target
//! from then on, and acknowledges with `ack_start` = its current `write` and `ack_epoch` = the epoch (`Release`). Everything
//! it published before the ack has a counter below `ack_start`; everything after it belongs to the new position. The
//! consumer reads nothing until it sees `ack_epoch == epoch`, then jumps `read` to `ack_start`, which discards every stale
//! frame at once. A chunk published from the old epoch between the request and the ack therefore can never be played.
//!
//! # Loops
//!
//! A clip that spans a whole loop would otherwise starve at every wrap (the playhead jumps back and the ring holds the
//! frames *after* the loop end). So the consumer can be given a wrap, `(from, to)` in source frames
//! ([`StreamConsumer::set_wrap`]): the producer, on reaching `from`, continues at `to`, so the ring already holds the next
//! pass when the audio thread wraps, and the consumer treats `from -> to` as a continuation, not a seek. The wrap travels
//! with the seek request, so it is latched by the producer at the same epoch boundary as the target.
//!
//! A short jump *forward* (less than half the ring) is not a seek: the consumer counts the time as passed and skips the
//! frames in between, so a stream that was positioned a few milliseconds early, or a seek inside what is buffered, is
//! seamless. Backward or longer jumps seek.
//!
//! # Underrun
//!
//! If the frames of a block are not in the ring yet, the audio thread outputs silence for the missing part and *keeps the
//! timeline*: when those frames arrive late they are discarded, not played delayed. Each such block bumps an underrun
//! counter. An I/O error or a file that ends early stops the producer, sets a failed flag and leaves silence; no data is
//! invented.
//!
//! # Real-time safety
//!
//! [`StreamConsumer::read_block`], [`mix_block`](StreamConsumer::mix_block) and [`park`](StreamConsumer::park) do only
//! atomic loads and stores and indexing into pre-allocated slices: no allocation, no lock, no file access, no decoding. The
//! one exception is a seek: the consumer then wakes one pool thread (`Thread::unpark`: an atomic swap, plus one futex wake
//! only when that thread is asleep; no lock, no allocation). Steady playback wakes nobody: the pool sleeps with a backoff
//! of 1 to 20 ms between passes and refills a stream once it has room for a whole chunk (the ring holds about 2.7 s). Dropping a consumer only sets a
//! stop flag; the worker thread ends by itself, and the renderer is retired on the control thread anyway.

use crate::sources::{MemorySources, SourceProvider};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use yamaar_media::pcm_file::PcmFileReader;
use yamaar_media::AudioBuffer;

// ─── constants ───────────────────────────────────────────────────────────────

/// PCM files with more frames than this are streamed from disk instead of being loaded (30 s at 48 kHz).
pub const STREAM_THRESHOLD_FRAMES: usize = 1_440_000;
/// Frames the ring holds (a power of two): about 2.7 s at 48 kHz.
pub const RING_CAPACITY: usize = 1 << 17;
/// Frames waited for when a stream is opened, so playback can start without an underrun.
pub const PREFILL_FRAMES: usize = RING_CAPACITY / 2;
/// Frames the producer reads from the source per iteration.
const FILL_CHUNK: usize = 4096;
/// Shortest and longest sleep of an idle pool thread (the sleep doubles after every pass that found nothing to do).
const IDLE_MIN: Duration = Duration::from_millis(1);
const IDLE_MAX: Duration = Duration::from_millis(20);

// ─── frame source ────────────────────────────────────────────────────────────

/// Where the producer gets frames: random access by frame index, stereo pair out. Called only from the worker thread.
pub trait FrameSource: Send {
    /// Total frames.
    fn frames(&self) -> usize;
    fn sample_rate(&self) -> u32;
    /// Fill `out_l` / `out_r` (same length) with frames `[start, start + len)`. Returns the frames delivered; fewer than
    /// asked means the data ended (an error if before `frames()`).
    fn read(&mut self, start: usize, out_l: &mut [f32], out_r: &mut [f32])
        -> Result<usize, String>;
}

/// A PCM file read from disk block by block.
pub struct WavFileSource {
    reader: PcmFileReader,
}

impl WavFileSource {
    pub fn open(path: &Path) -> Result<Self, String> {
        PcmFileReader::open(path)
            .map(|reader| WavFileSource { reader })
            .map_err(|e| e.to_string())
    }
}

impl FrameSource for WavFileSource {
    fn frames(&self) -> usize {
        self.reader.frames()
    }
    fn sample_rate(&self) -> u32 {
        self.reader.sample_rate()
    }
    fn read(
        &mut self,
        start: usize,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) -> Result<usize, String> {
        self.reader
            .read_stereo(start, out_l, out_r)
            .map_err(|e| e.to_string())
    }
}

/// An in-memory buffer as a frame source (tests; also lets any decoded buffer use the same ring).
pub struct MemoryFrameSource(pub Arc<AudioBuffer>);

impl FrameSource for MemoryFrameSource {
    fn frames(&self) -> usize {
        self.0.frames()
    }
    fn sample_rate(&self) -> u32 {
        self.0.sample_rate
    }
    fn read(
        &mut self,
        start: usize,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) -> Result<usize, String> {
        let b = &*self.0;
        let n = out_l
            .len()
            .min(out_r.len())
            .min(b.frames().saturating_sub(start));
        let rc = b.channels.len().min(2) - 1;
        out_l[..n].copy_from_slice(&b.channels[0][start..start + n]);
        out_r[..n].copy_from_slice(&b.channels[rc][start..start + n]);
        Ok(n)
    }
}

// ─── shared ring state ───────────────────────────────────────────────────────

struct Shared {
    l: Box<[AtomicU32]>,
    r: Box<[AtomicU32]>,
    mask: usize,
    capacity: usize,
    total: usize,
    rate: u32,
    /// Producer-owned: frames published so far.
    write: AtomicU64,
    /// Consumer-owned: frames consumed or discarded so far.
    read: AtomicU64,
    /// Consumer-owned: seek generation. The target is stored before the bump.
    epoch: AtomicU64,
    seek_target: AtomicU64,
    /// Consumer-owned, stored before the epoch bump: the loop wrap `(from, to)` of this generation (`from == u64::MAX`: none).
    wrap_from: AtomicU64,
    wrap_to: AtomicU64,
    /// Producer-owned: the last epoch it has switched to, and its `write` at that moment.
    ack_epoch: AtomicU64,
    ack_start: AtomicU64,
    /// Producer-owned: `epoch + 1` of the generation whose data has been published to the end of the file (0 = none).
    eof: AtomicU64,
    failed: AtomicBool,
    error: Mutex<Option<String>>,
    stop: AtomicBool,
    /// Consumer-owned.
    underruns: AtomicU64,
}

fn ring(cap: usize) -> Box<[AtomicU32]> {
    (0..cap)
        .map(|_| AtomicU32::new(0))
        .collect::<Vec<_>>()
        .into_boxed_slice()
}

/// One producer iteration's outcome.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    /// Something changed (a chunk was published, or a seek was acknowledged); call again at once.
    Progress,
    /// Nothing to do now (ring full, end of file, or failed); wait and call again.
    Idle,
    /// The consumer is gone; stop.
    Done,
}

/// The writing half. Owned by the worker thread (or driven by hand in tests via [`StreamProducer::step`]).
pub struct StreamProducer {
    sh: Arc<Shared>,
    src: Box<dyn FrameSource>,
    my_epoch: u64,
    src_pos: usize,
    write_local: u64,
    /// `write` at the last acknowledged seek. Frames below it are dead for the consumer (it reads nothing until it has
    /// seen the ack, and then starts at this counter), so their slots are free even before the consumer's `read` catches up.
    ack_base: u64,
    /// The generation's loop wrap, `(from, to)` source frames.
    wrap: Option<(usize, usize)>,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
}

impl StreamProducer {
    /// One iteration: acknowledge a seek, or read up to one chunk into free space and publish it.
    pub fn step(&mut self) -> Step {
        let sh = &*self.sh;
        if sh.stop.load(Ordering::Acquire) {
            return Step::Done;
        }
        let e = sh.epoch.load(Ordering::Acquire);
        if e != self.my_epoch {
            self.my_epoch = e;
            self.src_pos = (sh.seek_target.load(Ordering::Acquire) as usize).min(sh.total);
            let from = sh.wrap_from.load(Ordering::Relaxed);
            let to = sh.wrap_to.load(Ordering::Relaxed);
            self.wrap = (from != u64::MAX && to < from && from as usize <= sh.total)
                .then_some((from as usize, to as usize));
            self.ack_base = self.write_local;
            sh.ack_start.store(self.write_local, Ordering::Relaxed);
            sh.ack_epoch.store(e, Ordering::Release);
            return Step::Progress;
        }
        if sh.failed.load(Ordering::Relaxed) {
            return Step::Idle;
        }
        if let Some((from, to)) = self.wrap {
            if self.src_pos >= from {
                self.src_pos = to; // loop: the ring continues with the next pass
            }
        }
        if self.src_pos >= sh.total {
            sh.eof.store(self.my_epoch + 1, Ordering::Release);
            return Step::Idle;
        }
        let consumed = sh.read.load(Ordering::Acquire).max(self.ack_base);
        let used = self.write_local - consumed;
        let free = sh.capacity - used as usize;
        if free == 0 {
            return Step::Idle;
        }
        let mut n = FILL_CHUNK.min(free).min(sh.total - self.src_pos);
        if let Some((from, _)) = self.wrap {
            n = n.min(from - self.src_pos); // a chunk never crosses the wrap point
        }
        let got = match self
            .src
            .read(self.src_pos, &mut self.buf_l[..n], &mut self.buf_r[..n])
        {
            Ok(g) => g,
            Err(e) => return self.fail(e),
        };
        if got == 0 {
            return self.fail(format!(
                "the file ended at frame {} but its header promises {}",
                self.src_pos, sh.total
            ));
        }
        // A seek requested while the file was being read makes this chunk stale: drop it unpublished.
        if sh.epoch.load(Ordering::Acquire) != self.my_epoch {
            return Step::Progress;
        }
        for i in 0..got {
            let idx = ((self.write_local + i as u64) as usize) & sh.mask;
            sh.l[idx].store(self.buf_l[i].to_bits(), Ordering::Relaxed);
            sh.r[idx].store(self.buf_r[i].to_bits(), Ordering::Relaxed);
        }
        self.write_local += got as u64;
        self.src_pos += got;
        sh.write.store(self.write_local, Ordering::Release);
        if self.wrap.is_none() && self.src_pos >= sh.total {
            sh.eof.store(self.my_epoch + 1, Ordering::Release);
        }
        Step::Progress
    }

    /// Whether a pool pass should call [`step`](Self::step) now: a seek to acknowledge, a stop, a loop wrap or the end of the
    /// file to handle, or room for a whole chunk (or for what is left of the file, or half of a small ring). A stream with
    /// only a little room is skipped, so idle passes stay cheap. `step` itself still fills whatever room there is.
    fn wants_service(&self) -> bool {
        let sh = &*self.sh;
        if sh.stop.load(Ordering::Acquire) || sh.epoch.load(Ordering::Acquire) != self.my_epoch {
            return true;
        }
        if sh.failed.load(Ordering::Relaxed) {
            return false;
        }
        if let Some((from, _)) = self.wrap {
            if self.src_pos >= from {
                return true;
            }
        }
        let left = sh.total.saturating_sub(self.src_pos);
        if left == 0 {
            return sh.eof.load(Ordering::Relaxed) != self.my_epoch + 1;
        }
        let consumed = sh.read.load(Ordering::Acquire).max(self.ack_base);
        let free = sh.capacity - (self.write_local - consumed) as usize;
        free >= FILL_CHUNK.min(left).min(sh.capacity / 2).max(1)
    }

    fn fail(&mut self, msg: String) -> Step {
        if let Ok(mut e) = self.sh.error.lock() {
            *e = Some(msg);
        }
        self.sh.failed.store(true, Ordering::Release);
        Step::Idle
    }
}

/// The reading half, used by the audio thread (one per playing clip).
pub struct StreamConsumer {
    sh: Arc<Shared>,
    /// The producer, serviced by the shared pool (see [`pool`]); `None` when it could not be scheduled.
    job: Option<Job>,
    epoch: u64,
    /// The producer has acknowledged `epoch` and `read` has been moved to its start.
    synced: bool,
    read: u64,
    /// `ack_start` of the acknowledged generation: frames consumed in this generation = `read - ack_base`.
    ack_base: u64,
    /// Frames of this generation that time has moved past (delivered, or silenced for an underrun, or waited out).
    played: u64,
    /// Source frame the next block is expected to start at; anything else is a seek.
    expected: u64,
    /// Loop wrap `(from, to)` in source frames: after `from` the stream continues at `to`.
    wrap: Option<(u64, u64)>,
}

/// A connected producer / consumer pair over `source`, positioned at `start`, with a ring of at least `capacity` frames
/// (rounded up to a power of two). The producer is not running: drive it with [`StreamProducer::step`] or hand it to a thread
/// ([`StreamConsumer::spawn`] does).
pub fn channel(
    source: Box<dyn FrameSource>,
    start: usize,
    capacity: usize,
) -> (StreamProducer, StreamConsumer) {
    let capacity = capacity.max(2).next_power_of_two();
    let total = source.frames();
    let start = start.min(total);
    let sh = Arc::new(Shared {
        l: ring(capacity),
        r: ring(capacity),
        mask: capacity - 1,
        capacity,
        total,
        rate: source.sample_rate(),
        write: AtomicU64::new(0),
        read: AtomicU64::new(0),
        epoch: AtomicU64::new(0),
        seek_target: AtomicU64::new(start as u64),
        wrap_from: AtomicU64::new(u64::MAX),
        wrap_to: AtomicU64::new(0),
        ack_epoch: AtomicU64::new(0),
        ack_start: AtomicU64::new(0),
        eof: AtomicU64::new(0),
        failed: AtomicBool::new(false),
        error: Mutex::new(None),
        stop: AtomicBool::new(false),
        underruns: AtomicU64::new(0),
    });
    let chunk = FILL_CHUNK.min(capacity);
    let producer = StreamProducer {
        sh: Arc::clone(&sh),
        src: source,
        my_epoch: 0,
        src_pos: start,
        write_local: 0,
        ack_base: 0,
        wrap: None,
        buf_l: vec![0.0; chunk],
        buf_r: vec![0.0; chunk],
    };
    let consumer = StreamConsumer {
        sh,
        job: None,
        epoch: 0,
        synced: true,
        read: 0,
        ack_base: 0,
        played: 0,
        expected: start as u64,
        wrap: None,
    };
    (producer, consumer)
}

impl StreamConsumer {
    /// Open a streaming consumer on `source` at `start`: starts the worker thread and waits (off the audio thread, at most
    /// two seconds) until the first [`PREFILL_FRAMES`] are buffered.
    pub fn spawn(source: Box<dyn FrameSource>, start: usize) -> StreamConsumer {
        Self::spawn_with(source, start, RING_CAPACITY, PREFILL_FRAMES)
    }

    pub fn spawn_with(
        source: Box<dyn FrameSource>,
        start: usize,
        capacity: usize,
        prefill: usize,
    ) -> StreamConsumer {
        let (producer, mut consumer) = channel(source, start, capacity);
        consumer.job = pool::submit(producer);
        if consumer.job.is_none() {
            consumer.sh.failed.store(true, Ordering::Release);
            if let Ok(mut e) = consumer.sh.error.lock() {
                *e = Some("could not start the disk-stream pool".into());
            }
        } else {
            consumer.wait_buffered(prefill.min(consumer.sh.capacity), Duration::from_secs(2));
        }
        consumer
    }

    /// Total frames of the source.
    pub fn total_frames(&self) -> usize {
        self.sh.total
    }
    pub fn sample_rate(&self) -> u32 {
        self.sh.rate
    }
    /// Ring capacity in frames.
    pub fn capacity(&self) -> usize {
        self.sh.capacity
    }
    /// Blocks (or block parts) that had to be silenced because the data was not there yet.
    pub fn underruns(&self) -> u64 {
        self.sh.underruns.load(Ordering::Relaxed)
    }
    /// The producer stopped on an I/O error or a short file.
    pub fn failed(&self) -> bool {
        self.sh.failed.load(Ordering::Acquire)
    }
    pub fn error(&self) -> Option<String> {
        self.sh.error.lock().ok().and_then(|e| e.clone())
    }
    /// All frames up to the end of the file are published for the current position.
    pub fn at_eof(&self) -> bool {
        self.sh.eof.load(Ordering::Acquire) == self.epoch + 1
    }
    /// Frames published and not yet consumed at the current position (0 while a seek is pending).
    pub fn buffered(&mut self) -> usize {
        self.sync();
        if !self.synced {
            return 0;
        }
        (self.sh.write.load(Ordering::Acquire) - self.read) as usize
    }
    /// The consumer's frame counter (frames consumed or discarded). Advances once per frame, never per channel.
    pub fn read_counter(&self) -> u64 {
        self.read
    }
    pub fn write_counter(&self) -> u64 {
        self.sh.write.load(Ordering::Acquire)
    }

    /// True when `frames` frames are buffered from the current position, or the file ends sooner (or has failed).
    pub fn ready(&mut self, frames: usize) -> bool {
        let n = self.buffered();
        self.synced && (n >= frames || self.at_eof() || self.failed())
    }

    /// Off-the-audio-thread wait for `frames` buffered frames.
    pub fn wait_buffered(&mut self, frames: usize, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if self.ready(frames) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    fn sync(&mut self) {
        if !self.synced && self.sh.ack_epoch.load(Ordering::Acquire) == self.epoch {
            self.read = self.sh.ack_start.load(Ordering::Relaxed);
            self.ack_base = self.read;
            self.sh.read.store(self.read, Ordering::Release);
            self.synced = true;
        }
    }

    fn begin_seek(&mut self, target: u64) {
        self.epoch += 1;
        self.sh.seek_target.store(target, Ordering::Relaxed);
        let (from, to) = self.wrap.unwrap_or((u64::MAX, 0));
        self.sh.wrap_from.store(from, Ordering::Relaxed);
        self.sh.wrap_to.store(to, Ordering::Relaxed);
        self.sh.epoch.store(self.epoch, Ordering::Release);
        self.synced = false;
        self.played = 0;
        pool::kick();
    }

    /// Loop the stream: after source frame `from` it continues at `to` (`to < from <= total`), with no gap. `None` removes
    /// it. A change restarts the stream at the current position (an invalid wrap is ignored). Cheap and idempotent.
    pub fn set_wrap(&mut self, wrap: Option<(usize, usize)>) {
        if let Some((from, to)) = wrap {
            if to >= from || from > self.sh.total {
                return; // not a loop of this file: ignore, leave the current wrap alone
            }
        }
        let wrap = wrap.map(|(f, t)| (f as u64, t as u64));
        if wrap != self.wrap {
            self.wrap = wrap;
            self.begin_seek(self.expected);
        }
    }

    /// Position the stream so a block starting at source frame `src` finds its data ready. Cheap and idempotent: does
    /// nothing when the stream is already there. Call it for clips that are not playing right now (stopped transport, a clip
    /// not yet reached, a loop about to wrap) so the first block after a jump does not underrun.
    pub fn park(&mut self, src: usize) {
        let src = src.min(self.sh.total) as u64;
        if self.expected != src {
            self.begin_seek(src);
            self.expected = src;
        }
    }

    fn pull<F: FnMut(usize, f32, f32)>(&mut self, src_start: usize, n: usize, mut put: F) -> usize {
        let mut n = n.min(self.sh.total.saturating_sub(src_start));
        let want = src_start as u64;
        if let Some((from, _)) = self.wrap {
            if want < from && want + n as u64 > from {
                n = (from - want) as usize; // a block never plays across the wrap point: the ring's next frame is `to`
            }
        }
        let continues = want == self.expected
            || self
                .wrap
                .is_some_and(|(from, to)| self.expected == from && want == to);
        if !continues {
            if self.wrap.is_none()
                && want > self.expected
                && want - self.expected <= (self.sh.capacity / 2) as u64
            {
                // a short jump forward (the playhead moved a little between the stream being positioned and the block, or
                // a seek inside what is buffered): time has simply passed, the frames in between are skipped below
                self.played += want - self.expected;
            } else {
                self.begin_seek(want);
            }
        }
        self.expected = want + n as u64;
        if let Some((from, to)) = self.wrap {
            if self.expected == from {
                self.expected = to;
            }
        }
        if n == 0 {
            return 0;
        }
        self.sync();
        if !self.synced {
            self.sh.underruns.fetch_add(1, Ordering::Relaxed);
            self.played += n as u64;
            return 0;
        }
        let sh = &*self.sh;
        let mut avail = sh.write.load(Ordering::Acquire) - self.read;
        // frames that time has already moved past (late data, or the wait for a seek): drop them, keep the timeline
        let lag = self.played - (self.read - self.ack_base);
        let skip = lag.min(avail);
        self.read += skip;
        avail -= skip;
        if lag > skip {
            sh.read.store(self.read, Ordering::Release);
            sh.underruns.fetch_add(1, Ordering::Relaxed);
            self.played += n as u64;
            return 0;
        }
        let take = (n as u64).min(avail) as usize;
        for i in 0..take {
            let idx = ((self.read + i as u64) as usize) & sh.mask;
            put(
                i,
                f32::from_bits(sh.l[idx].load(Ordering::Relaxed)),
                f32::from_bits(sh.r[idx].load(Ordering::Relaxed)),
            );
        }
        self.read += take as u64;
        sh.read.store(self.read, Ordering::Release);
        if take < n {
            sh.underruns.fetch_add(1, Ordering::Relaxed);
        }
        self.played += n as u64;
        take
    }

    /// Write frames `[src_start, src_start + out.len())` into `out_l` / `out_r` (both channels from the same frame, the
    /// consumer advancing once per frame). The part not available is zero. Returns the frames delivered, always a prefix.
    /// A `src_start` other than the end of the previous block is a seek.
    pub fn read_block(&mut self, src_start: usize, out_l: &mut [f32], out_r: &mut [f32]) -> usize {
        out_l.fill(0.0);
        out_r.fill(0.0);
        let n = out_l.len().min(out_r.len());
        self.pull(src_start, n, |i, l, r| {
            out_l[i] = l;
            out_r[i] = r;
        })
    }

    /// [`read_block`](Self::read_block) added onto `dst_l` / `dst_r` (the mixer's form). Returns the frames delivered.
    pub fn mix_block(&mut self, src_start: usize, dst_l: &mut [f32], dst_r: &mut [f32]) -> usize {
        let n = dst_l.len().min(dst_r.len());
        self.pull(src_start, n, |i, l, r| {
            dst_l[i] += l;
            dst_r[i] += r;
        })
    }

    /// [`mix_block`](Self::mix_block) with a gain for each frame of the block.
    pub fn mix_with(
        &mut self,
        src_start: usize,
        dst_l: &mut [f32],
        dst_r: &mut [f32],
        gain: impl Fn(usize) -> f32,
    ) -> usize {
        let n = dst_l.len().min(dst_r.len());
        self.pull(src_start, n, |i, l, r| {
            dst_l[i] += l * gain(i);
            dst_r[i] += r * gain(i);
        })
    }

    /// Stop the worker and wait for it (control thread only; `Drop` stops it without waiting).
    pub fn shutdown(mut self) -> bool {
        self.sh.stop.store(true, Ordering::Release);
        match self.job.take() {
            // the pool lets go of the producer when it sees the stop flag
            Some(job) => {
                let end = std::time::Instant::now() + Duration::from_secs(2);
                while Arc::strong_count(&job) > 1 {
                    if std::time::Instant::now() > end {
                        return false;
                    }
                    pool::wake();
                    std::thread::sleep(Duration::from_micros(200));
                }
                true
            }
            None => true,
        }
    }
}

impl Drop for StreamConsumer {
    fn drop(&mut self) {
        self.sh.stop.store(true, Ordering::Release);
    }
}

// ─── the shared worker pool ──────────────────────────────────────────────────

type Job = Arc<std::sync::Mutex<StreamProducer>>;

/// A fixed number of threads serve every open stream, one chunk per stream per pass, so the number of threads does not grow
/// with the number of streamed clips or with rebuilds of the renderer (ME-5).
mod pool {
    use super::{Job, Step, StreamProducer, IDLE_MAX, IDLE_MIN};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, OnceLock};
    use std::thread::Thread;

    pub const THREADS: usize = 4;

    struct Pool {
        jobs: Mutex<Vec<Job>>,
        /// The pool threads, for waking them. Set once, after they are started.
        threads: OnceLock<Vec<Thread>>,
    }

    static POOL: OnceLock<Option<Arc<Pool>>> = OnceLock::new();
    /// Set by [`kick`]: the woken thread starts again at the shortest sleep.
    static KICKED: AtomicBool = AtomicBool::new(false);

    fn get() -> Option<&'static Arc<Pool>> {
        POOL.get_or_init(|| {
            let pool = Arc::new(Pool {
                jobs: Mutex::new(Vec::new()),
                threads: OnceLock::new(),
            });
            let mut handles = Vec::new();
            for i in 0..THREADS {
                let p = pool.clone();
                if let Ok(h) = std::thread::Builder::new()
                    .name(format!("yamaar-disk-stream-{i}"))
                    .spawn(move || work(p))
                {
                    handles.push(h.thread().clone());
                }
            }
            let started = !handles.is_empty();
            let _ = pool.threads.set(handles);
            started.then_some(pool)
        })
        .as_ref()
    }

    pub fn submit(p: StreamProducer) -> Option<Job> {
        let pool = get()?;
        let job: Job = Arc::new(Mutex::new(p));
        pool.jobs.lock().ok()?.push(job.clone());
        wake();
        Some(job)
    }

    /// Wakes every pool thread (control thread).
    pub fn wake() {
        if let Some(t) = get().and_then(|p| p.threads.get()) {
            for t in t {
                t.unpark();
            }
        }
    }

    /// Wakes one pool thread after a seek (audio thread): no lock, no allocation, and it never starts the pool.
    pub fn kick() {
        KICKED.store(true, Ordering::Release);
        if let Some(Some(p)) = POOL.get() {
            if let Some(t) = p.threads.get().and_then(|t| t.first()) {
                t.unpark();
            }
        }
    }

    /// Number of streams the pool is serving (tests and diagnostics).
    pub fn active() -> usize {
        get().map_or(0, |p| p.jobs.lock().map_or(0, |j| j.len()))
    }

    fn work(pool: Arc<Pool>) {
        let mut wait = IDLE_MIN;
        loop {
            let snapshot: Vec<Job> = match pool.jobs.lock() {
                Ok(j) => j.clone(),
                Err(_) => return,
            };
            let mut progressed = false;
            for job in &snapshot {
                // another thread already serves this one: skip it
                let Ok(mut p) = job.try_lock() else { continue };
                if !p.wants_service() {
                    continue;
                }
                match p.step() {
                    Step::Progress => progressed = true,
                    Step::Idle => {}
                    Step::Done => {
                        drop(p);
                        if let Ok(mut j) = pool.jobs.lock() {
                            j.retain(|x| !Arc::ptr_eq(x, job));
                        }
                    }
                }
            }
            if progressed {
                wait = IDLE_MIN;
                continue;
            }
            std::thread::park_timeout(wait);
            wait = if KICKED.swap(false, Ordering::AcqRel) {
                IDLE_MIN
            } else {
                (wait * 2).min(IDLE_MAX)
            };
        }
    }
}

/// Number of streams the shared disk-stream pool is serving right now, and how many threads serve them.
pub fn stream_pool_stats() -> (usize, usize) {
    (pool::active(), pool::THREADS)
}

// ─── assets and the provider ─────────────────────────────────────────────────

/// A long PCM file kept on disk: its path and header facts.
#[derive(Clone, Debug)]
pub struct StreamAsset {
    path: PathBuf,
    sample_rate: u32,
    frames: usize,
}

impl StreamAsset {
    /// Read the header of `path` (the sample data stays on disk).
    pub fn probe(path: &Path) -> Result<StreamAsset, String> {
        let r = PcmFileReader::open(path).map_err(|e| e.to_string())?;
        Ok(StreamAsset {
            path: path.to_path_buf(),
            sample_rate: r.sample_rate(),
            frames: r.frames(),
        })
    }
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    pub fn frames(&self) -> usize {
        self.frames
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// A new consumer at `start` with its own file handle, worker thread and ring.
    pub fn open(&self, start: usize) -> Result<StreamConsumer, String> {
        let src = WavFileSource::open(&self.path)?;
        if src.frames() != self.frames {
            return Err(format!(
                "{} changed on disk ({} frames, expected {})",
                self.path.display(),
                src.frames(),
                self.frames
            ));
        }
        Ok(StreamConsumer::spawn(Box::new(src), start))
    }
    /// Decode the whole file (the offline renderer, an edited clip, or rate conversion needs it). Not for the audio thread.
    pub fn load_full(&self) -> Result<AudioBuffer, String> {
        let bytes =
            std::fs::read(&self.path).map_err(|e| format!("{}: {e}", self.path.display()))?;
        yamaar_media::wav::read(&bytes).map_err(|e| e.to_string())
    }
}

/// Decoded audio in memory plus long WAV files left on disk. For a streamed asset, [`SourceProvider::stream_asset`]
/// describes the file (the live renderer streams it) and [`SourceProvider::audio`] decodes the whole file on first use (the
/// offline renderer, edits and rate conversion), then keeps it.
#[derive(Default)]
pub struct StreamingSources {
    mem: MemorySources,
    streams: HashMap<String, (StreamAsset, OnceLock<Result<Arc<AudioBuffer>, String>>)>,
}

/// A copy shares the decoded buffers (`Arc`) and the stream descriptions; a buffer not decoded yet is decoded again on first use.
impl Clone for StreamingSources {
    fn clone(&self) -> Self {
        StreamingSources {
            mem: self.mem.clone(),
            streams: self
                .streams
                .iter()
                .map(|(k, (a, cell))| {
                    let c = OnceLock::new();
                    if let Some(v) = cell.get() {
                        let _ = c.set(v.clone());
                    }
                    (k.clone(), (a.clone(), c))
                })
                .collect(),
        }
    }
}

impl StreamingSources {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn insert(&mut self, asset_id: &str, audio: AudioBuffer) {
        self.streams.remove(asset_id);
        self.mem.insert(asset_id, audio);
    }
    pub fn insert_stream(&mut self, asset_id: &str, asset: StreamAsset) {
        self.streams
            .insert(asset_id.to_string(), (asset, OnceLock::new()));
    }
    /// The asset is known (in memory or streamed). Never decodes anything.
    pub fn contains(&self, asset_id: &str) -> bool {
        self.streams.contains_key(asset_id) || self.mem.audio(asset_id).is_some()
    }
    pub fn is_streamed(&self, asset_id: &str) -> bool {
        self.streams.contains_key(asset_id)
    }
    fn full(&self, asset_id: &str) -> Option<&Arc<AudioBuffer>> {
        let (asset, cell) = self.streams.get(asset_id)?;
        cell.get_or_init(|| asset.load_full().map(Arc::new))
            .as_ref()
            .ok()
    }
}

impl SourceProvider for StreamingSources {
    fn audio(&self, asset_id: &str) -> Option<&AudioBuffer> {
        if self.streams.contains_key(asset_id) {
            return self.full(asset_id).map(|a| a.as_ref());
        }
        self.mem.audio(asset_id)
    }
    fn shared(&self, asset_id: &str) -> Option<Arc<AudioBuffer>> {
        if self.streams.contains_key(asset_id) {
            return self.full(asset_id).cloned();
        }
        self.mem.shared(asset_id)
    }
    fn stream_asset(&self, asset_id: &str) -> Option<StreamAsset> {
        self.streams.get(asset_id).map(|(a, _)| a.clone())
    }
}

// ─── tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// Frame `i`: left = `i`, right = `1e6 + i` — every frame distinct, the two channels distinguishable.
    struct Ramp {
        frames: usize,
    }
    fn lv(i: usize) -> f32 {
        i as f32
    }
    fn rv(i: usize) -> f32 {
        1_000_000.0 + i as f32
    }
    impl FrameSource for Ramp {
        fn frames(&self) -> usize {
            self.frames
        }
        fn sample_rate(&self) -> u32 {
            48000
        }
        fn read(&mut self, start: usize, l: &mut [f32], r: &mut [f32]) -> Result<usize, String> {
            let n = l.len().min(r.len()).min(self.frames.saturating_sub(start));
            for i in 0..n {
                l[i] = lv(start + i);
                r[i] = rv(start + i);
            }
            Ok(n)
        }
    }

    fn pair(frames: usize, cap: usize) -> (StreamProducer, StreamConsumer) {
        channel(Box::new(Ramp { frames }), 0, cap)
    }

    fn fill(p: &mut StreamProducer) {
        let mut guard = 0;
        while p.step() == Step::Progress {
            guard += 1;
            assert!(guard < 1_000_000, "producer never went idle");
        }
    }

    fn check(c: &mut StreamConsumer, start: usize, n: usize) -> usize {
        let (mut l, mut r) = (vec![-1.0; n], vec![-1.0; n]);
        let got = c.read_block(start, &mut l, &mut r);
        for i in 0..got {
            assert_eq!(l[i], lv(start + i), "left, frame {}", start + i);
            assert_eq!(r[i], rv(start + i), "right, frame {}", start + i);
        }
        for i in got..n {
            assert_eq!((l[i], r[i]), (0.0, 0.0), "missing part must be silence");
        }
        got
    }

    #[test]
    fn both_channels_come_from_the_same_frame() {
        let (mut p, mut c) = pair(1000, 256);
        fill(&mut p);
        let mut pos = 0;
        while pos < 1000 {
            let got = check(&mut c, pos, 100);
            assert_eq!(got, 100);
            pos += got;
            fill(&mut p);
        }
    }

    #[test]
    fn consumer_advances_once_per_frame_not_per_channel() {
        let (mut p, mut c) = pair(1000, 256);
        fill(&mut p);
        assert_eq!(c.read_counter(), 0);
        assert_eq!(c.read_block(0, &mut [0.0; 40], &mut [0.0; 40]), 40);
        assert_eq!(
            c.read_counter(),
            40,
            "40 frames of two channels = 40, not 80"
        );
        assert_eq!(c.buffered(), 256 - 40);
        let (mut l, mut r) = ([0.0; 7], [0.0; 7]);
        c.read_block(40, &mut l, &mut r);
        assert_eq!(c.read_counter(), 47);
        assert_eq!(l[0], lv(40));
        assert_eq!(r[0], rv(40));
    }

    #[test]
    fn wraparound_with_a_distinct_value_for_every_frame() {
        // ring of 64, 5000 frames, blocks of 1..=50 frames: the ring wraps ~80 times
        let (mut p, mut c) = pair(5000, 64);
        let (mut pos, mut k) = (0usize, 0usize);
        while pos < 5000 {
            fill(&mut p);
            let n = 1 + (k * 7) % 50;
            let got = check(&mut c, pos, n);
            assert_eq!(
                got,
                n.min(5000 - pos),
                "ring was refilled before every block"
            );
            pos += got;
            k += 1;
        }
        assert_eq!(c.underruns(), 0);
        assert_eq!(c.read_counter(), 5000);
    }

    #[test]
    fn full_ring_applies_back_pressure_and_never_overwrites_unread_frames() {
        let (mut p, mut c) = pair(500, 64);
        fill(&mut p);
        assert_eq!(c.write_counter(), 64, "producer stops at capacity");
        let before = c.write_counter();
        for _ in 0..10 {
            assert_eq!(p.step(), Step::Idle);
        }
        assert_eq!(c.write_counter(), before, "a full ring takes nothing more");
        // consume 10: exactly 10 more may be written, and the 54 unread frames are untouched
        assert_eq!(check(&mut c, 0, 10), 10);
        fill(&mut p);
        assert_eq!(c.write_counter(), 74);
        assert_eq!(
            check(&mut c, 10, 54),
            54,
            "frames 10..64 still hold their original values"
        );
        assert_eq!(check(&mut c, 64, 10), 10, "and the 10 new ones follow");
        // the invariant holds at every step of a long run with an irregular consumer
        let (mut p, mut c) = pair(20_000, 128);
        let mut pos = 0usize;
        let mut i = 0usize;
        while pos < 20_000 {
            p.step();
            assert!(c.write_counter() - c.read_counter() <= 128, "ring overfull");
            if i.is_multiple_of(3) {
                // the consumer is slower than the producer here; a block it cannot fully serve underruns (values are
                // still checked), and time moves on either way
                let n = 33.min(20_000 - pos);
                check(&mut c, pos, n);
                pos += n;
            }
            i += 1;
            assert!(i < 5_000_000, "stuck");
        }
    }

    #[test]
    fn seek_discards_every_stale_frame() {
        let (mut p, mut c) = pair(20_000, 64);
        fill(&mut p);
        assert_eq!(check(&mut c, 0, 10), 10);
        // jump: the first block after the request is silence (the producer has not answered yet)
        assert_eq!(check(&mut c, 5000, 8), 0);
        assert_eq!(c.underruns(), 1);
        fill(&mut p);
        // time has passed by one block; frames 5000..5008 are late and dropped, 5008.. play
        assert_eq!(check(&mut c, 5008, 8), 8);
        assert_eq!(check(&mut c, 5016, 30), 30);
    }

    #[test]
    fn chunk_read_while_a_seek_arrives_is_never_published() {
        struct Hook {
            inner: Ramp,
            cell: Arc<Mutex<Option<StreamConsumer>>>,
            fired: bool,
        }
        impl FrameSource for Hook {
            fn frames(&self) -> usize {
                self.inner.frames
            }
            fn sample_rate(&self) -> u32 {
                48000
            }
            fn read(&mut self, s: usize, l: &mut [f32], r: &mut [f32]) -> Result<usize, String> {
                let n = self.inner.read(s, l, r)?;
                if s >= 64 && !self.fired {
                    self.fired = true;
                    // the audio thread asks for a new position while this chunk is being read
                    self.cell.lock().unwrap().as_mut().unwrap().park(9000);
                }
                Ok(n)
            }
        }
        let cell = Arc::new(Mutex::new(None));
        let hook = Hook {
            inner: Ramp { frames: 20_000 },
            cell: Arc::clone(&cell),
            fired: false,
        };
        let (mut p, c) = channel(Box::new(hook), 0, 64);
        *cell.lock().unwrap() = Some(c);
        // 1. frames 0..64 are read and published
        assert_eq!(p.step(), Step::Progress);
        assert_eq!(cell.lock().unwrap().as_ref().unwrap().write_counter(), 64);
        // the consumer drains them, so the producer will read the next chunk (64..128) ...
        assert_eq!(check(cell.lock().unwrap().as_mut().unwrap(), 0, 64), 64);
        // 2. ... and while that chunk is being read the audio thread asks for position 9000 (the hook does it)
        assert_eq!(p.step(), Step::Progress);
        assert!(
            cell.lock().unwrap().as_ref().unwrap().write_counter() == 64,
            "the stale chunk 64..128 must not be published"
        );
        // 3. the producer acknowledges the seek, 4. then publishes from 9000
        assert_eq!(p.step(), Step::Progress);
        assert_eq!(p.step(), Step::Progress);
        let mut guard = cell.lock().unwrap();
        let c = guard.as_mut().unwrap();
        assert_eq!(c.write_counter(), 128);
        // the new position plays correct values from its first frame; nothing from before 9000 ever shows
        assert_eq!(check(c, 9000, 40), 40);
        assert_eq!(c.underruns(), 0);
    }

    #[test]
    fn the_pool_skips_a_stream_until_it_has_room_for_a_chunk_but_never_a_seek_or_the_end() {
        // ring of 64 (half: 32 frames), 500 frames
        let (mut p, mut c) = pair(500, 64);
        assert!(p.wants_service(), "nothing buffered yet");
        fill(&mut p);
        assert!(!p.wants_service(), "a full ring needs nothing");
        assert_eq!(check(&mut c, 0, 10), 10);
        assert!(
            !p.wants_service(),
            "10 free frames are less than half the ring"
        );
        assert_eq!(check(&mut c, 10, 22), 22);
        assert!(p.wants_service(), "32 free frames: worth a pass");
        fill(&mut p);
        c.park(300);
        assert!(p.wants_service(), "a seek is answered at once");
        fill(&mut p);
        // the tail of the file: what is left is less than a chunk, so a little room is enough
        c.park(490);
        fill(&mut p);
        assert!(!p.wants_service(), "end of file reached and flagged");
        assert!(c.at_eof());
    }

    #[test]
    fn eof_and_partial_final_block() {
        let (mut p, mut c) = pair(100, 64);
        let mut pos = 0;
        let mut blocks = vec![];
        while pos < 100 {
            fill(&mut p);
            let got = check(&mut c, pos, 30);
            blocks.push(got);
            pos += got;
        }
        assert_eq!(
            blocks,
            vec![30, 30, 30, 10],
            "the final block is clipped to the file, not padded or wrapped"
        );
        fill(&mut p);
        assert!(c.at_eof());
        assert_eq!(check(&mut c, 100, 16), 0, "nothing beyond the end");
        assert_eq!(c.underruns(), 0, "the end of the file is not an underrun");
    }

    #[test]
    fn underrun_keeps_the_timeline_late_frames_are_dropped_not_delayed() {
        let (mut p, mut c) = pair(1000, 256);
        assert_eq!(check(&mut c, 0, 50), 0, "nothing produced yet");
        assert_eq!(c.underruns(), 1);
        fill(&mut p);
        // the data for 0..256 arrives late; the next block starts at 50 and must carry frames 50.., not frames 0..
        assert_eq!(check(&mut c, 50, 50), 50);
        // a partial block: only 156 frames are left in the ring
        assert_eq!(check(&mut c, 100, 156), 156);
        assert_eq!(check(&mut c, 256, 40), 0, "ring is empty again");
        assert_eq!(c.underruns(), 2);
        fill(&mut p);
        assert_eq!(check(&mut c, 296, 40), 40);
    }

    #[test]
    fn park_prefetches_so_the_first_block_after_a_jump_does_not_underrun() {
        let (mut p, mut c) = pair(50_000, 256);
        fill(&mut p);
        c.park(30_000);
        fill(&mut p);
        c.park(30_000); // idempotent
        assert_eq!(check(&mut c, 30_000, 100), 100);
        assert_eq!(c.underruns(), 0);
    }

    #[test]
    fn mix_block_adds_and_leaves_missing_frames_untouched() {
        let (mut p, mut c) = pair(100, 64);
        fill(&mut p);
        let (mut l, mut r) = (vec![1.0; 80], vec![2.0; 80]);
        assert_eq!(c.mix_block(0, &mut l, &mut r), 64);
        assert_eq!(l[5], 1.0 + lv(5));
        assert_eq!(r[63], 2.0 + rv(63));
        assert_eq!((l[64], r[64]), (1.0, 2.0));
    }

    #[test]
    fn an_io_error_stops_the_stream_without_inventing_audio() {
        struct Broken(usize);
        impl FrameSource for Broken {
            fn frames(&self) -> usize {
                1000
            }
            fn sample_rate(&self) -> u32 {
                48000
            }
            fn read(&mut self, s: usize, l: &mut [f32], r: &mut [f32]) -> Result<usize, String> {
                if s >= self.0 {
                    return Err("disk unplugged".into());
                }
                let n = l.len().min(r.len()).min(self.0 - s);
                Ramp { frames: 1000 }.read(s, &mut l[..n], &mut r[..n])
            }
        }
        let (mut p, mut c) = channel(Box::new(Broken(100)), 0, 256);
        fill(&mut p);
        assert!(c.failed());
        assert_eq!(c.error().as_deref(), Some("disk unplugged"));
        assert_eq!(check(&mut c, 0, 100), 100, "what was read is still good");
        assert_eq!(check(&mut c, 100, 50), 0, "afterwards: silence, flagged");
        assert!(c.underruns() >= 1);
    }

    #[test]
    fn a_file_shorter_than_its_header_fails_instead_of_looping_or_padding() {
        struct Short;
        impl FrameSource for Short {
            fn frames(&self) -> usize {
                1000
            }
            fn sample_rate(&self) -> u32 {
                48000
            }
            fn read(&mut self, s: usize, l: &mut [f32], r: &mut [f32]) -> Result<usize, String> {
                let n = l.len().min(r.len()).min(300usize.saturating_sub(s));
                Ramp { frames: 300 }.read(s, &mut l[..n], &mut r[..n])
            }
        }
        let (mut p, mut c) = channel(Box::new(Short), 0, 256);
        let mut pos = 0;
        for _ in 0..20 {
            fill(&mut p);
            pos += check(&mut c, pos, 100);
            if pos >= 300 {
                break;
            }
        }
        assert!(c.failed());
        assert!(c.error().unwrap().contains("ended"));
    }

    #[test]
    fn a_short_jump_forward_skips_buffered_frames_and_a_long_or_backward_jump_seeks() {
        let (mut p, mut c) = pair(5000, 256);
        fill(&mut p);
        assert_eq!(check(&mut c, 0, 50), 50);
        let e = c.epoch;
        assert_eq!(check(&mut c, 120, 50), 50, "70 frames ahead, all buffered");
        assert_eq!(c.epoch, e, "no seek");
        assert_eq!(c.underruns(), 0);
        // 128 = capacity / 2 is the limit; beyond it, or backwards, the stream restarts
        let (mut l, mut r) = (vec![0.0; 10], vec![0.0; 10]);
        c.read_block(170 + 129, &mut l, &mut r);
        assert_eq!(c.epoch, e + 1, "a long jump seeks");
        let e2 = c.epoch;
        c.read_block(100, &mut l, &mut r);
        assert_eq!(c.epoch, e2 + 1, "a jump backwards seeks");
    }

    // ── loop wrap ────────────────────────────────────────────────────────────

    /// Play source frames `[to, from)` over and over in blocks of `block` frames split at the wrap point, the way the
    /// transport does, checking every frame against its source position.
    fn play_loop(
        p: &mut StreamProducer,
        c: &mut StreamConsumer,
        from: usize,
        to: usize,
        block: usize,
        passes: usize,
    ) {
        let mut pos = to;
        let mut played = 0;
        while played < passes * (from - to) {
            fill(p);
            let n = block.min(from - pos);
            assert_eq!(
                check(c, pos, n),
                n,
                "underrun at source frame {pos} (pass {})",
                played / (from - to)
            );
            pos += n;
            played += n;
            if pos == from {
                pos = to;
            }
        }
    }

    #[test]
    fn a_loop_wraps_seamlessly_with_every_frame_correct_and_no_seek_or_underrun() {
        let (mut p, mut c) = pair(1000, 64);
        c.park(200);
        c.set_wrap(Some((700, 200)));
        let seeks_before = c.epoch;
        play_loop(&mut p, &mut c, 700, 200, 37, 12);
        assert_eq!(
            c.epoch, seeks_before,
            "wrapping is a continuation, not a seek"
        );
        assert_eq!(c.underruns(), 0);
    }

    #[test]
    fn a_block_that_would_cross_the_wrap_point_is_clipped_never_misplayed() {
        let (mut p, mut c) = pair(1000, 512);
        c.park(600);
        c.set_wrap(Some((700, 200)));
        fill(&mut p);
        let (mut l, mut r) = (vec![9.0; 150], vec![9.0; 150]);
        // asks for 600..750, but the ring's frame after 699 is 200: only 100 frames are valid, the rest silent
        assert_eq!(c.read_block(600, &mut l, &mut r), 100);
        for i in 0..100 {
            assert_eq!((l[i], r[i]), (lv(600 + i), rv(600 + i)));
        }
        assert!(
            l[100..].iter().chain(r[100..].iter()).all(|x| *x == 0.0),
            "nothing from beyond the wrap is played"
        );
        // the next block starts where the loop continues
        assert_eq!(check(&mut c, 200, 50), 50);
        assert_eq!(c.underruns(), 0);
    }

    #[test]
    fn changing_or_removing_the_wrap_restarts_cleanly_and_ignores_invalid_ones() {
        let (mut p, mut c) = pair(1000, 64);
        c.set_wrap(Some((500, 100)));
        let e = c.epoch;
        c.set_wrap(Some((500, 100)));
        assert_eq!(c.epoch, e, "same wrap: nothing happens");
        c.set_wrap(Some((500, 500))); // to == from, and
        c.set_wrap(Some((500, 600))); // to > from, and
        c.set_wrap(Some((5000, 100))); // from beyond the file: all ignored
        assert_eq!(c.wrap, Some((500, 100)), "invalid wraps change nothing");
        assert_eq!(c.epoch, e, "and do not restart the stream");
        c.set_wrap(None);
        fill(&mut p);
        fill(&mut p);
        // no wrap any more: the stream runs on past 500 in source order
        let mut pos = 0;
        while pos < 800 {
            fill(&mut p);
            let got = check(&mut c, pos, 50);
            assert_eq!(got, 50);
            pos += 50;
        }
    }

    #[test]
    fn threaded_loop_survives_many_wraps_without_underrun() {
        let mut c = StreamConsumer::spawn_with(Box::new(Ramp { frames: 50_000 }), 10_000, 512, 0);
        c.set_wrap(Some((30_000, 10_000)));
        let deadline = Instant::now() + Duration::from_secs(30);
        let (from, to, block) = (30_000usize, 10_000usize, 128usize);
        let mut pos = to;
        for _ in 0..(5 * (from - to) / block) {
            assert!(
                c.wait_buffered(block, Duration::from_secs(5)) || c.ready(block),
                "stalled at {pos}"
            );
            let n = block.min(from - pos);
            assert_eq!(check(&mut c, pos, n), n);
            pos += n;
            if pos == from {
                pos = to;
            }
            assert!(Instant::now() < deadline);
        }
        assert!(c.shutdown());
    }

    // ── real worker thread ───────────────────────────────────────────────────

    #[test]
    fn threaded_stream_delivers_every_frame_exactly_once_in_order() {
        let total = 300_000;
        let mut c = StreamConsumer::spawn_with(Box::new(Ramp { frames: total }), 0, 512, 256);
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut pos = 0;
        let mut k = 0usize;
        while pos < total {
            let n = 1 + (k * 13) % 200;
            let want = n.min(total - pos);
            // a real-time callback is paced by the clock; here we wait until the block is buffered
            assert!(
                c.wait_buffered(want, Duration::from_secs(5)),
                "stalled at {pos}"
            );
            assert_eq!(check(&mut c, pos, n), want);
            pos += want;
            k += 1;
            assert!(Instant::now() < deadline);
        }
        assert_eq!(c.underruns(), 0);
        assert!(c.shutdown());
    }

    #[test]
    fn threaded_stream_with_a_slow_source_underruns_but_never_plays_wrong_audio() {
        struct Slow(Ramp);
        impl FrameSource for Slow {
            fn frames(&self) -> usize {
                self.0.frames
            }
            fn sample_rate(&self) -> u32 {
                48000
            }
            fn read(&mut self, s: usize, l: &mut [f32], r: &mut [f32]) -> Result<usize, String> {
                std::thread::sleep(Duration::from_micros(300));
                self.0.read(s, l, r)
            }
        }
        let total = 40_000;
        let mut c = StreamConsumer::spawn_with(Box::new(Slow(Ramp { frames: total })), 0, 512, 0);
        let mut pos = 0;
        let mut delivered = 0;
        while pos < total {
            delivered += check(&mut c, pos, 256);
            pos += 256;
            std::thread::sleep(Duration::from_micros(100));
        }
        assert!(
            c.underruns() > 0,
            "a source slower than playback must underrun"
        );
        assert!(delivered < total, "late frames are dropped, not replayed");
        assert!(c.shutdown());
    }

    #[test]
    fn threaded_seek_storm_never_contaminates_the_new_position() {
        let total = 400_000;
        let mut c = StreamConsumer::spawn_with(Box::new(Ramp { frames: total }), 0, 1024, 0);
        let mut rng = 0x1234_5678u32;
        let mut next = |m: usize| {
            rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (rng >> 8) as usize % m
        };
        let mut pos = 0usize;
        let mut good_blocks = 0;
        let deadline = Instant::now() + Duration::from_secs(60);
        for call in 0..6000 {
            if call % 7 == 0 {
                pos = next(total - 300); // jump somewhere else mid-stream
            }
            let got = check(&mut c, pos, 64);
            if got > 0 {
                good_blocks += 1;
            }
            pos = (pos + 64).min(total - 300);
            std::thread::sleep(Duration::from_micros(150));
            assert!(Instant::now() < deadline);
        }
        assert!(
            good_blocks > 100,
            "streaming must make progress between jumps ({good_blocks})"
        );
        assert!(c.shutdown());
    }

    #[test]
    fn dropping_the_consumer_stops_the_worker() {
        let c = StreamConsumer::spawn_with(Box::new(Ramp { frames: 100_000 }), 0, 256, 128);
        assert!(c.shutdown(), "worker joined cleanly");
        // Drop without shutdown also ends the thread (observed through the Arc count going back to 1)
        let (p, c2) = channel(Box::new(Ramp { frames: 10 }), 0, 16);
        let weak = Arc::downgrade(&c2.sh);
        let mut p = p;
        let t = std::thread::spawn(move || {
            while p.step() != Step::Done {
                std::thread::sleep(Duration::from_micros(100));
            }
        });
        drop(c2);
        t.join().unwrap();
        assert!(
            weak.upgrade().is_none(),
            "no handle outlives the consumer and its worker"
        );
    }

    // ── assets / provider ────────────────────────────────────────────────────

    fn tmp(name: &str) -> PathBuf {
        use std::sync::atomic::AtomicU32;
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!(
            "yamaar-stream-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d.join(name)
    }

    fn write_wav(path: &Path, frames: usize, rate: u32) -> AudioBuffer {
        let mut b = AudioBuffer::new(rate, 2, frames);
        for f in 0..frames {
            b.channels[0][f] = ((f % 4001) as f32 - 2000.0) / 2100.0;
            b.channels[1][f] = ((f % 3001) as f32 - 1500.0) / 1600.0;
        }
        let bytes =
            yamaar_media::wav::write(&b, yamaar_media::SampleFormat::Float32, None).unwrap();
        std::fs::write(path, bytes).unwrap();
        b
    }

    #[test]
    fn a_wav_file_streams_from_disk_bit_exactly_and_seeks() {
        let path = tmp("long.wav");
        let reference = write_wav(&path, 200_000, 48000);
        let asset = StreamAsset::probe(&path).unwrap();
        assert_eq!((asset.frames(), asset.sample_rate()), (200_000, 48000));
        let mut c = asset.open(0).unwrap();
        let mut pos = 0;
        for target in [0usize, 150_000, 12_345, 199_900] {
            if target != pos {
                c.park(target);
                pos = target;
                assert!(c.wait_buffered(100.min(200_000 - pos), Duration::from_secs(5)));
            }
            let n = 100.min(200_000 - pos);
            let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
            assert_eq!(c.read_block(pos, &mut l, &mut r), n);
            assert_eq!(l, &reference.channels[0][pos..pos + n]);
            assert_eq!(r, &reference.channels[1][pos..pos + n]);
            pos += n;
        }
        assert!(c.shutdown());
    }

    #[test]
    fn missing_or_changed_files_are_reported_not_hidden() {
        assert!(StreamAsset::probe(&tmp("nope.wav")).is_err());
        let path = tmp("c.wav");
        write_wav(&path, 1000, 48000);
        let asset = StreamAsset::probe(&path).unwrap();
        write_wav(&path, 500, 48000); // replaced behind our back
        let err = asset.open(0).err().unwrap();
        assert!(err.contains("changed on disk"), "{err}");
        std::fs::remove_file(&path).unwrap();
        assert!(asset.open(0).is_err());
    }

    #[test]
    fn provider_routes_short_to_memory_and_long_to_disk_and_still_serves_the_offline_path() {
        let path = tmp("p.wav");
        let reference = write_wav(&path, 3000, 48000);
        let mut s = StreamingSources::new();
        s.insert("mem", AudioBuffer::new(48000, 2, 10));
        s.insert_stream("disk", StreamAsset::probe(&path).unwrap());
        assert!(s.contains("mem") && s.contains("disk") && !s.contains("x"));
        assert!(s.is_streamed("disk") && !s.is_streamed("mem"));
        assert!(s.stream_asset("mem").is_none());
        assert!(s.stream_asset("disk").is_some());
        // contains() / stream_asset() decoded nothing; audio() decodes on demand for the offline renderer
        assert_eq!(s.audio("disk").unwrap().channels, reference.channels);
        assert_eq!(s.shared("disk").unwrap().frames(), 3000);
        assert!(s.audio("missing").is_none());
    }
}
