//! The application's side of one worker process (CP09c): start it, talk to it with timeouts, notice that it crashed, hung or
//! sent rubbish, stop it with bounded waits, and collect what it wrote on stderr.
//!
//! This is crash ISOLATION, not a security sandbox: the worker runs as the same user with the same file access.
//!
//! Stopping a worker never depends on `Drop` alone: `terminate` is an explicit, bounded call that every failure path uses, the
//! worker itself ends when the application's end of its stdin closes (even if the application died without running any
//! destructor), and a worker that cannot be reaped is REPORTED (`Failure::unreaped_pid`), not waited for forever.
//! What a plug-in started ends with its worker: through the worker's process group on Unix, through its job on Windows.
//! Run on Linux, and the Windows build under Wine; Windows and macOS themselves are NOT VERIFIED.

use crate::build_id::{mismatch, BUILD_BOTH, WORKER_BUILD_ID};
use crate::protocol::{read_frame, write_frame, Message, ReadError, VERSION};
use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How much of the worker's stderr is kept (the last bytes).
pub const STDERR_KEEP: usize = 10 * 1024;

#[derive(Clone, Debug)]
pub struct WorkerConfig {
    pub worker_path: PathBuf,
    pub hello_timeout: Duration,
    pub scan_timeout: Duration,
    pub validate_timeout: Duration,
    /// After the worker's stdin is closed it is given this long to leave before it is killed.
    pub grace: Duration,
    /// After a kill, how long to wait for the operating system to report the exit.
    pub reap_timeout: Duration,
}

impl WorkerConfig {
    /// Defaults: hello 5 s, scan 20 s, validate 30 s, grace 1.5 s, reap 3 s.
    pub fn new(worker_path: impl Into<PathBuf>) -> WorkerConfig {
        WorkerConfig {
            worker_path: worker_path.into(),
            hello_timeout: Duration::from_secs(5),
            scan_timeout: Duration::from_secs(20),
            validate_timeout: Duration::from_secs(30),
            grace: Duration::from_millis(1500),
            reap_timeout: Duration::from_secs(3),
        }
    }
}

/// Names the worker program explicitly (used as given; nothing else is searched then).
pub const WORKER_ENV: &str = "YAMAAR_PLUGIN_WORKER";
/// The worker's file name without the platform's executable suffix.
pub const WORKER_NAME: &str = "yamaar-plugin-worker";

/// Where a worker is looked for, relative to the folder of the running program, in this order: next to it (a build, a
/// portable folder, a macOS bundle's `Contents/MacOS`), then the private program folders of a Unix package (`bin/` beside
/// `libexec/yamaarstudio/` or `lib/yamaarstudio/`). `PATH` is never searched.
fn candidates(program_dir: &Path) -> Vec<PathBuf> {
    let name = format!("{WORKER_NAME}{}", std::env::consts::EXE_SUFFIX);
    let mut v = vec![program_dir.join(&name)];
    if let Some(prefix) = program_dir.parent() {
        for d in ["libexec", "lib"] {
            v.push(prefix.join(d).join("yamaarstudio").join(&name));
        }
    }
    v
}

fn locate_from(explicit: Option<std::ffi::OsString>, program: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return Some(PathBuf::from(p));
    }
    candidates(program?.parent()?)
        .into_iter()
        .find(|p| p.is_file())
}

/// `YAMAAR_PLUGIN_WORKER`, else the first worker found relative to the running executable (see [`candidates`]).
pub fn locate_worker() -> Option<PathBuf> {
    locate_from(std::env::var_os(WORKER_ENV), std::env::current_exe().ok())
}

