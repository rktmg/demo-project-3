//! The fixed layout of the block shared by the application and one plug-in audio worker (CP09f). Safe code over
//! [`Mapping`]. Everything the other side may not trust (counts, frames) is checked when read.
//!
//! * A ring of `slots` chunk slots. The host fills slot `seq % slots` and publishes by `HEAD = seq + 1` (Release); the worker
//!   processes the slot in place and publishes `DONE = seq + 1`; the host collects it. At most `slots` chunks are in flight.
//! * Host -> worker control: one command mailbox (`CMD`, `CMD_SEQ`, answered by `ACK_SEQ` / `RESULT`), control thread only.
//! * Worker -> host: plug-in edits (a small ring), restart flags, counters, latency / tail / sounding notes, a heartbeat.
//! * A blob area carries the parameter list, plug-in state and error text (control thread only).
use crate::map::Mapping;
use std::io;
use std::path::Path;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release, SeqCst};
use std::sync::Arc;

pub const MAGIC: u32 = 0x5941_5331; // "YAS1"
pub const VERSION: u32 = 5;
/// MIDI events a plug-in in the worker can hand back per block (more are counted in `W_OUT_DROPPED`, never grown).
pub const OUT_EVENT_CAP: usize = 256;
pub const BLOB_BYTES: usize = 1 << 20;
pub const EDIT_RECORDS: usize = 256;

// header words (u32 index)
pub const W_MAGIC: usize = 0;
pub const W_VERSION: usize = 1;
pub const W_SLOTS: usize = 2;
pub const W_FRAMES: usize = 3;
pub const W_EVENTS: usize = 4;
pub const W_POINTS: usize = 5;
pub const W_STATE: usize = 7;
pub const W_STOP: usize = 8;
pub const W_HEAD: usize = 9;
pub const W_DONE: usize = 10;
pub const W_LATENCY: usize = 11;
pub const W_TAIL: usize = 12;
pub const W_SOUNDING: usize = 13;
pub const W_PROBLEMS: usize = 14;
pub const W_DROPPED: usize = 15;
pub const W_UNMAPPED: usize = 16;
pub const W_CMD: usize = 17;
pub const W_CMD_SEQ: usize = 18;
pub const W_ACK_SEQ: usize = 19;
pub const W_RESULT: usize = 20;
pub const W_BLOB_LEN: usize = 21;
pub const W_PID: usize = 22;
pub const W_RESTART: usize = 23;
pub const W_CMD_ARG: usize = 24;
pub const W_EDIT_HEAD: usize = 25;
pub const W_EDIT_TAIL: usize = 26;
/// 1 while the worker has the plug-in's editor window open (CP09i).
pub const W_EDITOR: usize = 27;
/// Total size in bytes of a plug-in state that does not fit the blob and travels in chunks (CP09p).
pub const W_BLOB_TOTAL: usize = 28;
/// Worker: MIDI output events that did not fit `OUT_EVENT_CAP` (a running count the host reads the difference of).
pub const W_OUT_DROPPED: usize = 29;
/// Doorbell (CP09q): the host adds one after it publishes a block or posts a command; the worker sleeps on it (futex) while
/// there is nothing to do. `W_WAITING` is 1 while the worker is (about to be) asleep, so the host only makes the wake call
/// when someone can be asleep.
pub const W_BELL: usize = 30;
pub const W_WAITING: usize = 31;
/// Worker: channels of the plug-in's active side-chain input (0 = none), written before `STATE_READY`.
pub const W_KEY_CHANNELS: usize = 32;
/// Worker: 1 when the plug-in has a side-chain input (active or not).
pub const W_KEY_CAPABLE: usize = 33;
/// Worker: the build identity of the worker program (`yamaar_plugin_sandbox::build_id::WORKER_BUILD_ID`, low word here, high
/// word next), written before it touches a plug-in.
pub const W_WORKER_BUILD: usize = 34;
/// Host: the build identity the host expects (low, high), written before the worker is started. A worker from another build
/// says so and leaves **without loading the plug-in**.
pub const W_HOST_BUILD: usize = 36;
/// Worker: how often it had to hand parameter values to the plug-in itself to get them into a saved state (one frame of
/// silence each; 0 while blocks are flowing).
pub const W_FLUSHES: usize = 38;
/// Words 0..`WORDS_END` are the u32 header; the u64 words below start at `B_WORKER_BEAT` and must never overlap them
/// (`the_u32_words_and_the_u64_words_do_not_overlap` checks it).
pub const WORDS_END: usize = 64;
/// u64 words (byte offsets), clear of the u32 words above.
pub const B_WORKER_BEAT: usize = WORDS_END * 4;
pub const B_HOST_BEAT: usize = B_WORKER_BEAT + 8;

