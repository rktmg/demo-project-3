//! CP09f: a plug-in that runs in a separate worker process (`yamaar-plugin-worker audio ...`), reached through the
//! shared-memory link of `yamaar-shm`. Implements [`PluginProcessor`], so nothing above the trait changes.
//!
//! Two halves share one worker:
//! * [`RemoteProcessor`], the **audio half**, belongs to whoever processes. `process` writes the block into a slot of the ring,
//!   publishes it, collects what the worker finished and takes its output from a FIFO that starts with `delay` frames of
//!   silence. It never waits. The delay is constant and is part of [`PluginProcessor::latency`], so delay compensation lines
//!   the plug-in up with the other tracks.
//! * [`RemoteControl`], the **control half**, holds the process, the command mailbox and the last saved state behind its own
//!   lock. Reading a parameter, saving the state or opening the editor therefore never takes the instance away from the
//!   audio thread. A [`RemoteHandle`] is the control half seen as a `PluginProcessor`.
//!
//! * If the worker is late the missing frames are silence and `underruns` counts them; if the ring is full the block is not sent
//!   (silence takes its place in the stream, `saturated` counts it, waiting parameter values stay waiting); if the worker is
//!   gone the block is silence and `Err`. There is NO fallback to processing in this process.
//! * Commands have a time limit; a worker that does not answer is ended and marked lost. `poll_health` (control thread)
//!   detects an exited or wedged worker.
//! * `restart` starts a new worker and restores the last known state and the parameter values that changed after it.
//! * **Offline** (`RemoteSettings::offline`): no delay; `process` waits for the worker's block, for at most `block_timeout` and
//!   not after `cancel` says stop. It runs on a render thread, never on the audio thread. A worker that is lost stays lost for
//!   that render.
//!
//! Crash isolation only: the worker runs with the user's rights and is NOT a security sandbox. Safe code only.
use crate::processor::{droplog, BackendStats, PluginProcessor};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release, SeqCst};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use yamaar_engine::ParamPoint;
use yamaar_plugin_host::midi::{MidiEvent, MidiKind};
use yamaar_plugin_host::state::PluginState;
use yamaar_plugin_host::vst3::abi::{tuid_hex, Tuid};
use yamaar_plugin_host::vst3::params::{ParamBridge, ParamHandle, ParameterDesc};
use yamaar_plugin_host::vst3::process::Transport;
use yamaar_plugin_sandbox::build_id::{mismatch, BUILD_BOTH, WORKER_BUILD_ID};
use yamaar_shm::link::*;

const SLOTS: u32 = 8;
const MAX_EVENTS: u32 = 1024;
const MAX_POINTS: u32 = 512;
/// A render hands over everything the engine can produce for one block.
const OFFLINE_EVENTS: u32 = 4096;
const OFFLINE_POINTS: u32 = 4096;

/// Asked by a render that waits: should it give up?
pub type CancelCheck = Arc<dyn Fn() -> bool + Send + Sync>;

#[derive(Clone)]
pub struct RemoteSettings {
    pub worker: PathBuf,
    pub bundle: PathBuf,
    pub class_id: Tuid,
    pub sample_rate: u32,
    /// Largest block `process` is called with.
    pub max_block: u32,
    /// The constant pipeline delay in frames (reported as latency). At least `max_block` is advisable. 0 offline.
    pub delay: u32,
    pub start_timeout: Duration,
    pub command_timeout: Duration,
    /// For the commands in which a plug-in may load samples or build a window: state and editor.
    pub long_command_timeout: Duration,
    /// A worker whose heartbeat has not moved for this long is wedged.
    pub hang_timeout: Duration,
    /// Ask the worker to activate the plug-in's side-chain input (the key travels in each chunk).
    pub sidechain: bool,
    /// A render: the plug-in is told so and every block is waited for.
    pub offline: bool,
    /// Offline: longest time one block may take before the plug-in counts as hung.
    pub block_timeout: Duration,
    /// Offline: ends the wait (and the worker) early.
    pub cancel: Option<CancelCheck>,
}

impl RemoteSettings {
    pub fn new(
        worker: PathBuf,
        bundle: PathBuf,
        class_id: Tuid,
        sample_rate: u32,
        max_block: u32,
    ) -> RemoteSettings {
        RemoteSettings {
            worker,
            bundle,
            class_id,
            sample_rate,
            max_block,
            delay: max_block,
            start_timeout: Duration::from_secs(20),
            command_timeout: Duration::from_secs(3),
            long_command_timeout: Duration::from_secs(20),
            hang_timeout: Duration::from_secs(2),
            sidechain: false,
            offline: false,
            block_timeout: Duration::from_secs(20),
            cancel: None,
        }
    }
    pub fn with_sidechain(mut self, on: bool) -> RemoteSettings {
        self.sidechain = on;
        self
    }
    /// For a render: no pipeline delay, every block waited for.
    pub fn for_render(mut self, block_timeout: Duration, cancel: Option<CancelCheck>) -> Self {
        self.offline = true;
        self.delay = 0;
        self.block_timeout = block_timeout;
        self.cancel = cancel;
        self
    }
    fn cancelled(&self) -> bool {
        self.cancel.as_ref().is_some_and(|c| c())
    }
}

/// Why a worker could not be brought to run a plug-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartError {
    /// The worker program itself is the problem (missing, not startable, another build): no plug-in can run.
    Worker(String),
    /// The plug-in took the worker down or never finished loading: the plug-in is a suspect.
    Plugin(String),
    /// The plug-in answered that it cannot be used this way. Nothing crashed.
    Refused(String),
    Cancelled,
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::Worker(s) | StartError::Plugin(s) | StartError::Refused(s) => {
                f.write_str(s)
            }
            StartError::Cancelled => f.write_str(CANCELLED),
        }
    }
}

const CANCELLED: &str = "the render was cancelled";

static COUNTER: AtomicU32 = AtomicU32::new(0);

fn shm_path() -> PathBuf {
    let dir = if std::path::Path::new("/dev/shm").is_dir() {
        PathBuf::from("/dev/shm")
    } else {
        std::env::temp_dir()
    };
    let n = COUNTER.fetch_add(1, Relaxed);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    dir.join(format!("yamaar-link-{}-{n}-{t:x}", std::process::id()))
}

struct Fifo {
    l: Vec<f32>,
    r: Vec<f32>,
    rd: usize,
    len: usize,
}

