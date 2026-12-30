//! A scan session (CP09c): bundles are listed (and, if asked, validated) by a worker process, one request at a time. The
//! application process never loads a plug-in.
//!
//! * A bundle that crashes, hangs, leaves, or sends invalid output is recorded with the reason; the results of the bundles
//!   scanned before and after it are kept; a new worker is started for the next bundle.
//! * A bundle is tried ONCE per session. A bundle that failed that way is a suspect (persisted, see `store`) and is not tried
//!   again until its files change or the caller asks (`rescan_suspects`).
//! * Three workers in a row that cannot be started or do not say hello end the session (`aborted`): no endless restarts.
//! * Everything the worker says is checked again here (`check_classes`): bad names, bad ids, repeated ids.

use crate::client::{Failure, FailureKind, WorkerClient, WorkerConfig};
use crate::protocol::{ClassRecord, Message, ValidateReport};
use crate::store::{self, Entry, Fingerprint, Store, StoredClass};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use yamaar_core::plugin_formats::{self as formats, Format, Os};

pub const MAX_NAME_CHARS: usize = 128;
pub const MAX_VENDOR_CHARS: usize = 128;
pub const MAX_VERSION_CHARS: usize = 64;
pub const MAX_SUBCATEGORY_CHARS: usize = 256;
/// Workers that fail to start in a row before the session gives up.
pub const MAX_CONSECUTIVE_WORKER_FAILURES: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Scan,
    Validate,
}