/// `W_STATE` values.
pub const STATE_STARTING: u32 = 0;
pub const STATE_READY: u32 = 1;
pub const STATE_FAILED: u32 = 2;
pub const STATE_EXITED: u32 = 3;

/// Commands (`W_CMD`).
pub const CMD_NONE: u32 = 0;
pub const CMD_SAVE_STATE: u32 = 1;
pub const CMD_LOAD_STATE: u32 = 2;
pub const CMD_RESET: u32 = 3;
pub const CMD_REFRESH_LATENCY: u32 = 4;
pub const CMD_GET_PARAM: u32 = 5;
/// Open the editor window; the blob holds the window title (CP09i).
pub const CMD_EDITOR_OPEN: u32 = 6;
pub const CMD_EDITOR_CLOSE: u32 = 7;
/// Tell the plug-in's edit controller a parameter value (arg = parameter id, blob = f64 bits, little endian), so that its
/// editor and `CMD_GET_PARAM` agree with what the host sent to the processor (CP09j).
pub const CMD_SET_PARAM: u32 = 8;
/// A state larger than the blob (CP09p). Save: `CMD_SAVE_STATE` puts the first `BLOB_BYTES` in the blob and the total in
/// `W_BLOB_TOTAL`; `CMD_STATE_CHUNK_GET` (arg = byte offset) then puts the next chunk in the blob. Load: `CMD_STATE_CHUNK_PUT`
/// (arg = byte offset, blob = chunk, offset 0 starts anew) once per chunk, then `CMD_STATE_COMMIT` with the total in `W_BLOB_TOTAL`.
pub const CMD_STATE_CHUNK_GET: u32 = 9;
pub const CMD_STATE_CHUNK_PUT: u32 = 10;
pub const CMD_STATE_COMMIT: u32 = 11;
/// The plug-in's text for a parameter value (CP09q): `arg` = parameter id, blob = the value as f64 bits; the answer is the UTF-8
/// text in the blob (result 1 = the plug-in has none).
pub const CMD_VALUE_STRING: u32 = 12;
/// Largest state the link will move in chunks.
pub const MAX_STATE_BYTES: usize = 256 << 20;

const HEADER_BYTES: usize = 4096;
const SLOT_META: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    pub slots: u32,
    pub max_frames: u32,
    pub max_events: u32,
    pub max_points: u32,
}

impl Config {
    fn valid(&self) -> bool {
        (1..=64).contains(&self.slots)
            && (1..=1 << 16).contains(&self.max_frames)
            && self.max_events <= 4096
            && self.max_points <= 4096
    }
    fn slot_bytes(&self) -> usize {
        let raw = SLOT_META
            + 2 * 4 * self.max_frames as usize
            + 16 * self.max_events as usize
            + 16 * self.max_points as usize
            + 16 * OUT_EVENT_CAP
            + 2 * 4 * self.max_frames as usize; // the side-chain key (two channels)
        raw.div_ceil(64) * 64
    }
    fn edits_off(&self) -> usize {
        HEADER_BYTES + self.slots as usize * self.slot_bytes()
    }
    fn blob_off(&self) -> usize {
        self.edits_off() + EDIT_RECORDS * 16
    }
    /// Whole pages of the largest size in use (16 KiB, Apple Silicon): macOS rounds the size of a shared-memory object up to
    /// its page, and both sides insist on the exact size.
    pub fn total_bytes(&self) -> usize {
        (self.blob_off() + BLOB_BYTES).next_multiple_of(16 << 10)
    }
}

/// What the host puts in a slot besides the audio.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SlotMeta {
    pub frames: u32,
    pub playing: bool,
    pub tempo: f64,
    pub position: i64,
    /// Quarter notes from the start of the song to `position`; `None` = the song has one tempo, so it follows from the tempo.
    pub beat: Option<f64>,
    pub numerator: i32,
    pub denominator: i32,
    /// The transport stopped or jumped before this block: the worker clears the plug-in's processing state and releases held
    /// notes first. It travels with the audio, so the audio thread never waits for the worker to do it.
    pub reset: bool,
}