impl Fifo {
    fn new(cap: usize, silence: usize) -> Fifo {
        Fifo {
            l: vec![0.0; cap],
            r: vec![0.0; cap],
            rd: 0,
            len: silence.min(cap),
        }
    }
    fn push(&mut self, l: &[f32], r: &[f32]) {
        let cap = self.l.len();
        for i in 0..l.len().min(r.len()) {
            if self.len == cap {
                return; // cannot happen with the capacity chosen; never grows
            }
            let at = (self.rd + self.len) % cap;
            self.l[at] = l[i];
            self.r[at] = r[i];
            self.len += 1;
        }
    }
    fn push_silence(&mut self, n: usize) {
        let cap = self.l.len();
        for _ in 0..n {
            if self.len == cap {
                return;
            }
            let at = (self.rd + self.len) % cap;
            self.l[at] = 0.0;
            self.r[at] = 0.0;
            self.len += 1;
        }
    }
    /// Fills `l`/`r`; returns how many frames were real (the rest is silence).
    fn pop(&mut self, l: &mut [f32], r: &mut [f32]) -> usize {
        let cap = self.l.len();
        let n = l.len().min(r.len());
        let have = self.len.min(n);
        for i in 0..have {
            l[i] = self.l[self.rd];
            r[i] = self.r[self.rd];
            self.rd = (self.rd + 1) % cap;
        }
        self.len -= have;
        for i in have..n {
            l[i] = 0.0;
            r[i] = 0.0;
        }
        have
    }
}

struct Started {
    link: Link,
    child: Child,
    params: Vec<ParameterDesc>,
}

fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Asks the worker to go and gives it `grace` before it is killed. It ends itself together with whatever the plug-in started
/// (its process group), also while the plug-in hangs; a plain kill would leave that behind.
fn dismiss(link: &Link, child: &mut Child, grace: Duration) {
    link.word(W_STOP).store(1, Release);
    link.ring_bell();
    let t0 = Instant::now();
    while t0.elapsed() < grace && matches!(child.try_wait(), Ok(None)) {
        std::thread::sleep(Duration::from_millis(2));
    }
    end(child);
}
/// Longer than the worker waits before it ends a plug-in that hangs (200 ms at most).
const GRACE: Duration = Duration::from_millis(500);