/// Starts `worker` once, without any plug-in, and checks that it is our worker and from this build. The error is a sentence
/// for the user: which file, what is wrong with it, what to do. Takes a few milliseconds for a good worker.
pub fn check_worker(worker: &Path) -> Result<(), String> {
    let named = format!(
        "The plug-in worker {}{}",
        worker.display(),
        if std::env::var_os(WORKER_ENV).is_some_and(|p| Path::new(&p) == worker) {
            format!(" (set by {WORKER_ENV})")
        } else {
            String::new()
        }
    );
    if !worker.exists() {
        return Err(format!("{named} does not exist. {BUILD_BOTH}"));
    }
    if !worker.is_file() {
        return Err(format!("{named} is not a program. {BUILD_BOTH}"));
    }
    let mut cfg = WorkerConfig::new(worker);
    cfg.hello_timeout = Duration::from_secs(4);
    match WorkerClient::spawn(&cfg) {
        Ok(c) => {
            let _ = c.shutdown();
            Ok(())
        }
        Err(f) => Err(match f.kind {
            FailureKind::Incompatible(_) => format!("{named} {}", f.kind),
            FailureKind::Io(e) => format!("{named} cannot be started: {e}. {BUILD_BOTH}"),
            // it ran, but did not introduce itself as our worker does
            other => {
                format!("{named} is not a YamAarStudio plug-in worker (it {other}). {BUILD_BOTH}")
            }
        }),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// No answer in time; the worker was stopped.
    Timeout,
    /// The worker was ended by a signal; on Windows by an exception, whose code this is.
    Crashed { signal: i32 },
    /// The worker left on its own without a signal (an exit code, or none known).
    Exited { code: Option<i32> },
    /// A frame that is not valid, an unexpected message, or a bad hello; the worker was stopped.
    InvalidOutput(String),
    /// The worker program does not match this application (protocol or build revision); the worker was stopped. Rebuilding
    /// both programs together is the fix, so the text says so.
    Incompatible(String),
    /// The caller asked to stop; the worker was stopped.
    Cancelled,
    /// Starting or talking to the worker failed at the operating-system level.
    Io(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    /// The last (at most `STDERR_KEEP`) bytes the worker wrote on stderr.
    pub stderr_tail: String,
    /// Set when the worker could not be reaped within the bound: its process id.
    pub unreaped_pid: Option<u32>,
}

impl std::fmt::Display for FailureKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FailureKind::Timeout => write!(f, "timed out"),
            FailureKind::Crashed { signal } => {
                write!(
                    f,
                    "crashed ({}{})",
                    crash_text(*signal),
                    signal_name(*signal)
                )
            }
            FailureKind::Exited { code: Some(c) } => write!(f, "exited early (code {c})"),
            FailureKind::Exited { code: None } => write!(f, "exited early"),
            FailureKind::InvalidOutput(s) => write!(f, "sent invalid output ({s})"),
            FailureKind::Incompatible(s) => {
                write!(f, "does not match this program: {s}. {BUILD_BOTH}")
            }
            FailureKind::Cancelled => write!(f, "cancelled"),
            FailureKind::Io(s) => write!(f, "process error ({s})"),
        }
    }
}

/// `signal 11`, or on Windows `exception 0xC0000005` (exception codes are negative as numbers with a sign).
pub(crate) fn crash_text(s: i32) -> String {
    if s < 0 {
        format!("exception 0x{:08X}", s as u32)
    } else {
        format!("signal {s}")
    }
}

fn signal_name(s: i32) -> &'static str {
    match s as u32 {
        0xC000_0005 => ", access violation",
        0xC000_00FD => ", stack overflow",
        0xC000_0409 => ", abort",
        4 => ", SIGILL",
        6 => ", SIGABRT",
        7 => ", SIGBUS",
        8 => ", SIGFPE",
        9 => ", SIGKILL",
        11 => ", SIGSEGV",
        15 => ", SIGTERM",
        _ => "",
    }
}

enum Event {
    Message(Message),
    Invalid(String),
    Eof,
}

/// The last bytes written.
#[derive(Default)]
struct Tail(VecDeque<u8>);

impl Tail {
    fn push(&mut self, bytes: &[u8]) {
        self.0.extend(bytes.iter().copied());
        while self.0.len() > STDERR_KEEP {
            self.0.pop_front();
        }
    }
    fn text(&self) -> String {
        let v: Vec<u8> = self.0.iter().copied().collect();
        String::from_utf8_lossy(&v).into_owned()
    }
}

#[derive(Debug)]
struct Gone {
    signal: Option<i32>,
    code: Option<i32>,
    /// We had to kill it (it did not leave in time).
    killed_by_us: bool,
    reaped: bool,
}

pub struct WorkerClient {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    rx: Receiver<Event>,
    tail: Arc<Mutex<Tail>>,
    cfg: WorkerConfig,
    pid: u32,
    /// Set once the worker is known to be gone (so `Drop` has nothing to do).
    unreaped: Option<u32>,
}

fn exit_signal(s: &std::process::ExitStatus) -> Option<i32> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        s.signal()
    }
    // Windows: a program that dies of an exception exits with the exception's code, whose top bits say "error"
    #[cfg(not(unix))]
    {
        s.code().filter(|c| *c as u32 >= 0xC000_0000)
    }
}

/// Prepares a worker's command: a process group of its own on Unix, so that the worker and everything the plug-in started can
/// be ended together (on Windows the worker makes a job for that), and no console window on Windows.
pub fn on_its_own(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(any(unix, windows)))]
    let _ = cmd;
}