impl Phase {
    fn word(self) -> &'static str {
        match self {
            Phase::Scan => "scanning",
            Phase::Validate => "validating",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BundleStatus {
    Ok,
    /// The module could not be loaded (missing symbol, bad file, entry returned false): an ordinary problem, not a suspect.
    LoadFailed(String),
    /// Every class the worker reported was refused.
    InvalidMetadata,
    Crashed {
        signal: i32,
        phase: Phase,
    },
    TimedOut {
        phase: Phase,
    },
    ExitedEarly {
        code: Option<i32>,
        phase: Phase,
    },
    InvalidOutput {
        text: String,
        phase: Phase,
    },
    /// The worker could not be reaped within the bound (see `ScanReport::unreaped`).
    Unreaped {
        phase: Phase,
    },
    /// Not tried: a suspect from an earlier session, files unchanged. The text says why it is a suspect.
    SkippedSuspect(String),
    Cancelled,
    /// No worker could be started for it.
    WorkerUnavailable(String),
}

impl BundleStatus {
    pub fn is_suspect(&self) -> bool {
        matches!(
            self,
            BundleStatus::Crashed { .. }
                | BundleStatus::TimedOut { .. }
                | BundleStatus::ExitedEarly { .. }
                | BundleStatus::InvalidOutput { .. }
                | BundleStatus::Unreaped { .. }
                | BundleStatus::SkippedSuspect(_)
        )
    }

    pub fn is_ok(&self) -> bool {
        *self == BundleStatus::Ok
    }

    fn tag_and_detail(&self) -> (&'static str, String) {
        match self {
            BundleStatus::Ok => (store::TAG_OK, String::new()),
            BundleStatus::LoadFailed(s) => (store::TAG_LOAD_FAILED, s.clone()),
            BundleStatus::InvalidMetadata => (
                store::TAG_INVALID_METADATA,
                "every class was refused".into(),
            ),
            BundleStatus::Crashed { signal, phase } => (
                store::TAG_CRASHED,
                format!(
                    "{} while {}",
                    crate::client::crash_text(*signal),
                    phase.word()
                ),
            ),
            BundleStatus::TimedOut { phase } => (
                store::TAG_TIMED_OUT,
                format!("no answer while {}", phase.word()),
            ),
            BundleStatus::ExitedEarly { code, phase } => (
                store::TAG_EXITED,
                format!("the worker left (code {code:?}) while {}", phase.word()),
            ),
            BundleStatus::InvalidOutput { text, phase } => (
                store::TAG_INVALID_OUTPUT,
                format!("{text} while {}", phase.word()),
            ),
            BundleStatus::Unreaped { phase } => (
                store::TAG_UNREAPED,
                format!("the worker could not be stopped while {}", phase.word()),
            ),
            BundleStatus::SkippedSuspect(s) => (store::TAG_CRASHED, s.clone()),
            BundleStatus::Cancelled => (store::TAG_OK, String::new()),
            BundleStatus::WorkerUnavailable(s) => (store::TAG_OK, s.clone()),
        }
    }
}

impl std::fmt::Display for BundleStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (_, detail) = self.tag_and_detail();
        match self {
            BundleStatus::Ok => write!(f, "ok"),
            BundleStatus::Cancelled => write!(f, "cancelled"),
            BundleStatus::InvalidMetadata => write!(f, "refused: every class had invalid metadata"),
            BundleStatus::LoadFailed(s) => write!(f, "could not be loaded: {s}"),
            BundleStatus::SkippedSuspect(s) => write!(f, "skipped (suspect: {s})"),
            BundleStatus::WorkerUnavailable(s) => write!(f, "no worker: {s}"),
            _ => write!(f, "{}: {detail}", self.tag_and_detail().0),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Validation {
    NotRun,
    Passed(ValidateReport),
    /// Passed in an earlier scan (the saved list keeps the verdict, not the report).
    PassedEarlier,
    /// The worker answered that validation failed (an ordinary refusal; the worker is fine).
    Failed(String),
}

impl Validation {
    fn stored(&self) -> String {
        match self {
            Validation::NotRun => String::new(),
            Validation::Passed(_) | Validation::PassedEarlier => "passed".into(),
            Validation::Failed(t) => format!("failed: {t}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClassResult {
    pub record: ClassRecord,
    pub validation: Validation,
}

#[derive(Clone, Debug)]
pub struct BundleReport {
    pub path: PathBuf,
    pub status: BundleStatus,
    pub classes: Vec<ClassResult>,
    /// Classes (or whole results) that were refused, and why.
    pub refused: Vec<String>,
    /// What the worker wrote on stderr before it ended abnormally (last bytes only).
    pub stderr_tail: String,
    /// The result came from the saved list, no worker was asked.
    pub cached: bool,
}

#[derive(Clone, Debug)]
pub struct ScanOptions {
    pub worker: WorkerConfig,
    /// Also create, prepare, run and release one instance of every class (in the worker).
    pub validate: bool,
    pub sample_rate: f64,
    pub block: u32,
    /// Try suspects again.
    pub rescan_suspects: bool,
    /// Ignore saved good results.
    pub force: bool,
}

impl ScanOptions {
    pub fn new(worker: WorkerConfig) -> ScanOptions {
        ScanOptions {
            worker,
            validate: false,
            sample_rate: 48_000.0,
            block: 512,
            rescan_suspects: false,
            force: false,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ScanReport {
    pub bundles: Vec<BundleReport>,
    /// Process ids of workers that could not be reaped.
    pub unreaped: Vec<u32>,
    /// Why the session stopped before the end (workers kept failing to start).
    pub aborted: Option<String>,
    pub cancelled: bool,
    /// Failures to write the saved list.
    pub persist_errors: Vec<String>,
    /// Workers started in this session.
    pub workers_started: u32,
}

// ---- finding bundles ----

/// Every bundle under `folder` of a format this system has (a bundle is not searched inside), sorted; at most 4 folders deep.
/// LV2 bundles that hold no plug-in (the standard's own descriptions, presets, themes) are left out: they are no failures.
pub fn find_bundles(folder: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            let format = Format::of_bundle(&p).filter(|f| Os::current().formats().contains(f));
            if let Some(f) = format {
                if f != Format::Lv2 || holds_lv2_plugins(&p) {
                    out.push(p);
                }
            } else if depth < 4 && p.is_dir() {
                walk(&p, depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(folder, 0, &mut out);
    out.sort();
    out
}

/// Whether a manifest speaks of plug-ins at all; the worker reads it properly. One that cannot be read counts as holding some,
/// so that the scan says what is wrong with it.
fn holds_lv2_plugins(bundle: &Path) -> bool {
    use std::io::Read;
    let mut text = Vec::new();
    let read = std::fs::File::open(bundle.join("manifest.ttl"))
        .and_then(|f| f.take(4 << 20).read_to_end(&mut text));
    if read.is_err() {
        return true;
    }
    let text = String::from_utf8_lossy(&text);
    // the class lv2:Plugin, by any prefix or in full; not lv2:PluginBase, pset:... or a name that goes on
    text.match_indices("Plugin").any(|(at, w)| {
        text[..at].ends_with([':', '#'])
            && !text[at + w.len()..]
                .starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    })
}

/// The folders searched without being told any: see [`formats::search_folders`].
pub fn default_folders(home: Option<&Path>) -> Vec<PathBuf> {
    formats::search_folders(Os::current(), home, |n| std::env::var_os(n))
}

// ---- metadata checks ----

fn text_ok(s: &str, max_chars: usize, required: bool) -> Result<(), &'static str> {
    if required && s.trim().is_empty() {
        return Err("empty");
    }
    if s.chars().count() > max_chars {
        return Err("too long");
    }
    if s.chars().any(|c| c.is_control() || c == '\u{FFFD}') {
        return Err("control or invalid characters");
    }
    Ok(())
}

fn uid_ok(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Keeps the classes whose text is sane and whose id is a 32-digit lower-case hex number not seen before. `instrument` is
/// worked out again from the sub-categories, not taken from the worker. Returns the kept classes and one line per refusal.
pub fn check_classes(classes: Vec<ClassRecord>) -> (Vec<ClassRecord>, Vec<String>) {
    let mut kept: Vec<ClassRecord> = Vec::new();
    let mut refused = Vec::new();
    for (i, mut c) in classes.into_iter().enumerate() {
        let shown = c
            .name
            .chars()
            .filter(|ch| !ch.is_control())
            .take(40)
            .collect::<String>();
        let why = [
            ("name", text_ok(&c.name, MAX_NAME_CHARS, true)),
            ("vendor", text_ok(&c.vendor, MAX_VENDOR_CHARS, false)),
            ("version", text_ok(&c.version, MAX_VERSION_CHARS, false)),
            (
                "sub-categories",
                text_ok(&c.sub_categories, MAX_SUBCATEGORY_CHARS, false),
            ),
        ]
        .into_iter()
        .find_map(|(what, r)| r.err().map(|e| format!("{what} {e}")))
        .or_else(|| (!uid_ok(&c.uid)).then(|| "class id is not 32 hex digits".to_string()))
        .or_else(|| {
            kept.iter()
                .any(|k| k.uid == c.uid)
                .then(|| "class id repeated".to_string())
        });
        match why {
            Some(w) => refused.push(format!("class {i} '{shown}' refused: {w}")),
            None => {
                c.is_instrument = c.sub_categories.split('|').any(|s| s == "Instrument");
                kept.push(c);
            }
        }
    }
    (kept, refused)
}

// ---- the session ----

struct Session<'a> {
    opts: &'a ScanOptions,
    cancel: &'a AtomicBool,
    client: Option<WorkerClient>,
    failures_in_a_row: u32,
    report: ScanReport,
}

fn status_of(f: &Failure, phase: Phase) -> BundleStatus {
    if f.unreaped_pid.is_some() {
        return BundleStatus::Unreaped { phase };
    }
    match &f.kind {
        FailureKind::Timeout => BundleStatus::TimedOut { phase },
        FailureKind::Crashed { signal } => BundleStatus::Crashed {
            signal: *signal,
            phase,
        },
        FailureKind::Exited { code } => BundleStatus::ExitedEarly { code: *code, phase },
        FailureKind::InvalidOutput(t) => BundleStatus::InvalidOutput {
            text: t.clone(),
            phase,
        },
        FailureKind::Cancelled => BundleStatus::Cancelled,
        // not this bundle's doing: the worker program itself cannot be used
        FailureKind::Incompatible(_) => BundleStatus::WorkerUnavailable(f.kind.to_string()),
        FailureKind::Io(t) => BundleStatus::InvalidOutput {
            text: t.clone(),
            phase,
        },
    }
}

impl Session<'_> {
    fn note_failure(&mut self, f: &Failure) {
        if let Some(p) = f.unreaped_pid {
            self.report.unreaped.push(p);
        }
        self.client = None;
    }

    /// A running worker, or `Err(why)` when none can be started (or the session must end).
    fn worker(&mut self) -> Result<&mut WorkerClient, String> {
        if self.client.is_none() {
            if self.failures_in_a_row >= MAX_CONSECUTIVE_WORKER_FAILURES {
                return Err("too many workers failed to start in a row".into());
            }
            match WorkerClient::spawn(&self.opts.worker) {
                Ok(c) => {
                    self.report.workers_started += 1;
                    self.failures_in_a_row = 0;
                    self.client = Some(c);
                }
                Err(f) => {
                    self.failures_in_a_row += 1;
                    self.note_failure(&f);
                    return Err(format!(
                        "{}{}",
                        f.kind,
                        if f.stderr_tail.is_empty() {
                            String::new()
                        } else {
                            format!(": {}", f.stderr_tail.trim())
                        }
                    ));
                }
            }
        }
        match self.client.as_mut() {
            Some(c) => Ok(c),
            None => Err("no worker".into()),
        }
    }

    fn scan_one(&mut self, bundle: &Path) -> BundleReport {
        let mut rep = BundleReport {
            path: bundle.to_path_buf(),
            status: BundleStatus::Ok,
            classes: Vec::new(),
            refused: Vec::new(),
            stderr_tail: String::new(),
            cached: false,
        };
        let cancel = self.cancel;
        let timeout = self.opts.worker.scan_timeout;
        let path_text = bundle.to_string_lossy().into_owned();
        let reply = match self.worker() {
            Ok(c) => c.ask(
                &Message::Scan {
                    path: path_text.clone(),
                },
                timeout,
                cancel,
                |m| matches!(m, Message::ScanResult { .. }),
            ),
            Err(why) => {
                rep.status = BundleStatus::WorkerUnavailable(why);
                return rep;
            }
        };
        match reply {
            Err(f) => {
                rep.status = status_of(&f, Phase::Scan);
                rep.stderr_tail = f.stderr_tail.clone();
                self.note_failure(&f);
                return rep;
            }
            Ok(Message::Error { text, .. }) => {
                rep.status = BundleStatus::LoadFailed(text);
                return rep;
            }
            Ok(Message::ScanResult {
                classes,
                skipped,
                truncated,
            }) => {
                let (kept, mut refused) = check_classes(classes);
                if skipped > 0 {
                    refused.push(format!("the worker left out {skipped} classes whose text was over the protocol limit"));
                }
                if truncated {
                    refused.push("the module has more classes than one result can carry; the rest were left out".into());
                }
                let all_refused = kept.is_empty() && !refused.is_empty();
                rep.refused = refused;
                rep.classes = kept
                    .into_iter()
                    .map(|record| ClassResult {
                        record,
                        validation: Validation::NotRun,
                    })
                    .collect();
                if all_refused {
                    rep.status = BundleStatus::InvalidMetadata;
                    return rep;
                }
            }
            Ok(_) => {
                rep.status = BundleStatus::InvalidOutput {
                    text: "unexpected reply".into(),
                    phase: Phase::Scan,
                };
                self.client = None;
                return rep;
            }
        }
        if self.opts.validate {
            self.validate_all(&mut rep, &path_text);
        }
        rep
    }

    /// Checks each class. One that crashes is that class's failure and the rest is checked in a new worker, because an LV2
    /// bundle may hold fifty plug-ins and each runs in a process of its own anyway. The bundle itself is a suspect when none
    /// passes, when too many crash, or when the worker goes wrong in another way (a hang costs too much time to repeat).
    fn validate_all(&mut self, rep: &mut BundleReport, path_text: &str) {
        const MAX_CRASHES: usize = 8;
        let mut crashes: Vec<Failure> = Vec::new();
        let (rate, block, timeout, cancel) = (
            self.opts.sample_rate,
            self.opts.block,
            self.opts.worker.validate_timeout,
            self.cancel,
        );
        for i in 0..rep.classes.len() {
            let uid = rep.classes[i].record.uid.clone();
            let req = Message::Validate {
                path: path_text.to_string(),
                uid,
                sample_rate: rate,
                block,
            };
            let reply = match self.worker() {
                Ok(c) => c.ask(&req, timeout, cancel, |m| {
                    matches!(m, Message::ValidateResult(_))
                }),
                Err(why) => {
                    rep.status = BundleStatus::WorkerUnavailable(why);
                    return;
                }
            };
            match reply {
                Ok(Message::ValidateResult(r)) => rep.classes[i].validation = Validation::Passed(r),
                Ok(Message::Error { text, .. }) => {
                    rep.classes[i].validation = Validation::Failed(text)
                }
                Ok(_) => {
                    rep.status = BundleStatus::InvalidOutput {
                        text: "unexpected reply".into(),
                        phase: Phase::Validate,
                    };
                    self.client = None;
                    return;
                }
                Err(f) if matches!(f.kind, FailureKind::Crashed { .. }) => {
                    rep.classes[i].validation =
                        Validation::Failed(format!("it {} while it was checked", f.kind));
                    self.note_failure(&f);
                    crashes.push(f);
                    if crashes.len() == MAX_CRASHES {
                        break;
                    }
                }
                Err(f) => {
                    // the classes stay listed (they were found), the bundle is a suspect, the rest is not validated
                    rep.status = status_of(&f, Phase::Validate);
                    rep.stderr_tail = f.stderr_tail.clone();
                    self.note_failure(&f);
                    return;
                }
            }
        }
        if let Some(f) = crashes.first() {
            rep.stderr_tail = f.stderr_tail.clone();
            let passed = |c: &ClassResult| matches!(c.validation, Validation::Passed(_));
            if crashes.len() == MAX_CRASHES || !rep.classes.iter().any(passed) {
                rep.status = status_of(f, Phase::Validate);
            }
        }
    }
}

fn entry_of(rep: &BundleReport, fp: Fingerprint, attempts: u32) -> Entry {
    let (tag, detail) = rep.status.tag_and_detail();
    Entry {
        path: rep.path.to_string_lossy().into_owned(),
        fingerprint: fp,
        tag: tag.into(),
        detail,
        attempts,
        // the scanner never decides this: `Store::put_scan` keeps whatever mark a running host has on the bundle
        in_use: false,
        classes: rep
            .classes
            .iter()
            .map(|c| StoredClass {
                record: c.record.clone(),
                validation: c.validation.stored(),
            })
            .collect(),
    }
}

fn report_from_entry(e: &Entry, status: BundleStatus, cached: bool) -> BundleReport {
    BundleReport {
        path: PathBuf::from(&e.path),
        status,
        classes: e
            .classes
            .iter()
            .map(|c| ClassResult {
                record: c.record.clone(),
                validation: match c.validation.as_str() {
                    "" => Validation::NotRun,
                    "passed" => Validation::PassedEarlier,
                    other => Validation::Failed(other.trim_start_matches("failed: ").to_string()),
                },
            })
            .collect(),
        refused: Vec::new(),
        stderr_tail: String::new(),
        cached,
    }
}

/// Lists (and optionally validates) `bundles` in worker processes. With `store` and `config_dir`, results are read from and
/// written to the saved list: before each bundle an `in_progress` mark is saved, so that an application that dies in the middle
/// leaves a suspect behind; the final result replaces it. The caller keeps `store` (its in-memory list is updated).
pub fn scan_bundles(
    bundles: &[PathBuf],
    opts: &ScanOptions,
    mut store: Option<(&mut Store, &Path)>,
    cancel: &AtomicBool,
) -> ScanReport {
    let mut s = Session {
        opts,
        cancel,
        client: None,
        failures_in_a_row: 0,
        report: ScanReport::default(),
    };
    for bundle in bundles {
        if cancel.load(Ordering::Relaxed) {
            s.report.cancelled = true;
            break;
        }
        let key = bundle.to_string_lossy().into_owned();
        let fp = store::fingerprint(bundle).unwrap_or_default();
        let previous = store.as_ref().and_then(|(st, _)| st.find(&key).cloned());
        let mut attempts = 1;
        if let Some(e) = previous.as_ref().filter(|e| e.fingerprint == fp) {
            if e.is_suspect() && !opts.rescan_suspects {
                let why = if e.in_use {
                    "a running program has this plug-in loaded".to_string()
                } else if e.tag == store::TAG_IN_PROGRESS {
                    "the application ended while this bundle was being scanned".to_string()
                } else {
                    format!("{}: {}", e.tag, e.detail)
                };
                s.report.bundles.push(report_from_entry(
                    e,
                    BundleStatus::SkippedSuspect(why),
                    true,
                ));
                continue;
            }
            let validated = e.classes.iter().all(|c| !c.validation.is_empty());
            if e.tag == store::TAG_OK && !opts.force && (!opts.validate || validated) {
                s.report
                    .bundles
                    .push(report_from_entry(e, BundleStatus::Ok, true));
                continue;
            }
            attempts = e.attempts.saturating_add(1);
        }
        if let Some((st, dir)) = store.as_mut() {
            let marked = Entry {
                path: key.clone(),
                fingerprint: fp,
                tag: store::TAG_IN_PROGRESS.into(),
                detail: "scan started".into(),
                attempts,
                in_use: false,
                classes: Vec::new(),
            };
            if let Err(e) = st.update(dir, |s| s.put_scan(marked)) {
                s.report.persist_errors.push(e);
            }
        }
        let rep = s.scan_one(bundle);
        if let Some((st, dir)) = store.as_mut() {
            let entry = match &rep.status {
                BundleStatus::Cancelled | BundleStatus::WorkerUnavailable(_) => previous.clone(),
                _ => Some(entry_of(&rep, fp, attempts)),
            };
            let saved = st.update(dir, |s| match entry {
                Some(e) => s.put_scan(e),
                None => s.forget_scan(&key),
            });
            if let Err(e) = saved {
                s.report.persist_errors.push(e);
            }
        }
        let stop = match &rep.status {
            BundleStatus::Cancelled => {
                s.report.cancelled = true;
                true
            }
            BundleStatus::WorkerUnavailable(why)
                if s.failures_in_a_row >= MAX_CONSECUTIVE_WORKER_FAILURES =>
            {
                s.report.aborted = Some(format!("{why}; the scan was stopped after {MAX_CONSECUTIVE_WORKER_FAILURES} workers failed to start"));
                true
            }
            _ => false,
        };
        s.report.bundles.push(rep);
        if stop {
            break;
        }
    }
    if let Some(c) = s.client.take() {
        // a clean goodbye; whatever happens, the worker is gone afterwards (bounded)
        let pid = c.pid();
        if c.shutdown().is_err() {
            let _ = pid;
        }
    }
    s.report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lv2_bundles_without_a_plugin_are_no_plugin_bundles() {
        let d = std::env::temp_dir().join(format!("yamaar-lv2-find-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (n, t) in [
            ("amp", "<urn:a> a lv2:Plugin ; lv2:binary <a.so> ."),
            ("full", "<urn:a> a <http://lv2plug.in/ns/lv2core#Plugin>."),
            (
                "spec",
                "<http://lv2plug.in/ns/ext/atom> a lv2:Specification .",
            ),
            (
                "presets",
                "<urn:p> a pset:Preset ; lv2:appliesTo <urn:a> ; lv2:PluginBase 1 .",
            ),
        ] {
            let b = d.join(format!("{n}.lv2"));
            std::fs::create_dir_all(&b).unwrap();
            std::fs::write(b.join("manifest.ttl"), t).unwrap();
        }
        std::fs::create_dir_all(d.join("broken.lv2")).unwrap();
        let found: Vec<String> = find_bundles(&d)
            .iter()
            .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
            .collect();
        let want: &[&str] = if cfg!(target_os = "linux") {
            &["amp", "broken", "full"]
        } else {
            &[]
        };
        assert_eq!(found, want);
        let _ = std::fs::remove_dir_all(&d);
    }

    fn rec(name: &str, uid: &str) -> ClassRecord {
        ClassRecord {
            name: name.into(),
            vendor: "V".into(),
            version: "1".into(),
            sub_categories: "Instrument|Synth".into(),
            uid: uid.into(),
            is_instrument: false,
        }
    }
    const U1: &str = "00112233445566778899aabbccddeeff";
    const U2: &str = "ffeeddccbbaa99887766554433221100";

    #[test]
    fn good_classes_are_kept_and_instrument_is_recomputed() {
        let (k, r) = check_classes(vec![rec("A", U1), rec("B", U2)]);
        assert_eq!(k.len(), 2);
        assert!(r.is_empty());
        assert!(
            k[0].is_instrument,
            "taken from the sub-categories, not from the worker's flag"
        );
    }

    #[test]
    fn bad_text_bad_ids_and_repeated_ids_are_refused_one_by_one() {
        let long = "x".repeat(MAX_NAME_CHARS + 1);
        let input = vec![
            rec("ok", U1),
            rec("", U2),
            rec("   ", U2),
            rec("bell\u{7}", U2),
            rec("bad\u{FFFD}encoding", U2),
            rec(&long, U2),
            rec("upper", "00112233445566778899AABBCCDDEEFF"),
            rec("short", "0011"),
            rec("not hex", "zz112233445566778899aabbccddeeff"),
            rec("again", U1),
            rec("fine", U2),
        ];
        let (k, r) = check_classes(input);
        assert_eq!(
            k.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["ok", "fine"]
        );
        assert_eq!(r.len(), 9, "{r:#?}");
        assert!(r.iter().any(|l| l.contains("repeated")));
        // a long vendor / sub-category / version
        let mut c = rec("n", U1);
        c.vendor = "v".repeat(MAX_VENDOR_CHARS + 1);
        assert!(check_classes(vec![c]).0.is_empty());
        let mut c = rec("n", U1);
        c.sub_categories = "s".repeat(MAX_SUBCATEGORY_CHARS + 1);
        assert!(check_classes(vec![c]).0.is_empty());
        let mut c = rec("n", U1);
        c.version = "1\n2".into();
        assert!(check_classes(vec![c]).0.is_empty());
    }

    #[test]
    fn a_thousand_classes_with_one_id_keep_one() {
        let (k, r) = check_classes(
            (0..crate::protocol::MAX_CLASSES)
                .map(|i| rec(&format!("c{i}"), U1))
                .collect(),
        );
        assert_eq!(k.len(), 1);
        assert_eq!(r.len(), crate::protocol::MAX_CLASSES - 1);
    }

    #[test]
    fn suspect_statuses() {
        assert!(BundleStatus::Crashed {
            signal: 11,
            phase: Phase::Scan
        }
        .is_suspect());
        assert!(BundleStatus::TimedOut {
            phase: Phase::Validate
        }
        .is_suspect());
        assert!(BundleStatus::SkippedSuspect("x".into()).is_suspect());
        assert!(!BundleStatus::LoadFailed("x".into()).is_suspect());
        assert!(!BundleStatus::InvalidMetadata.is_suspect());
        assert!(!BundleStatus::Cancelled.is_suspect());
        assert!(BundleStatus::Ok.is_ok());
    }

    #[test]
    fn bundles_are_found_without_looking_inside_them() {
        let d = std::env::temp_dir().join(format!("yamaar-find-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for p in [
            "a.vst3/Contents/x.vst3",
            "sub/b.vst3",
            "sub/deeper/c.vst3",
            "d.txt",
        ] {
            let path = d.join(p);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"x").unwrap();
        }
        let found = find_bundles(&d);
        let names: Vec<_> = found
            .iter()
            .map(|p| p.strip_prefix(&d).unwrap().to_string_lossy().into_owned())
            .collect();
        let want = ["a.vst3", "sub/b.vst3", "sub/deeper/c.vst3"].map(PathBuf::from);
        assert_eq!(names.iter().map(PathBuf::from).collect::<Vec<_>>(), want);
        let _ = std::fs::remove_dir_all(&d);
    }
}