fn start(s: &RemoteSettings) -> Result<Started, StartError> {
    let cfg = Config {
        slots: SLOTS,
        max_frames: s.max_block.max(1),
        max_events: if s.offline {
            OFFLINE_EVENTS
        } else {
            MAX_EVENTS
        },
        max_points: if s.offline {
            OFFLINE_POINTS
        } else {
            MAX_POINTS
        },
    };
    let path = shm_path();
    let link = Link::create(&path, cfg).map_err(|e| {
        StartError::Worker(format!(
            "cannot create the shared memory {}: {e}",
            path.display()
        ))
    })?;
    // the worker compares this with its own before it loads anything
    link.set_build(W_HOST_BUILD, WORKER_BUILD_ID);
    let mut cmd = Command::new(&s.worker);
    cmd.arg("audio")
        .arg(link.path())
        .arg(&s.bundle)
        .arg(tuid_hex(&s.class_id))
        .arg(s.sample_rate.to_string())
        .args(s.sidechain.then_some("key"))
        .args(s.offline.then_some("offline"))
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    yamaar_plugin_sandbox::client::on_its_own(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| {
        StartError::Worker(format!(
            "cannot start the plug-in worker {}: {e}. {BUILD_BOTH}",
            s.worker.display()
        ))
    })?;
    let another_build = |reported: u64| {
        StartError::Worker(format!(
            "the plug-in worker {} cannot be used: {}. {BUILD_BOTH}",
            s.worker.display(),
            mismatch(reported)
        ))
    };
    let t0 = Instant::now();
    loop {
        match link.word(W_STATE).load(Acquire) {
            STATE_READY => break,
            STATE_FAILED => {
                let why = String::from_utf8_lossy(&link.read_blob()).into_owned();
                let theirs = link.build(W_WORKER_BUILD);
                dismiss(&link, &mut child, GRACE);
                return Err(if theirs != WORKER_BUILD_ID {
                    another_build(theirs)
                } else {
                    StartError::Refused(format!(
                        "the plug-in worker could not open the plug-in: {why}"
                    ))
                });
            }
            _ => {}
        }
        if let Ok(Some(st)) = child.try_wait() {
            // it may have said why between the two looks
            if link.word(W_STATE).load(Acquire) == STATE_FAILED {
                continue;
            }
            // it never got as far as saying who it is: not our worker, or one that cannot read this link at all
            let theirs = link.build(W_WORKER_BUILD);
            return Err(if theirs != WORKER_BUILD_ID {
                another_build(theirs)
            } else {
                StartError::Plugin(format!("the plug-in worker ended while starting ({st})"))
            });
        }
        if s.cancelled() {
            dismiss(&link, &mut child, GRACE);
            return Err(StartError::Cancelled);
        }
        if t0.elapsed() > s.start_timeout {
            dismiss(&link, &mut child, GRACE);
            return Err(StartError::Plugin(
                "the plug-in worker did not become ready in time".into(),
            ));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    link.unlink(); // both sides have it mapped; nothing is left behind if either dies
    let text = String::from_utf8_lossy(&link.read_blob()).into_owned();
    let params: Vec<ParameterDesc> = text
        .lines()
        .filter_map(ParameterDesc::decode_line)
        .collect();
    Ok(Started {
        link,
        child,
        params,
    })
}

/// What the two halves share without a lock.
struct Shared {
    settings: RemoteSettings,
    name: String,
    instrument: bool,
    params: Vec<ParameterDesc>,
    /// `(id, index into params)` sorted by id.
    index: Vec<(u32, usize)>,
    handle: ParamHandle,
    bridge: ParamBridge,
    /// The last value of each parameter this side knows of that is newer than the last known state (`f64` bits, NaN = none).
    values: Vec<AtomicU64>,
    /// The worker cannot be used any more: the audio half sends nothing and returns silence.
    lost: AtomicBool,
    /// Set by the audio half, which must not end a process itself: the worker's counters are impossible.
    implausible: AtomicBool,
    /// The audio half has taken parameter values and not published them yet.
    in_flight: AtomicBool,
    /// Whoever holds this may take plug-in edits out of the link (one reader at a time).
    edits_busy: AtomicBool,
    underruns: AtomicU64,
    saturated: AtomicU64,
}

impl Shared {
    fn slot_of(&self, id: u32) -> Option<usize> {
        self.index
            .binary_search_by_key(&id, |e| e.0)
            .ok()
            .map(|i| self.index[i].1)
    }
    /// Not for what the plug-in only shows (a meter): that is no setting.
    fn note_value(&self, id: u32, v: f64) {
        if let Some(i) = self.slot_of(id).filter(|i| !self.params[*i].read_only()) {
            self.values[i].store(v.to_bits(), Release);
        }
    }
    /// Every value newer than the last known state, those still waiting to be sent included.
    fn newer_values(&self) -> Vec<(u32, f64)> {
        self.bridge.drain_to_plugin(|id, v| self.note_value(id, v));
        self.params
            .iter()
            .zip(&self.values)
            .map(|(p, v)| (p.id, f64::from_bits(v.load(Acquire))))
            .filter(|(_, v)| !v.is_nan())
            .collect()
    }
    /// Moves what the plug-in changed itself from the link to the mailboxes [`ParamHandle`] reads. Never waits: whoever
    /// comes second leaves it to the first.
    fn take_edits(&self, link: &Link) {
        if self
            .edits_busy
            .compare_exchange(false, true, Acquire, Relaxed)
            .is_err()
        {
            return;
        }
        for _ in 0..EDIT_RECORDS {
            let Some((id, v)) = link.pop_edit() else {
                break;
            };
            if !v.is_nan() {
                self.bridge.post_from_plugin(id, v);
                self.note_value(id, v);
            }
        }
        let flags = link.word(W_RESTART).swap(0, AcqRel);
        if flags != 0 {
            self.bridge.add_restart(flags as i32);
        }
        self.edits_busy.store(false, Release);
    }
}

struct Ctl {
    link: Link,
    child: Child,
    dead: Option<String>,
    unreported: bool,
    /// The plug-in could not say its settings the last time it was asked (busy, or refused), though it runs.
    unread: bool,
    last_state: Option<PluginState>,
    beat: (u64, Instant),
    restarts: u32,
}

/// The control half: the worker process and everything said to it (see the module comment).
pub struct RemoteControl {
    sh: Shared,
    ctl: Mutex<Ctl>,
}

const NO_ANSWER: &str = "the plug-in worker did not answer in time";

impl RemoteControl {
    fn lock(&self) -> MutexGuard<'_, Ctl> {
        self.ctl.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn mark_dead(&self, c: &mut Ctl, why: String) {
        if c.dead.is_some() {
            return;
        }
        self.sh.lost.store(true, SeqCst);
        dismiss(&c.link, &mut c.child, GRACE);
        c.dead = Some(why);
        c.unreported = true;
    }

    /// One command and its answer. `Err` text is the worker's, or a timeout; a worker that ended or does not answer is lost.
    fn command(&self, c: &mut Ctl, cmd: u32, arg: u32) -> Result<(), String> {
        if let Some(d) = &c.dead {
            return Err(format!("the plug-in worker is lost ({d})"));
        }
        let limit = match cmd {
            CMD_SAVE_STATE | CMD_LOAD_STATE | CMD_STATE_CHUNK_GET | CMD_STATE_CHUNK_PUT
            | CMD_STATE_COMMIT | CMD_EDITOR_OPEN => self
                .sh
                .settings
                .long_command_timeout
                .max(self.sh.settings.command_timeout),
            _ => self.sh.settings.command_timeout,
        };
        c.link.word(W_CMD).store(cmd, Relaxed);
        c.link.word(W_CMD_ARG).store(arg, Relaxed);
        let seq = c.link.word(W_CMD_SEQ).load(Relaxed).wrapping_add(1);
        c.link.word(W_CMD_SEQ).store(seq, Release);
        c.link.ring_bell();
        let t0 = Instant::now();
        loop {
            let ack = c.link.word(W_ACK_SEQ).load(Acquire);
            if ack == seq {
                return match c.link.word(W_RESULT).load(Relaxed) {
                    0 => Ok(()),
                    _ => Err(String::from_utf8_lossy(&c.link.read_blob()).into_owned()),
                };
            }
            if let Ok(Some(st)) = c.child.try_wait() {
                let why = format!("the plug-in worker ended ({st}) before it answered");
                self.mark_dead(c, why.clone());
                return Err(why);
            }
            if self.sh.settings.cancelled() {
                self.mark_dead(c, CANCELLED.into());
                return Err(CANCELLED.into());
            }
            if t0.elapsed() > limit {
                self.mark_dead(
                    c,
                    "the plug-in worker stopped answering commands and was ended".into(),
                );
                return Err(NO_ANSWER.into());
            }
            // asleep until the worker answers (it wakes this word), but never longer than a short bound: the checks above repeat
            c.link.wait_word(W_ACK_SEQ, ack, Duration::from_millis(2));
        }
    }

    fn set_param(&self, c: &mut Ctl, id: u32, value: f64) -> Result<(), String> {
        if !c.link.write_blob(&value.to_bits().to_le_bytes()) {
            return Err("the value does not fit the shared memory".into());
        }
        self.command(c, CMD_SET_PARAM, id)
    }

    fn save(&self, c: &mut Ctl) -> Result<PluginState, String> {
        if let Some(d) = &c.dead {
            return Err(format!("the plug-in worker is lost ({d})"));
        }
        // Three places a value may be in: still waiting here (nothing is processed while stopped), just taken by the audio
        // thread, or in a block on its way. The first are sent now; for the second the block is waited for (a few
        // microseconds); the worker answers a command only after every block sent before it.
        let mut waiting = Vec::new();
        self.sh
            .bridge
            .drain_to_plugin(|id, v| waiting.push((id, v)));
        for (id, v) in &waiting {
            self.sh.note_value(*id, *v);
        }
        let t0 = Instant::now();
        while self.sh.in_flight.load(SeqCst) && t0.elapsed() < Duration::from_millis(50) {
            std::thread::yield_now();
        }
        let known: Vec<u64> = self.sh.values.iter().map(|v| v.load(Acquire)).collect();
        for (id, v) in waiting {
            // a controller that refuses the value is not a reason to give up the save: the processor has it (see the worker)
            let _ = self.set_param(c, id, v);
        }
        self.command(c, CMD_SAVE_STATE, 0)?;
        let total = c.link.word(W_BLOB_TOTAL).load(Acquire) as usize;
        if total > MAX_STATE_BYTES {
            return Err("the worker announced a state larger than is allowed".into());
        }
        let mut bytes = c.link.read_blob();
        if total > BLOB_BYTES {
            while bytes.len() < total {
                self.command(c, CMD_STATE_CHUNK_GET, bytes.len() as u32)?;
                let part = c.link.read_blob();
                if part.is_empty() {
                    return Err("the worker sent an empty part of the state".into());
                }
                bytes.extend_from_slice(&part);
            }
            bytes.truncate(total);
        }
        let s = PluginState::from_bytes(&bytes)
            .map_err(|e| format!("the worker's state is unreadable: {e:?}"))?;
        if s.class_id != self.sh.settings.class_id {
            return Err("the worker's state belongs to another plug-in".into());
        }
        c.last_state = Some(s.clone());
        // the state holds these now; a value that changed meanwhile stays noted for a restart
        for (slot, k) in self.sh.values.iter().zip(known) {
            let _ = slot.compare_exchange(k, f64::NAN.to_bits(), AcqRel, Relaxed);
        }
        Ok(s)
    }

    fn load(&self, c: &mut Ctl, state: &PluginState) -> Result<(), String> {
        let bytes = state.to_bytes();
        if bytes.len() <= BLOB_BYTES {
            if !c.link.write_blob(&bytes) {
                return Err("the plug-in state does not fit the shared memory".into());
            }
            self.command(c, CMD_LOAD_STATE, 0)?;
        } else if bytes.len() > MAX_STATE_BYTES {
            return Err(format!(
                "the plug-in state ({} bytes) is larger than the {MAX_STATE_BYTES} bytes that can be moved to the worker",
                bytes.len()
            ));
        } else {
            for (i, chunk) in bytes.chunks(BLOB_BYTES).enumerate() {
                if !c.link.write_blob(chunk) {
                    return Err("a part of the plug-in state does not fit the shared memory".into());
                }
                self.command(c, CMD_STATE_CHUNK_PUT, (i * BLOB_BYTES) as u32)?;
            }
            c.link.word(W_BLOB_TOTAL).store(bytes.len() as u32, Release);
            self.command(c, CMD_STATE_COMMIT, 0)?;
        }
        c.last_state = Some(state.clone());
        // values from before the load must not come back over it, now or after a restart
        self.sh.bridge.drain_to_plugin(|_, _| {});
        for v in &self.sh.values {
            v.store(f64::NAN.to_bits(), Release);
        }
        Ok(())
    }

    fn health(&self, c: &mut Ctl) -> Option<String> {
        if c.dead.is_none() {
            if self.sh.implausible.load(Acquire) {
                self.mark_dead(
                    c,
                    "the plug-in worker reported more finished blocks than were sent".into(),
                );
            } else if let Ok(Some(st)) = c.child.try_wait() {
                self.mark_dead(c, format!("the plug-in worker ended unexpectedly ({st})"));
            } else {
                let b = c.link.worker_beat().load(Acquire);
                if b != c.beat.0 {
                    c.beat = (b, Instant::now());
                } else if c.beat.1.elapsed() > self.sh.settings.hang_timeout {
                    self.mark_dead(
                        c,
                        "the plug-in worker stopped responding (hung inside the plug-in?) and was ended"
                            .into(),
                    );
                }
            }
        }
        let d = c.dead.clone()?;
        std::mem::take(&mut c.unreported).then_some(d)
    }

    /// The worker's process id.
    pub fn worker_pid(&self) -> u32 {
        self.lock().child.id()
    }
}

/// The control half as a [`PluginProcessor`]: every control operation, no processing. Cheap to clone, usable while the audio
/// thread is processing.
#[derive(Clone)]
pub struct RemoteHandle(Arc<RemoteControl>);

const NOT_HERE: &str = "the control half of a plug-in does not process";

impl PluginProcessor for RemoteHandle {
    fn process(
        &mut self,
        _: &mut [f32],
        _: &mut [f32],
        _: Transport,
        _: &[MidiEvent],
        _: &[ParamPoint],
    ) -> Result<(), String> {
        Err(NOT_HERE.into())
    }
    fn latency(&self) -> u32 {
        self.0.lock().link.word(W_LATENCY).load(Relaxed) + self.0.sh.settings.delay
    }
    fn refresh_latency(&mut self) -> Option<u32> {
        self.0
            .command(&mut self.0.lock(), CMD_REFRESH_LATENCY, 0)
            .ok()?;
        Some(self.latency())
    }
    fn tail_frames(&self) -> u32 {
        self.0
            .lock()
            .link
            .word(W_TAIL)
            .load(Relaxed)
            .saturating_add(self.0.sh.settings.delay)
    }
    /// The audio half resets (the request travels with its next block).
    fn reset(&mut self) {}
    fn parameters(&self) -> &[ParameterDesc] {
        &self.0.sh.params
    }
    fn get_normalized(&self, id: u32) -> Option<f64> {
        self.0.sh.slot_of(id)?;
        let mut c = self.0.lock();
        self.0.command(&mut c, CMD_GET_PARAM, id).ok()?;
        let b = c.link.read_blob();
        Some(f64::from_bits(u64::from_le_bytes(
            b.get(..8)?.try_into().ok()?,
        )))
    }
    fn value_text(&self, id: u32, normalized: f64) -> Option<String> {
        let mut c = self.0.lock();
        if !c.link.write_blob(&normalized.to_bits().to_le_bytes()) {
            return None;
        }
        self.0.command(&mut c, CMD_VALUE_STRING, id).ok()?;
        String::from_utf8(c.link.read_blob())
            .ok()
            .filter(|t| !t.trim().is_empty())
    }
    fn sync_controller(&mut self, id: u32, value: f64) -> Result<(), String> {
        self.0.set_param(&mut self.0.lock(), id, value)
    }
    fn open_editor(&mut self, title: &str) -> Result<(), String> {
        let mut c = self.0.lock();
        if c.dead.is_none() && c.link.word(W_EDITOR).load(Acquire) != 0 {
            return Ok(());
        }
        if !c.link.write_blob(title.as_bytes()) {
            return Err("the editor title is too long".into());
        }
        self.0.command(&mut c, CMD_EDITOR_OPEN, 0)
    }
    fn close_editor(&mut self) {
        let mut c = self.0.lock();
        if c.dead.is_none() && c.link.word(W_EDITOR).load(Acquire) != 0 {
            let _ = self.0.command(&mut c, CMD_EDITOR_CLOSE, 0);
        }
    }
    fn editor_open(&mut self) -> bool {
        let c = self.0.lock();
        c.dead.is_none() && c.link.word(W_EDITOR).load(Acquire) != 0
    }
    fn save_state(&mut self) -> Result<PluginState, String> {
        let mut c = self.0.lock();
        let r = self.0.save(&mut c);
        c.unread = r.is_err();
        r
    }
    fn load_state(&mut self, state: &PluginState) -> Result<(), String> {
        self.0.load(&mut self.0.lock(), state)
    }
    fn last_known_state(&self) -> Option<(PluginState, bool)> {
        let c = self.0.lock();
        let newer = self
            .0
            .sh
            .values
            .iter()
            .any(|v| !f64::from_bits(v.load(Acquire)).is_nan())
            || self.0.sh.handle.has_pending();
        c.last_state.clone().map(|s| (s, newer))
    }
    fn unsaved_values(&mut self) -> Vec<(u32, f64)> {
        let c = self.0.lock();
        if c.dead.is_none() && !c.unread {
            return Vec::new(); // a running one is asked for its state, which has them
        }
        self.0.sh.newer_values()
    }
    fn param_handle(&self) -> ParamHandle {
        self.0.sh.handle.clone()
    }
    fn take_problem(&mut self) -> bool {
        false
    }
    fn take_dropped_events(&mut self) -> u32 {
        0
    }
    fn sounding_notes(&self) -> usize {
        self.0.lock().link.word(W_SOUNDING).load(Relaxed) as usize
    }
    fn is_instrument(&self) -> bool {
        self.0.sh.instrument
    }
    fn name(&self) -> &str {
        &self.0.sh.name
    }
    fn isolation(&self) -> &'static str {
        "out-of-process worker (a crash ends the worker, not the application; not a security sandbox)"
    }
    fn pump(&mut self) {
        let link = self.0.lock().link.clone();
        self.0.sh.take_edits(&link);
    }
    fn poll_health(&mut self) -> Option<String> {
        self.0.health(&mut self.0.lock())
    }
    fn lost(&self) -> Option<String> {
        self.0.lock().dead.clone()
    }
    fn retire(&mut self, why: &str) {
        let mut c = self.0.lock();
        self.0.mark_dead(&mut c, why.into());
        c.unreported = false;
    }
    fn parameter_flushes(&self) -> u64 {
        u64::from(self.0.lock().link.word(W_FLUSHES).load(Relaxed))
    }
    fn backend_stats(&self) -> Option<BackendStats> {
        let c = self.0.lock();
        Some(BackendStats {
            worker_pid: c.child.id(),
            alive: c.dead.is_none(),
            underruns: self.0.sh.underruns.load(Relaxed),
            saturated: self.0.sh.saturated.load(Relaxed),
            restarts: c.restarts,
            delay_frames: self.0.sh.settings.delay,
        })
    }
    fn control(&self) -> Option<Box<dyn PluginProcessor>> {
        Some(Box::new(self.clone()))
    }
}

/// The audio half (see the module comment).
pub struct RemoteProcessor {
    c: Arc<RemoteControl>,
    link: Link,
    head: u32,
    collected: u32,
    /// Blocks before this one were sent before the last reset: what comes back of them is not played.
    stale_before: u32,
    fifo: Fifo,
    tmp_l: Vec<f32>,
    tmp_r: Vec<f32>,
    ev: Vec<[u32; 4]>,
    pts: Vec<(u32, u32, f64)>,
    /// The next block tells the worker to clear the plug-in first.
    reset_next: bool,
    /// Notes were in a block that could not be sent: the next one lets go of everything, or a note-off is missed.
    release_next: bool,
    problem: bool,
    /// The loss of the worker was reported as a problem.
    lost_told: bool,
    local_dropped: u32,
    seen_dropped: u32,
    seen_unmapped: u32,
    seen_problems: u32,
    /// MIDI the worker's plug-in produced, waiting for the audio of its block to come out of the FIFO: (absolute output frame,
    /// event). Fixed capacity; a full list drops the new event and counts it.
    out_pending: std::collections::VecDeque<(u64, MidiEvent)>,
    /// The events due in the block just processed (what `output_events` returns).
    out_now: Vec<MidiEvent>,
    /// Output frames pushed into the FIFO so far, and popped from it (real frames only): the clock the events are kept on.
    stream_in: u64,
    stream_out: u64,
    seen_out_dropped: u32,
    local_out_dropped: u32,
    /// Output events the worker sent that were not valid MIDI (never invented, never passed on).
    pub out_invalid: u64,
}

/// No sample of a working plug-in is this loud (120 dB over full scale).
const LOUDEST: f32 = 1.0e6;
/// Output events kept while their audio is still in the FIFO.
const OUT_PENDING: usize = 1024;

impl RemoteProcessor {
    pub fn create(
        settings: RemoteSettings,
        name: &str,
        instrument: bool,
    ) -> Result<RemoteProcessor, String> {
        RemoteProcessor::start(settings, name, instrument).map_err(|e| e.to_string())
    }

    /// [`create`](Self::create), saying whose fault a failure is.
    pub fn start(
        settings: RemoteSettings,
        name: &str,
        instrument: bool,
    ) -> Result<RemoteProcessor, StartError> {
        let st = start(&settings)?;
        let ids: Vec<u32> = st.params.iter().map(|p| p.id).collect();
        let (handle, bridge) = ParamHandle::detached(ids);
        let mut index: Vec<(u32, usize)> = st
            .params
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id, i))
            .collect();
        index.sort_unstable();
        let mf = settings.max_block as usize;
        let cap = settings.delay as usize + mf * (SLOTS as usize + 2);
        let cfg = st.link.config();
        Ok(RemoteProcessor {
            fifo: Fifo::new(cap, settings.delay as usize),
            tmp_l: vec![0.0; mf],
            tmp_r: vec![0.0; mf],
            ev: Vec::with_capacity(cfg.max_events as usize),
            pts: Vec::with_capacity(cfg.max_points as usize),
            link: st.link.clone(),
            head: 0,
            collected: 0,
            stale_before: 0,
            reset_next: false,
            release_next: false,
            problem: false,
            lost_told: false,
            local_dropped: 0,
            seen_dropped: 0,
            seen_unmapped: 0,
            seen_problems: 0,
            out_pending: std::collections::VecDeque::with_capacity(OUT_PENDING),
            out_now: Vec::with_capacity(256),
            stream_in: u64::from(settings.delay),
            stream_out: 0,
            seen_out_dropped: 0,
            local_out_dropped: 0,
            out_invalid: 0,
            c: Arc::new(RemoteControl {
                ctl: Mutex::new(Ctl {
                    link: st.link,
                    child: st.child,
                    dead: None,
                    unreported: false,
                    unread: false,
                    last_state: None,
                    beat: (0, Instant::now()),
                    restarts: 0,
                }),
                sh: Shared {
                    values: (0..st.params.len())
                        .map(|_| AtomicU64::new(f64::NAN.to_bits()))
                        .collect(),
                    params: st.params,
                    name: name.to_string(),
                    instrument,
                    index,
                    handle,
                    bridge,
                    lost: AtomicBool::new(false),
                    implausible: AtomicBool::new(false),
                    in_flight: AtomicBool::new(false),
                    edits_busy: AtomicBool::new(false),
                    underruns: AtomicU64::new(0),
                    saturated: AtomicU64::new(0),
                    settings,
                },
            }),
        })
    }

    pub fn worker_pid(&self) -> u32 {
        self.c.worker_pid()
    }
    pub fn lost_reason(&self) -> Option<String> {
        self.handle().lost()
    }
    fn handle(&self) -> RemoteHandle {
        RemoteHandle(Arc::clone(&self.c))
    }

    fn collect(&mut self) {
        let done = self.link.word(W_DONE).load(Acquire);
        // The counter lives in memory the worker writes: a worker (or a plug-in that corrupted it) must not be able to make the
        // audio thread loop for billions of iterations or read slots that were never sent. It can never be ahead of `head`.
        if !done_is_plausible(self.collected, self.head, done) {
            // no kill / wait here (this is the audio thread): `poll_health`, `Drop` and `restart` end the process
            self.c.sh.implausible.store(true, Release);
            self.c.sh.lost.store(true, Release);
            self.problem = true;
            return;
        }
        while self.collected != done {
            let (meta, _, _) = self.link.read_meta(self.collected);
            let n = (meta.frames as usize).min(self.tmp_l.len());
            self.link
                .read_audio(self.collected, &mut self.tmp_l[..n], &mut self.tmp_r[..n]);
            let stale = (self.collected.wrapping_sub(self.stale_before) as i32) < 0;
            // The worker checks what the plug-in gives, but its memory is not to be trusted: a plug-in that writes where it should
            // not can reach the shared block. Looked at in our own copy, which nobody can change any more.
            let sound = |x: &[f32]| x.iter().all(|v| v.abs() <= LOUDEST); // false for NaN too
            let bad = self.link.status(self.collected) != 0
                || !sound(&self.tmp_l[..n])
                || !sound(&self.tmp_r[..n]);
            self.problem |= bad;
            if stale || bad {
                self.tmp_l[..n].fill(0.0);
                self.tmp_r[..n].fill(0.0);
            }
            // the MIDI of this block is due when its audio is: kept on the output frame clock
            let base = self.stream_in;
            let nout = if stale {
                0
            } else {
                self.link.out_event_count(self.collected)
            };
            for i in 0..nout {
                match MidiEvent::from_words(self.link.read_out_event(self.collected, i)) {
                    Some(e) if self.out_pending.len() < OUT_PENDING => {
                        let at = base + u64::from(e.offset).min(n.saturating_sub(1) as u64);
                        self.out_pending.push_back((at, e));
                    }
                    Some(_) => self.local_out_dropped = self.local_out_dropped.saturating_add(1),
                    None => self.out_invalid += 1,
                }
            }
            self.fifo.push(&self.tmp_l[..n], &self.tmp_r[..n]);
            self.stream_in += n as u64;
            self.collected = self.collected.wrapping_add(1);
        }
    }

    /// Render thread only: waits until the worker has finished every block sent. The worker is lost when it ends, takes longer
    /// than `block_timeout`, or the render is cancelled.
    fn wait_for_worker(&mut self) {
        let t0 = Instant::now();
        loop {
            let done = self.link.word(W_DONE).load(Acquire);
            if done == self.head || self.c.sh.lost.load(Acquire) {
                return;
            }
            let mut c = self.c.lock();
            let why = if self.c.sh.settings.cancelled() {
                Some(CANCELLED.to_string())
            } else if let Ok(Some(st)) = c.child.try_wait() {
                // it may have finished the block before it ended
                (self.link.word(W_DONE).load(Acquire) != self.head)
                    .then(|| format!("the plug-in worker ended unexpectedly ({st})"))
            } else if t0.elapsed() > self.c.sh.settings.block_timeout {
                Some(format!(
                    "the plug-in worker did not finish a block within {:.0} s (hung inside the plug-in?) and was ended",
                    self.c.sh.settings.block_timeout.as_secs_f64().max(1.0)
                ))
            } else {
                None
            };
            if let Some(w) = why {
                self.c.mark_dead(&mut c, w);
                return;
            }
            drop(c);
            self.link.wait_word(W_DONE, done, Duration::from_millis(2));
        }
    }
}