/// Clones share one mapping: the audio side and the control side of the host each hold one.
#[derive(Clone)]
pub struct Link {
    map: Arc<Mapping>,
    cfg: Config,
}

/// The words a side sleeps on.
const WAITED: [usize; 3] = [W_BELL, W_DONE, W_ACK_SEQ];

impl Link {
    fn ready(map: Arc<Mapping>, cfg: Config) -> Link {
        for w in WAITED {
            map.prepare_wait(w * 4);
        }
        Link { map, cfg }
    }
    pub fn create(path: &Path, cfg: Config) -> io::Result<Link> {
        if !cfg.valid() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "bad shared-memory configuration",
            ));
        }
        let map = Arc::new(Mapping::create(path, cfg.total_bytes())?);
        for (w, v) in [
            (W_VERSION, VERSION),
            (W_SLOTS, cfg.slots),
            (W_FRAMES, cfg.max_frames),
            (W_EVENTS, cfg.max_events),
            (W_POINTS, cfg.max_points),
        ] {
            map.u32_at(w * 4).store(v, Relaxed);
        }
        map.u32_at(W_MAGIC * 4).store(MAGIC, Release);
        Ok(Link::ready(map, cfg))
    }
    /// Maps the file and checks that the header describes a block of exactly the size of the file.
    pub fn open(path: &Path) -> io::Result<Link> {
        let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_string());
        let map = Arc::new(Mapping::open(path)?);
        if map.len() < HEADER_BYTES {
            return Err(bad("shared memory too small"));
        }
        if map.u32_at(W_MAGIC * 4).load(Acquire) != MAGIC
            || map.u32_at(W_VERSION * 4).load(Relaxed) != VERSION
        {
            return Err(bad("not a YamAar plug-in link (magic / version)"));
        }
        let cfg = Config {
            slots: map.u32_at(W_SLOTS * 4).load(Relaxed),
            max_frames: map.u32_at(W_FRAMES * 4).load(Relaxed),
            max_events: map.u32_at(W_EVENTS * 4).load(Relaxed),
            max_points: map.u32_at(W_POINTS * 4).load(Relaxed),
        };
        if !cfg.valid() || cfg.total_bytes() != map.len() {
            return Err(bad("the shared-memory header does not match the file size"));
        }
        Ok(Link::ready(map, cfg))
    }
    pub fn config(&self) -> Config {
        self.cfg
    }
    pub fn path(&self) -> &Path {
        self.map.path()
    }
    pub fn unlink(&self) {
        self.map.unlink();
    }
    pub fn word(&self, w: usize) -> &std::sync::atomic::AtomicU32 {
        self.map.u32_at(w * 4)
    }
    /// Host: tells a sleeping worker that there is something to do. One atomic add; the (non-blocking) wake call is made only
    /// when the worker said it may be asleep. Safe from the audio thread: it never waits.
    pub fn ring_bell(&self) {
        self.word(W_BELL).fetch_add(1, SeqCst);
        if self.word(W_WAITING).load(SeqCst) != 0 {
            self.map.futex_wake(W_BELL * 4);
        }
    }
    /// Worker: sleeps until the bell rings, at most `timeout`, unless it rang since `seen` (the value read BEFORE the work
    /// was looked for - so a bell that rang meanwhile is never missed). Always bounded.
    pub fn wait_bell(&self, seen: u32, timeout: std::time::Duration) {
        self.word(W_WAITING).store(1, SeqCst);
        if self.word(W_BELL).load(SeqCst) == seen {
            self.map.futex_wait(W_BELL * 4, seen, timeout);
        }
        self.word(W_WAITING).store(0, SeqCst);
    }
    /// Sleeps while word `w` still holds `expected`, at most `timeout` (see `Mapping::futex_wait`).
    pub fn wait_word(&self, w: usize, expected: u32, timeout: std::time::Duration) {
        self.map.futex_wait(w * 4, expected, timeout);
    }
    /// Wakes whoever sleeps on word `w`.
    pub fn wake_word(&self, w: usize) {
        self.map.futex_wake(w * 4);
    }
    /// A build identity (two words, low first).
    pub fn build(&self, w: usize) -> u64 {
        u64::from(self.word(w).load(Relaxed)) | u64::from(self.word(w + 1).load(Relaxed)) << 32
    }
    pub fn set_build(&self, w: usize, id: u64) {
        self.word(w).store(id as u32, Relaxed);
        self.word(w + 1).store((id >> 32) as u32, Relaxed);
    }
    pub fn worker_beat(&self) -> &std::sync::atomic::AtomicU64 {
        self.map.u64_at(B_WORKER_BEAT)
    }
    pub fn host_beat(&self) -> &std::sync::atomic::AtomicU64 {
        self.map.u64_at(B_HOST_BEAT)
    }

    fn slot_off(&self, seq: u32) -> usize {
        HEADER_BYTES + (seq % self.cfg.slots) as usize * self.cfg.slot_bytes()
    }
    fn audio_off(&self, seq: u32) -> usize {
        self.slot_off(seq) + SLOT_META
    }
    fn events_off(&self, seq: u32) -> usize {
        self.audio_off(seq) + 8 * self.cfg.max_frames as usize
    }
    fn points_off(&self, seq: u32) -> usize {
        self.events_off(seq) + 16 * self.cfg.max_events as usize
    }
    fn out_events_off(&self, seq: u32) -> usize {
        self.points_off(seq) + 16 * self.cfg.max_points as usize
    }

    fn key_off(&self, seq: u32) -> usize {
        self.out_events_off(seq) + 16 * OUT_EVENT_CAP
    }

    /// Host: puts the side-chain key (two channels) into slot `seq`, `frames` long; call after `write_slot`, before `publish`.
    /// A slot written without a key reads as "no key" (silence).
    pub fn write_key(&self, seq: u32, l: &[f32], r: &[f32]) {
        let n = l.len().min(r.len()).min(self.cfg.max_frames as usize);
        let k = self.key_off(seq);
        self.map.write_f32s(k, &l[..n]);
        self.map
            .write_f32s(k + 4 * self.cfg.max_frames as usize, &r[..n]);
        self.map
            .u32_at(self.slot_off(seq) + 52)
            .store(n as u32, Relaxed);
    }
    /// Worker: fills `l` / `r` with the key of slot `seq` and says whether the host sent one (frames it holds; 0 = none).
    pub fn read_key(&self, seq: u32, l: &mut [f32], r: &mut [f32]) -> usize {
        let n = (self.map.u32_at(self.slot_off(seq) + 52).load(Relaxed) as usize)
            .min(self.cfg.max_frames as usize)
            .min(l.len())
            .min(r.len());
        if n > 0 {
            let k = self.key_off(seq);
            self.map.read_f32s(k, &mut l[..n]);
            self.map
                .read_f32s(k + 4 * self.cfg.max_frames as usize, &mut r[..n]);
        }
        n
    }

    // ---- chunks ----
    /// Host: fills slot `seq`. `events` / `points` beyond the configured room are cut; returns how many of each were kept.
    /// Does not publish (see [`Link::publish`]).
    pub fn write_slot(
        &self,
        seq: u32,
        meta: &SlotMeta,
        l: &[f32],
        r: &[f32],
        events: &[[u32; 4]],
        points: &[(u32, u32, f64)],
    ) -> (usize, usize) {
        let n = (meta.frames as usize)
            .min(self.cfg.max_frames as usize)
            .min(l.len())
            .min(r.len());
        let ne = events.len().min(self.cfg.max_events as usize);
        let np = points.len().min(self.cfg.max_points as usize);
        let s = self.slot_off(seq);
        let m = &self.map;
        m.u32_at(s).store(n as u32, Relaxed);
        m.u32_at(s + 4).store(ne as u32, Relaxed);
        m.u32_at(s + 8).store(np as u32, Relaxed);
        m.u32_at(s + 12).store(0, Relaxed);
        m.u32_at(s + 48).store(0, Relaxed);
        m.u32_at(s + 52).store(0, Relaxed); // no key unless `write_key` follows
        m.u32_at(s + 16).store(meta.playing as u32, Relaxed);
        m.u32_at(s + 20).store(meta.numerator as u32, Relaxed);
        m.u32_at(s + 24).store(meta.denominator as u32, Relaxed);
        m.u32_at(s + 28).store(meta.reset as u32, Relaxed);
        m.u64_at(s + 32).store(meta.tempo.to_bits(), Relaxed);
        m.u64_at(s + 40).store(meta.position as u64, Relaxed);
        m.u64_at(s + 56)
            .store(meta.beat.unwrap_or(f64::NAN).to_bits(), Relaxed);
        let a = self.audio_off(seq);
        m.write_f32s(a, &l[..n]);
        m.write_f32s(a + 4 * self.cfg.max_frames as usize, &r[..n]);
        let e = self.events_off(seq);
        for (i, ev) in events[..ne].iter().enumerate() {
            for (k, w) in ev.iter().enumerate() {
                m.u32_at(e + i * 16 + k * 4).store(*w, Relaxed);
            }
        }
        let p = self.points_off(seq);
        for (i, (id, off, v)) in points[..np].iter().enumerate() {
            m.u32_at(p + i * 16).store(*id, Relaxed);
            m.u32_at(p + i * 16 + 4).store(*off, Relaxed);
            m.u64_at(p + i * 16 + 8).store(v.to_bits(), Relaxed);
        }
        (ne, np)
    }
    /// Host: makes chunks `..= seq` visible to the worker.
    pub fn publish(&self, seq: u32) {
        self.word(W_HEAD).store(seq.wrapping_add(1), Release);
        self.ring_bell();
    }
    /// Worker: the chunk's description. Counts are clamped to the configured room.
    pub fn read_meta(&self, seq: u32) -> (SlotMeta, usize, usize) {
        let s = self.slot_off(seq);
        let m = &self.map;
        let frames = m.u32_at(s).load(Relaxed).min(self.cfg.max_frames);
        let ne = (m.u32_at(s + 4).load(Relaxed)).min(self.cfg.max_events) as usize;
        let np = (m.u32_at(s + 8).load(Relaxed)).min(self.cfg.max_points) as usize;
        let meta = SlotMeta {
            frames,
            playing: m.u32_at(s + 16).load(Relaxed) != 0,
            numerator: m.u32_at(s + 20).load(Relaxed) as i32,
            denominator: m.u32_at(s + 24).load(Relaxed) as i32,
            tempo: f64::from_bits(m.u64_at(s + 32).load(Relaxed)),
            position: m.u64_at(s + 40).load(Relaxed) as i64,
            beat: Some(f64::from_bits(m.u64_at(s + 56).load(Relaxed))).filter(|b| b.is_finite()),
            reset: m.u32_at(s + 28).load(Relaxed) != 0,
        };
        (meta, ne, np)
    }
    pub fn read_audio(&self, seq: u32, l: &mut [f32], r: &mut [f32]) {
        let a = self.audio_off(seq);
        self.map.read_f32s(a, l);
        self.map.read_f32s(a + 4 * self.cfg.max_frames as usize, r);
    }
    pub fn write_audio(&self, seq: u32, l: &[f32], r: &[f32]) {
        let a = self.audio_off(seq);
        self.map.write_f32s(a, l);
        self.map.write_f32s(a + 4 * self.cfg.max_frames as usize, r);
    }
    pub fn read_event(&self, seq: u32, i: usize) -> [u32; 4] {
        if self.cfg.max_events == 0 {
            return [0; 4]; // no room for events in this block: there is nothing to read (and `max - 1` would underflow)
        }
        let e = self.events_off(seq) + i.min(self.cfg.max_events as usize - 1) * 16;
        std::array::from_fn(|k| self.map.u32_at(e + k * 4).load(Relaxed))
    }
    pub fn read_point(&self, seq: u32, i: usize) -> (u32, u32, f64) {
        if self.cfg.max_points == 0 {
            return (0, 0, 0.0);
        }
        let p = self.points_off(seq) + i.min(self.cfg.max_points as usize - 1) * 16;
        (
            self.map.u32_at(p).load(Relaxed),
            self.map.u32_at(p + 4).load(Relaxed),
            f64::from_bits(self.map.u64_at(p + 8).load(Relaxed)),
        )
    }
    /// Worker: the MIDI events the plug-in produced while processing slot `seq` (each `[offset, channel | tag << 8, a, b]`, the
    /// words of `MidiEvent::to_words`). Always call it - with an empty list too - so the count of an earlier use of the slot is
    /// replaced. Returns how many were kept (at most `OUT_EVENT_CAP`).
    pub fn write_out_events(&self, seq: u32, events: &[[u32; 4]]) -> usize {
        let n = events.len().min(OUT_EVENT_CAP);
        let o = self.out_events_off(seq);
        for (i, ev) in events[..n].iter().enumerate() {
            for (k, w) in ev.iter().enumerate() {
                self.map.u32_at(o + i * 16 + k * 4).store(*w, Relaxed);
            }
        }
        self.map
            .u32_at(self.slot_off(seq) + 48)
            .store(n as u32, Relaxed);
        n
    }
    /// Host: how many output events slot `seq` holds (clamped; the other process is not trusted).
    pub fn out_event_count(&self, seq: u32) -> usize {
        (self.map.u32_at(self.slot_off(seq) + 48).load(Relaxed) as usize).min(OUT_EVENT_CAP)
    }
    pub fn read_out_event(&self, seq: u32, i: usize) -> [u32; 4] {
        let o = self.out_events_off(seq) + i.min(OUT_EVENT_CAP - 1) * 16;
        std::array::from_fn(|k| self.map.u32_at(o + k * 4).load(Relaxed))
    }
    /// Worker: result flag of slot `seq` (0 = processed, 1 = the block was replaced by silence).
    pub fn set_status(&self, seq: u32, status: u32) {
        self.map
            .u32_at(self.slot_off(seq) + 12)
            .store(status, Relaxed);
    }
    pub fn status(&self, seq: u32) -> u32 {
        self.map.u32_at(self.slot_off(seq) + 12).load(Relaxed)
    }
    /// Worker: chunks `..= seq` are processed.
    pub fn complete(&self, seq: u32) {
        self.word(W_DONE).store(seq.wrapping_add(1), Release);
    }

    // ---- plug-in edits (worker -> host) ----
    /// Worker: queues one edit; `false` when the ring is full (the newest value of that parameter is simply lost).
    pub fn push_edit(&self, id: u32, v: f64) -> bool {
        let head = self.word(W_EDIT_HEAD).load(Relaxed);
        let tail = self.word(W_EDIT_TAIL).load(Acquire);
        if head.wrapping_sub(tail) as usize >= EDIT_RECORDS {
            return false;
        }
        let o = self.cfg.edits_off() + (head as usize % EDIT_RECORDS) * 16;
        self.map.u32_at(o).store(id, Relaxed);
        self.map.u64_at(o + 8).store(v.to_bits(), Relaxed);
        self.word(W_EDIT_HEAD).store(head.wrapping_add(1), Release);
        true
    }
    /// Worker: how many more edits fit now.
    pub fn edit_room(&self) -> usize {
        let head = self.word(W_EDIT_HEAD).load(Relaxed);
        let used = head.wrapping_sub(self.word(W_EDIT_TAIL).load(Acquire)) as usize;
        EDIT_RECORDS.saturating_sub(used)
    }
    pub fn pop_edit(&self) -> Option<(u32, f64)> {
        let tail = self.word(W_EDIT_TAIL).load(Relaxed);
        let head = self.word(W_EDIT_HEAD).load(Acquire);
        if tail == head {
            return None;
        }
        let o = self.cfg.edits_off() + (tail as usize % EDIT_RECORDS) * 16;
        let r = (
            self.map.u32_at(o).load(Relaxed),
            f64::from_bits(self.map.u64_at(o + 8).load(Relaxed)),
        );
        self.word(W_EDIT_TAIL).store(tail.wrapping_add(1), Release);
        Some(r)
    }

    // ---- blob ----
    /// `false` when `data` does not fit.
    pub fn write_blob(&self, data: &[u8]) -> bool {
        if data.len() > BLOB_BYTES {
            return false;
        }
        self.map.write_bytes(self.cfg.blob_off(), data);
        self.word(W_BLOB_LEN).store(data.len() as u32, Release);
        true
    }
    pub fn read_blob(&self) -> Vec<u8> {
        let n = (self.word(W_BLOB_LEN).load(Acquire) as usize).min(BLOB_BYTES);
        let mut v = vec![0u8; n];
        self.map.read_bytes(self.cfg.blob_off(), &mut v);
        v
    }
}