impl WorkerClient {
    /// Starts the worker and waits for its hello. On failure nothing is left running.
    pub fn spawn(cfg: &WorkerConfig) -> Result<WorkerClient, Failure> {
        let mut cmd = Command::new(&cfg.worker_path);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        on_its_own(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| Failure {
            kind: FailureKind::Io(format!("{}: {e}", cfg.worker_path.display())),
            stderr_tail: String::new(),
            unreaped_pid: None,
        })?;
        let pid = child.id();
        let stdin = child.stdin.take();
        let (mut out, mut err) = match (child.stdout.take(), child.stderr.take()) {
            (Some(o), Some(e)) => (o, e),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Failure {
                    kind: FailureKind::Io("no pipes".into()),
                    stderr_tail: String::new(),
                    unreaped_pid: None,
                });
            }
        };
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut input = std::io::BufReader::new(&mut out);
            loop {
                match read_frame(&mut input) {
                    Ok(Some(m)) => {
                        if tx.send(Event::Message(m)).is_err() {
                            break;
                        }
                    }
                    Ok(None) => {
                        let _ = tx.send(Event::Eof);
                        break;
                    }
                    Err(e) => {
                        let _ = tx.send(match e {
                            ReadError::Decode(d) => Event::Invalid(d.to_string()),
                            ReadError::Io(_) => Event::Eof,
                        });
                        break;
                    }
                }
            }
        });
        // stderr is drained for as long as the worker lives, so it can never block on a full pipe; only the end is kept
        let tail = Arc::new(Mutex::new(Tail::default()));
        let t2 = Arc::clone(&tail);
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match err.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => t2.lock().unwrap_or_else(|e| e.into_inner()).push(&buf[..n]),
                }
            }
        });
        let mut c = WorkerClient {
            child: Some(child),
            stdin,
            rx,
            tail,
            cfg: cfg.clone(),
            pid,
            unreaped: None,
        };
        match c.rx.recv_timeout(cfg.hello_timeout) {
            Ok(Event::Message(Message::Hello {
                protocol, build, ..
            })) => {
                if protocol != VERSION {
                    return Err(c.fail(FailureKind::Incompatible(format!(
                        "it speaks protocol {protocol}, this program speaks {VERSION}"
                    ))));
                }
                if build != WORKER_BUILD_ID {
                    return Err(c.fail(FailureKind::Incompatible(mismatch(build))));
                }
                Ok(c)
            }
            Ok(Event::Message(_)) => Err(c.fail(FailureKind::InvalidOutput(
                "the first message was not a hello".into(),
            ))),
            // a worker from a build before the hello carried a revision cannot be read at all: its frames carry the old
            // protocol number, which the frame header refuses
            Ok(Event::Invalid(s)) if s.starts_with("unknown protocol version") => Err(c.fail(
                FailureKind::Incompatible(format!("it is from an older build ({s})")),
            )),
            Ok(Event::Invalid(s)) => Err(c.fail(FailureKind::InvalidOutput(s))),
            Ok(Event::Eof) | Err(RecvTimeoutError::Disconnected) => Err(c.fail_eof()),
            Err(RecvTimeoutError::Timeout) => Err(c.fail(FailureKind::Timeout)),
        }
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    fn tail_text(&self) -> String {
        self.tail.lock().unwrap_or_else(|e| e.into_inner()).text()
    }

    /// Closes the worker's stdin (it ends itself, with its process group), then kills it if it stays, then waits a bounded time
    /// for the operating system to report the exit.
    fn stop(&mut self) -> Gone {
        self.stdin = None;
        let Some(mut child) = self.child.take() else {
            return Gone {
                signal: None,
                code: None,
                killed_by_us: false,
                reaped: true,
            };
        };
        let poll = |child: &mut Child, limit: Duration| -> Option<std::process::ExitStatus> {
            let end = Instant::now() + limit;
            loop {
                match child.try_wait() {
                    Ok(Some(s)) => return Some(s),
                    Ok(None) => {}
                    Err(_) => return None,
                }
                if Instant::now() >= end {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        if let Some(s) = poll(&mut child, self.cfg.grace) {
            return Gone {
                signal: exit_signal(&s),
                code: s.code(),
                killed_by_us: false,
                reaped: true,
            };
        }
        let _ = child.kill();
        match poll(&mut child, self.cfg.reap_timeout) {
            Some(s) => Gone {
                signal: exit_signal(&s),
                code: s.code(),
                killed_by_us: true,
                reaped: true,
            },
            None => {
                // not reported by the OS in time: do not wait any longer, say so (the handle is dropped; a zombie or a
                // process stuck in the kernel stays until the OS lets go)
                self.unreaped = Some(self.pid);
                Gone {
                    signal: None,
                    code: None,
                    killed_by_us: true,
                    reaped: false,
                }
            }
        }
    }

    fn failure(&self, kind: FailureKind, g: &Gone) -> Failure {
        Failure {
            kind,
            stderr_tail: self.tail_text(),
            unreaped_pid: (!g.reaped).then_some(self.pid),
        }
    }

    /// The worker is alive but not trusted or not wanted any more: stop it and report `kind`.
    fn fail(&mut self, kind: FailureKind) -> Failure {
        let g = self.stop();
        self.failure(kind, &g)
    }

    /// The worker's output ended: find out why it left.
    fn fail_eof(&mut self) -> Failure {
        let g = self.stop();
        let kind = match (g.signal, g.code, g.killed_by_us) {
            (_, _, true) => {
                FailureKind::Io("the worker closed its output but did not leave".into())
            }
            (Some(s), _, _) => FailureKind::Crashed { signal: s },
            (None, code, _) => FailureKind::Exited { code },
        };
        self.failure(kind, &g)
    }

    /// Sends `req` and waits for one reply. Any failure leaves the worker stopped (the client is then finished).
    pub fn request(
        &mut self,
        req: &Message,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Message, Failure> {
        let Some(stdin) = self.stdin.as_mut() else {
            return Err(self.fail(FailureKind::Io("the worker was already stopped".into())));
        };
        if write_frame(stdin, req).is_err() {
            // most likely the worker is gone: the cause is its exit status
            return Err(self.fail_eof());
        }
        let deadline = Instant::now() + timeout;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(self.fail(FailureKind::Cancelled));
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(self.fail(FailureKind::Timeout));
            }
            match self
                .rx
                .recv_timeout((deadline - now).min(Duration::from_millis(50)))
            {
                Ok(Event::Message(m)) => return Ok(m),
                Ok(Event::Invalid(s)) => return Err(self.fail(FailureKind::InvalidOutput(s))),
                Ok(Event::Eof) | Err(RecvTimeoutError::Disconnected) => return Err(self.fail_eof()),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// Like `request`, but a reply that is not one of `ok` (or an `Error`) is an invalid-output failure.
    pub fn ask(
        &mut self,
        req: &Message,
        timeout: Duration,
        cancel: &AtomicBool,
        expect: fn(&Message) -> bool,
    ) -> Result<Message, Failure> {
        let m = self.request(req, timeout, cancel)?;
        if expect(&m) || matches!(m, Message::Error { .. }) {
            Ok(m)
        } else {
            Err(self.fail(FailureKind::InvalidOutput(format!(
                "unexpected reply {:?}",
                std::mem::discriminant(&m)
            ))))
        }
    }

    /// Asks the worker to leave and stops it; `Ok` when it left by itself with code 0.
    pub fn shutdown(mut self) -> Result<(), Failure> {
        if let Some(stdin) = self.stdin.as_mut() {
            let _ = write_frame(stdin, &Message::Shutdown);
        }
        let g = self.stop();
        if g.reaped && !g.killed_by_us && g.code == Some(0) {
            Ok(())
        } else {
            Err(self.failure(FailureKind::Exited { code: g.code }, &g))
        }
    }

    /// The process id of a worker that could not be reaped (none otherwise).
    pub fn unreaped(&self) -> Option<u32> {
        self.unreaped
    }
}

impl Drop for WorkerClient {
    fn drop(&mut self) {
        // bounded; the worker also ends by itself when it sees the end of its stdin
        let _ = self.stop();
    }
}

/// `true` when the path exists and looks like something that could be run (used for messages only).
pub fn worker_exists(p: &Path) -> bool {
    p.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tail_keeps_only_the_end() {
        let mut t = Tail::default();
        t.push(&vec![b'a'; STDERR_KEEP]);
        t.push(b"END");
        let s = t.text();
        assert_eq!(s.len(), STDERR_KEEP);
        assert!(s.ends_with("aaEND"));
        assert!(!s.contains('b'));
    }

    fn program(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
    }

    /// Development and release builds, a portable folder and a Unix package; the variable wins over all of them.
    #[test]
    fn the_worker_is_found_beside_the_program_then_in_the_packages_private_folders() {
        let root = std::env::temp_dir().join(format!("yamaar-locate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let name = format!("{WORKER_NAME}{}", std::env::consts::EXE_SUFFIX);
        let exe = root.join("bin/yamaar-gui");
        program(&exe);
        let find = |e: Option<&str>| locate_from(e.map(Into::into), Some(exe.clone()));
        assert_eq!(find(None), None, "nothing is made up");
        let lib = root.join("lib/yamaarstudio").join(&name);
        program(&lib);
        assert_eq!(find(None), Some(lib));
        let libexec = root.join("libexec/yamaarstudio").join(&name);
        program(&libexec);
        assert_eq!(find(None), Some(libexec));
        let beside = root.join("bin").join(&name);
        program(&beside);
        assert_eq!(find(None), Some(beside));
        assert_eq!(find(Some("/elsewhere/w")), Some("/elsewhere/w".into()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_worker_is_an_error_not_a_panic() {
        let cfg = WorkerConfig::new("/nonexistent/yamaar-plugin-worker");
        let e = WorkerClient::spawn(&cfg).err().unwrap();
        assert!(matches!(e.kind, FailureKind::Io(_)));
    }
}