/// True when the worker's `DONE` counter can be right: it has collected-so-far .. head chunks to report, never more. Wrapping
/// arithmetic, like the counters themselves.
pub(crate) fn done_is_plausible(collected: u32, head: u32, done: u32) -> bool {
    done.wrapping_sub(collected) <= head.wrapping_sub(collected)
}

impl Drop for RemoteProcessor {
    fn drop(&mut self) {
        droplog::record(&self.c.sh.name);
        let mut c = self.c.lock();
        self.c.sh.lost.store(true, SeqCst);
        let c = &mut *c;
        dismiss(&c.link, &mut c.child, GRACE);
        if c.dead.is_none() {
            c.dead = Some("the plug-in was released".into());
        }
    }
}

impl PluginProcessor for RemoteProcessor {
    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        transport: Transport,
        events: &[MidiEvent],
        points: &[ParamPoint],
    ) -> Result<(), String> {
        self.process_keyed(l, r, None, transport, events, points)
    }
    fn key_channels(&self) -> u32 {
        self.link.word(W_KEY_CHANNELS).load(Relaxed).min(2)
    }
    fn key_capable(&self) -> bool {
        self.link.word(W_KEY_CAPABLE).load(Relaxed) != 0
    }
    fn process_keyed(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        key: Option<(&[f32], &[f32])>,
        transport: Transport,
        events: &[MidiEvent],
        points: &[ParamPoint],
    ) -> Result<(), String> {
        let n = l.len().min(r.len());
        let sh = &self.c.sh;
        if n > sh.settings.max_block as usize {
            return Err(format!(
                "block of {n} frames exceeds the prepared maximum {}",
                sh.settings.max_block
            ));
        }
        if sh.lost.load(Acquire) {
            l[..n].fill(0.0);
            r[..n].fill(0.0);
            return Err(String::new()); // no allocation on the audio thread; the reason is in `lost`
        }
        if n == 0 {
            self.out_now.clear();
            return Ok(());
        }
        self.link.host_beat().fetch_add(1, Relaxed);
        sh.take_edits(&self.link);
        self.collect();
        let sh = &self.c.sh;
        if self.head.wrapping_sub(self.collected) < SLOTS {
            // parameter points: automation first; a posted value is dropped for a parameter that has a point this block
            sh.in_flight.store(true, SeqCst);
            self.pts.clear();
            let room = self.pts.capacity();
            for p in points {
                if self.pts.len() < room {
                    self.pts.push((p.id, p.offset, p.value));
                }
            }
            let have = self.pts.len();
            let pts = &mut self.pts;
            sh.bridge.drain_to_plugin(|id, v| {
                sh.note_value(id, v);
                if pts.len() < room && !pts[..have].iter().any(|p| p.0 == id) {
                    pts.push((id, 0, v));
                }
            });
            self.ev.clear();
            if std::mem::take(&mut self.release_next) {
                self.ev.push(
                    MidiEvent {
                        offset: 0,
                        channel: 0,
                        kind: MidiKind::AllNotesOff,
                    }
                    .to_words(),
                );
            }
            for e in events {
                if self.ev.len() < self.ev.capacity() {
                    self.ev.push(e.to_words());
                } else {
                    self.local_dropped = self.local_dropped.saturating_add(1);
                }
            }
            let meta = SlotMeta {
                frames: n as u32,
                playing: transport.playing,
                tempo: transport.tempo,
                position: transport.position_frames,
                beat: transport.beat,
                numerator: transport.numerator,
                denominator: transport.denominator,
                reset: std::mem::take(&mut self.reset_next),
            };
            self.link
                .write_slot(self.head, &meta, &l[..n], &r[..n], &self.ev, &self.pts);
            if let Some((kl, kr)) = key {
                if kl.len() >= n && kr.len() >= n {
                    self.link.write_key(self.head, &kl[..n], &kr[..n]);
                }
            }
            self.link.publish(self.head);
            sh.in_flight.store(false, SeqCst);
            self.head = self.head.wrapping_add(1);
        } else {
            sh.saturated.fetch_add(1, Relaxed);
            if !events.is_empty() {
                self.local_dropped = self.local_dropped.saturating_add(events.len() as u32);
                self.release_next = true;
            }
            self.fifo.push_silence(n); // keeps the stream aligned: this block's output is silence
            self.stream_in += n as u64;
        }
        if self.c.sh.settings.offline {
            self.wait_for_worker();
        }
        self.collect();
        let real = self.fifo.pop(&mut l[..n], &mut r[..n]);
        if self.c.sh.settings.offline && self.c.sh.lost.load(Acquire) {
            l[..n].fill(0.0);
            r[..n].fill(0.0);
            return Err(String::new());
        }
        if real < n {
            self.c.sh.underruns.fetch_add(1, Relaxed);
        }
        // the MIDI that belongs to the audio just handed out, at its frame inside this block
        self.out_now.clear();
        let end = self.stream_out + real as u64;
        while let Some(&(at, e)) = self.out_pending.front() {
            if at >= end {
                break;
            }
            self.out_pending.pop_front();
            if self.out_now.len() < self.out_now.capacity() {
                self.out_now.push(MidiEvent {
                    offset: at.saturating_sub(self.stream_out) as u32,
                    ..e
                });
            } else {
                self.local_out_dropped = self.local_out_dropped.saturating_add(1);
            }
        }
        self.stream_out = end;
        Ok(())
    }
    fn output_events(&self) -> &[MidiEvent] {
        &self.out_now
    }
    fn latency(&self) -> u32 {
        self.link.word(W_LATENCY).load(Relaxed) + self.c.sh.settings.delay
    }
    fn tail_frames(&self) -> u32 {
        self.link
            .word(W_TAIL)
            .load(Relaxed)
            .saturating_add(self.c.sh.settings.delay)
    }
    /// Audio thread (transport stop and seek): nothing is waited for. The request travels with the next block, and what was
    /// sent before it is not played after it.
    fn reset(&mut self) {
        self.reset_next = true;
        self.stale_before = self.head;
        self.fifo.l.fill(0.0);
        self.fifo.r.fill(0.0);
        self.out_pending.clear();
        self.out_now.clear();
    }
    fn parameters(&self) -> &[ParameterDesc] {
        &self.c.sh.params
    }
    fn take_problem(&mut self) -> bool {
        let p = self.link.word(W_PROBLEMS).load(Relaxed);
        let fresh = p != self.seen_problems;
        self.seen_problems = p;
        let gone = !self.lost_told && self.c.sh.lost.load(Acquire);
        self.lost_told |= gone;
        std::mem::take(&mut self.problem) || fresh || gone
    }
    fn take_dropped_events(&mut self) -> u32 {
        let d = self.link.word(W_DROPPED).load(Relaxed);
        let od = self.link.word(W_OUT_DROPPED).load(Relaxed);
        // running counts written by the worker: sums must not overflow whatever they hold
        let out_lost = od
            .wrapping_sub(self.seen_out_dropped)
            .saturating_add(std::mem::take(&mut self.local_out_dropped));
        self.seen_out_dropped = od;
        let out = d
            .wrapping_sub(self.seen_dropped)
            .saturating_add(std::mem::take(&mut self.local_dropped))
            .saturating_add(out_lost);
        self.seen_dropped = d;
        out
    }
    fn take_unmapped_events(&mut self) -> u32 {
        let u = self.link.word(W_UNMAPPED).load(Relaxed);
        let out = u.wrapping_sub(self.seen_unmapped);
        self.seen_unmapped = u;
        out
    }
    fn sounding_notes(&self) -> usize {
        self.link.word(W_SOUNDING).load(Relaxed) as usize
    }
    fn is_instrument(&self) -> bool {
        self.c.sh.instrument
    }
    fn name(&self) -> &str {
        &self.c.sh.name
    }
    fn param_handle(&self) -> ParamHandle {
        self.c.sh.handle.clone()
    }
    fn restart(&mut self) -> Result<(), String> {
        let c = Arc::clone(&self.c);
        let mut ctl = c.lock();
        if ctl.dead.is_none() {
            return Ok(());
        }
        let mut st = start(&c.sh.settings).map_err(|e| e.to_string())?;
        if st.params.len() != c.sh.params.len()
            || st
                .params
                .iter()
                .zip(&c.sh.params)
                .any(|(a, b)| a.id != b.id)
        {
            dismiss(&st.link, &mut st.child, GRACE);
            return Err("the restarted plug-in has a different parameter list".into());
        }
        self.link = st.link.clone();
        ctl.link = st.link;
        ctl.child = st.child;
        ctl.unread = false;
        ctl.beat = (0, Instant::now());
        ctl.dead = None;
        ctl.unreported = false;
        ctl.restarts += 1;
        self.head = 0;
        self.collected = 0;
        self.stale_before = 0;
        self.reset_next = false;
        self.release_next = false;
        self.problem = false;
        self.lost_told = false;
        let cap = self.fifo.l.len();
        self.fifo = Fifo::new(cap, c.sh.settings.delay as usize);
        self.seen_dropped = 0;
        self.seen_unmapped = 0;
        self.seen_problems = 0;
        // MIDI of the lost worker is not replayed against the new one's audio
        self.out_pending.clear();
        self.out_now.clear();
        self.stream_in = u64::from(c.sh.settings.delay);
        self.stream_out = 0;
        self.seen_out_dropped = 0;
        // newer than the last known state; `load` forgets them, so they are taken first
        let newer = c.sh.newer_values();
        c.sh.implausible.store(false, Release);
        let restored = match ctl.last_state.clone() {
            Some(s) => c.load(&mut ctl, &s),
            None => Ok(()),
        };
        if let Err(e) = restored {
            if ctl.dead.is_none() {
                c.mark_dead(
                    &mut ctl,
                    format!("the last settings could not be restored: {e}"),
                );
            }
            ctl.unreported = false;
            return Err(e);
        }
        // posted like any other change: the next block takes them, or a save that comes first
        for (id, v) in newer {
            c.sh.handle.set_normalized(id, v);
        }
        c.sh.lost.store(false, SeqCst);
        Ok(())
    }
    fn control(&self) -> Option<Box<dyn PluginProcessor>> {
        Some(Box::new(self.handle()))
    }

    // ----- everything else is the control half's -----
    fn refresh_latency(&mut self) -> Option<u32> {
        self.handle().refresh_latency()
    }
    fn open_editor(&mut self, title: &str) -> Result<(), String> {
        self.handle().open_editor(title)
    }
    fn close_editor(&mut self) {
        self.handle().close_editor()
    }
    fn editor_open(&mut self) -> bool {
        self.handle().editor_open()
    }
    fn get_normalized(&self, id: u32) -> Option<f64> {
        self.handle().get_normalized(id)
    }
    fn value_text(&self, id: u32, normalized: f64) -> Option<String> {
        self.handle().value_text(id, normalized)
    }
    fn sync_controller(&mut self, id: u32, value: f64) -> Result<(), String> {
        self.handle().sync_controller(id, value)
    }
    fn save_state(&mut self) -> Result<PluginState, String> {
        self.handle().save_state()
    }
    fn load_state(&mut self, state: &PluginState) -> Result<(), String> {
        self.handle().load_state(state)
    }
    fn last_known_state(&self) -> Option<(PluginState, bool)> {
        self.handle().last_known_state()
    }
    fn unsaved_values(&mut self) -> Vec<(u32, f64)> {
        self.handle().unsaved_values()
    }
    fn isolation(&self) -> &'static str {
        self.handle().isolation()
    }
    fn pump(&mut self) {
        self.handle().pump()
    }
    fn poll_health(&mut self) -> Option<String> {
        self.handle().poll_health()
    }
    fn lost(&self) -> Option<String> {
        self.handle().lost()
    }
    fn retire(&mut self, why: &str) {
        self.handle().retire(why)
    }
    fn parameter_flushes(&self) -> u64 {
        self.handle().parameter_flushes()
    }
    fn backend_stats(&self) -> Option<BackendStats> {
        self.handle().backend_stats()
    }
}

#[cfg(test)]
mod hostile_counter_tests {
    use super::done_is_plausible;

    #[test]
    fn done_may_equal_collected_up_to_head_and_never_pass_it() {
        assert!(done_is_plausible(5, 9, 5)); // nothing finished yet
        assert!(done_is_plausible(5, 9, 7));
        assert!(done_is_plausible(5, 9, 9)); // everything sent is finished
        assert!(!done_is_plausible(5, 9, 10)); // one more than was ever sent
        assert!(!done_is_plausible(5, 9, 4)); // behind what is already collected (wraps to ~4 billion)
        assert!(!done_is_plausible(5, 9, 5u32.wrapping_add(u32::MAX / 2)));
    }

    #[test]
    fn the_check_holds_across_the_32_bit_wrap() {
        let collected = u32::MAX - 1;
        let head = collected.wrapping_add(4); // = 2
        assert!(done_is_plausible(collected, head, u32::MAX));
        assert!(done_is_plausible(collected, head, 1));
        assert!(done_is_plausible(collected, head, head));
        assert!(!done_is_plausible(collected, head, head.wrapping_add(1)));
    }

    #[test]
    fn a_hostile_value_written_through_the_real_shared_link_is_refused() {
        use yamaar_shm::link::{Config, Link, W_DONE};
        let path = std::env::temp_dir().join(format!("yamaar-done-{}", std::process::id()));
        let cfg = Config {
            slots: 8,
            max_frames: 64,
            max_events: 8,
            max_points: 8,
        };
        let host = Link::create(&path, cfg).unwrap();
        let worker = Link::open(host.path()).unwrap();
        // the worker side stores a counter 3 billion ahead of anything the host sent
        worker
            .word(W_DONE)
            .store(3_000_000_000, std::sync::atomic::Ordering::Release);
        let done = host.word(W_DONE).load(std::sync::atomic::Ordering::Acquire);
        assert!(!done_is_plausible(0, 0, done));
        let _ = std::fs::remove_file(&path);
    }
}
