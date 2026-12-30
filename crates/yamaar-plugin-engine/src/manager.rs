//! The plug-in manager's back end (CP09e, no UI): the installed-plug-in list with real status, search and filters, favourites,
//! recently used plug-ins, enable/disable, custom scan folders, and a scan job that runs in its own thread with real progress.
//!
//! * Scanning and validation use the CP09c worker **process**, one bundle per worker session so that progress is real
//!   (`done` counts bundles whose scan ended). Nothing here loads a plug-in in this process; the list is read from the saved
//!   scan list (`plugin-scan.json`) and the file system (is the bundle still there, did it change).
//! * User choices live in `<config dir>/plugin-manager.json` (custom folders, favourites, disabled classes, recent use). Unknown
//!   fields of that file survive a save. A damaged file is set aside (`.unreadable`) and defaults are used, with a note.
//! * "Disabled" is enforced by the gate ([`Catalog::set_disabled`](crate::Catalog::set_disabled)), not only displayed.
//! * Everything here runs on the control (UI) thread or its own scan thread - never on the audio thread.

use crate::catalog::ValidationState;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use yamaar_core::plugin_formats::Format;
use yamaar_core::{Obj, Value};
use yamaar_plugin_sandbox::client::WorkerConfig;
use yamaar_plugin_sandbox::scan::{
    default_folders, find_bundles, scan_bundles, BundleStatus, ScanOptions,
    MAX_CONSECUTIVE_WORKER_FAILURES,
};
use yamaar_plugin_sandbox::store::{fingerprint, Entry, Store, TAG_IN_PROGRESS, TAG_OK};
use yamaar_project::json;

pub const SETTINGS_FILE: &str = "plugin-manager.json";
pub const SETTINGS_FORMAT: &str = "yamaar-plugin-manager";
const MAX_FOLDERS: usize = 64;
const MAX_FAVORITES: usize = 4096;
const MAX_RECENT: usize = 64;

/// What the user sees for one plug-in class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowStatus {
    /// Scanned, validated, unchanged on disk, enabled: can be used.
    Ready,
    /// The user turned it off in the manager.
    Disabled,
    /// Listed but never validated: needs a validation run before it can be used.
    NotValidated,
    ValidationFailed(String),
    /// A scan crashed, hung or ended abnormally (or the application ended while it was loaded). Not used until rescanned.
    Suspect(String),
    /// The module could not be loaded or every class was refused (an ordinary problem, not a crash).
    LoadFailed(String),
    /// The bundle is no longer on disk.
    Missing,
    /// The files changed since the scan; it must be scanned and validated again.
    Changed,
}

impl RowStatus {
    pub fn label(&self) -> String {
        match self {
            RowStatus::Ready => "ready".into(),
            RowStatus::Disabled => "disabled".into(),
            RowStatus::NotValidated => "not validated".into(),
            RowStatus::ValidationFailed(w) => format!("validation failed: {w}"),
            RowStatus::Suspect(w) => format!("suspect: {w}"),
            RowStatus::LoadFailed(w) => format!("could not be loaded: {w}"),
            RowStatus::Missing => "missing from disk".into(),
            RowStatus::Changed => "changed since the scan; rescan needed".into(),
        }
    }
    pub fn usable(&self) -> bool {
        *self == RowStatus::Ready
    }
}

#[derive(Clone, Debug)]
pub struct Row {
    /// 32 lower-case hex digits (the class id).
    pub uid: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    /// The categories as the plug-in reports them, in the words of its format ("Fx|Reverb", "Instrument|Synth", "Delay", ...).
    pub category: String,
    pub is_instrument: bool,
    pub bundle: PathBuf,
    pub status: RowStatus,
    pub favorite: bool,
    pub format: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KindFilter {
    All,
    Effects,
    Instruments,
}

#[derive(Clone, Debug)]
pub struct Query {
    /// Case-insensitive substring of name, vendor or category ("" = everything).
    pub text: String,
    pub kind: KindFilter,
    pub favorites_only: bool,
    pub usable_only: bool,
}

impl Default for Query {
    fn default() -> Query {
        Query {
            text: String::new(),
            kind: KindFilter::All,
            favorites_only: false,
            usable_only: false,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Settings {
    folders: Vec<String>,
    favorites: Vec<String>,
    disabled: Vec<String>,
    /// (class id, last used, unix ms), newest first.
    recent: Vec<(String, u64)>,
    /// The whole file as read, so unknown fields survive a save.
    raw: Obj,
}

fn strings(o: &Obj, k: &str, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Some(a) = o.get(k).and_then(Value::as_arr) {
        for v in a.iter().take(max) {
            if let Some(s) = v.as_str() {
                if s.len() <= 4096 && !out.iter().any(|x| x == s) {
                    out.push(s.to_string());
                }
            }
        }
    }
    out
}

impl Settings {
    fn from_text(text: &str) -> Result<Settings, String> {
        let v = json::parse(text, json::DEFAULT_MAX_DEPTH).map_err(|e| e.to_string())?;
        let o = v.as_obj().ok_or("the top level is not an object")?;
        if o.get("format").and_then(Value::as_str) != Some(SETTINGS_FORMAT) {
            return Err("not a plug-in manager settings file".into());
        }
        let mut recent = Vec::new();
        if let Some(a) = o.get("recent").and_then(Value::as_arr) {
            for r in a.iter().take(MAX_RECENT) {
                if let Some(ro) = r.as_obj() {
                    if let (Some(uid), Some(ms)) = (
                        ro.get("uid").and_then(Value::as_str),
                        ro.get("lastMs").and_then(Value::as_f64),
                    ) {
                        if ms >= 0.0 && ms.is_finite() {
                            recent.push((uid.to_ascii_lowercase(), ms as u64));
                        }
                    }
                }
            }
        }
        Ok(Settings {
            folders: strings(o, "customFolders", MAX_FOLDERS),
            favorites: strings(o, "favorites", MAX_FAVORITES),
            disabled: strings(o, "disabled", MAX_FAVORITES),
            recent,
            raw: o.clone(),
        })
    }

    fn to_text(&self) -> String {
        let arr = |v: &[String]| Value::Arr(v.iter().map(|s| Value::from(s.as_str())).collect());
        let mut o = self.raw.clone();
        o.set("format", SETTINGS_FORMAT.into());
        o.set("version", Value::Num(1.0));
        o.set("customFolders", arr(&self.folders));
        o.set("favorites", arr(&self.favorites));
        o.set("disabled", arr(&self.disabled));
        o.set(
            "recent",
            Value::Arr(
                self.recent
                    .iter()
                    .map(|(u, ms)| {
                        let mut r = Obj::new();
                        r.set("uid", u.as_str().into());
                        r.set("lastMs", Value::Num(*ms as f64));
                        Value::Obj(r)
                    })
                    .collect(),
            ),
        );
        json::write(&Value::Obj(o), 1)
    }
}

/// Progress of a running or finished scan job (all values are real: they come from the scan thread).
#[derive(Clone, Debug, Default)]
pub struct ScanProgress {
    pub total: usize,
    /// Bundles whose scan has ended (successfully or not).
    pub done: usize,
    /// The bundle being scanned now ("" when not running).
    pub current: String,
    pub finished: bool,
    pub cancelled: bool,
    /// Why the job stopped early (workers kept failing to start, ...).
    pub aborted: Option<String>,
    /// One line per finished bundle: `path: status`.
    pub lines: Vec<String>,
    pub persist_errors: Vec<String>,
    /// Bundles not scanned because they are loaded in this application right now.
    pub skipped_in_use: Vec<String>,
}

/// What to scan.
#[derive(Clone, Debug)]
pub struct ScanRequest {
    /// Also create, run and release every class in the worker (needed before a plug-in can be used).
    pub validate: bool,
    /// Try suspects again (the user asked for it).
    pub rescan_suspects: bool,
    /// Ignore saved good results.
    pub force: bool,
    /// Remove list entries whose bundle is gone.
    pub prune_missing: bool,
    /// Extra bundles in addition to the folders.
    pub bundles: Vec<PathBuf>,
    /// Bundles that must not be scanned now, because the plug-in runs inside this application. A plug-in that runs in a worker
    /// is scanned like any other: the scan uses a worker of its own and does not touch the running one.
    pub in_use: Vec<PathBuf>,
    /// Bundles loaded in this application, wherever they run: their list entry stays even when the files are gone.
    pub loaded: Vec<PathBuf>,
}

impl Default for ScanRequest {
    fn default() -> ScanRequest {
        ScanRequest {
            validate: true,
            rescan_suspects: false,
            force: false,
            prune_missing: true,
            bundles: Vec::new(),
            in_use: Vec::new(),
            loaded: Vec::new(),
        }
    }
}

/// A running scan. Dropping the job does not stop the thread; call [`cancel`](ScanJob::cancel) and [`wait`](ScanJob::wait).
pub struct ScanJob {
    progress: Arc<Mutex<ScanProgress>>,
    cancel: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl ScanJob {
    pub fn progress(&self) -> ScanProgress {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    /// Asks the job to stop after the bundle in progress (that bundle's worker is not killed half-way: the worker session
    /// ends at its own bound).
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn is_finished(&self) -> bool {
        self.progress().finished
    }
    /// Waits for the thread and returns the final progress.
    pub fn wait(mut self) -> ScanProgress {
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        self.progress()
    }
}

pub struct PluginManager {
    dir: PathBuf,
    worker: Option<WorkerConfig>,
    /// Why there is no usable worker, in a sentence for the user.
    worker_problem: String,
    store: Store,
    settings: Settings,
    notes: Vec<String>,
    /// Bundles this application has loaded or is scanning right now: their `in_progress` mark is not a failure.
    live: Vec<PathBuf>,
}

impl PluginManager {
    /// Reads the saved scan list and the manager settings from `dir`. Problems become notes ([`take_notes`](Self::take_notes)).
    pub fn open(dir: &Path, worker: Option<WorkerConfig>) -> PluginManager {
        let mut m = PluginManager {
            dir: dir.to_path_buf(),
            worker,
            worker_problem: crate::MISSING_WORKER.to_string(),
            store: Store::default(),
            settings: Settings::default(),
            notes: Vec::new(),
            live: Vec::new(),
        };
        m.reload();
        m
    }

    /// `open` with the worker program found the usual way and checked ([`find_worker`](crate::find_worker)).
    pub fn open_default(dir: &Path) -> PluginManager {
        let mut m = PluginManager::open(dir, None);
        m.recheck_worker();
        m
    }

    /// Looks for a usable worker again when there was none (the user may have built or named one meanwhile). True when there
    /// is one now.
    pub fn recheck_worker(&mut self) -> bool {
        if self.worker.is_none() {
            match crate::find_worker() {
                Ok(w) => self.worker = Some(WorkerConfig::new(w)),
                Err(why) => self.worker_problem = why,
            }
        }
        self.can_scan()
    }

    /// Whether scanning is possible (there is a usable worker program).
    pub fn can_scan(&self) -> bool {
        self.worker.is_some()
    }

    /// Why nothing can be scanned or loaded: no worker, a wrong one, or one from another build. `None` when all is well.
    pub fn worker_problem(&self) -> Option<&str> {
        self.worker.is_none().then_some(&self.worker_problem)
    }

    /// Reads both files again (after a scan, or when another program changed them).
    pub fn reload(&mut self) {
        let (store, note) = Store::load(&self.dir);
        self.store = store;
        self.notes.extend(note);
        let path = self.dir.join(SETTINGS_FILE);
        if std::fs::metadata(&path).is_ok() {
            let text = std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|b| String::from_utf8(b).map_err(|_| "not UTF-8 text".to_string()))
                .and_then(|t| Settings::from_text(&t));
            match text {
                Ok(s) => self.settings = s,
                Err(why) => {
                    let aside = self.dir.join(format!("{SETTINGS_FILE}.unreadable"));
                    let kept = std::fs::rename(&path, &aside).is_ok();
                    self.notes.push(format!(
                        "{} could not be read ({why}); starting with default manager settings{}",
                        path.display(),
                        if kept {
                            format!("; kept as {}", aside.display())
                        } else {
                            String::new()
                        }
                    ));
                    self.settings = Settings::default();
                }
            }
        } else {
            self.settings = Settings::default();
        }
    }

    /// Tells the list which bundles carry an `in_progress` mark only because they are in use (loaded or being scanned).
    pub fn set_live(&mut self, bundles: Vec<PathBuf>) {
        self.live = bundles;
    }

    fn is_live(&self, e: &Entry) -> bool {
        // `in_use` is the mark of a running host; `in_progress` is the same thing in a list written before that field existed
        (e.in_use || e.tag == TAG_IN_PROGRESS)
            && self.live.iter().any(|p| p.as_os_str() == e.path.as_str())
    }

    /// Bundles that failed before any plug-in could be listed (crashed, hung, not loadable, invalid metadata ...). They have
    /// no [`Row`], so a view built from `rows()` alone would never mention them.
    pub fn bundle_problems(&self) -> Vec<(PathBuf, RowStatus)> {
        self.store
            .entries
            .iter()
            .filter(|e| e.classes.is_empty() && e.tag != TAG_OK && !self.is_live(e))
            .map(|e| {
                let why = format!("{}: {}", e.tag, e.detail);
                let status = if std::fs::symlink_metadata(&e.path).is_err() {
                    RowStatus::Missing
                } else if e.is_suspect() {
                    RowStatus::Suspect(why)
                } else {
                    RowStatus::LoadFailed(why)
                };
                (PathBuf::from(&e.path), status)
            })
            .collect()
    }

    pub fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn save_settings(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        yamaar_project::store::write_atomic(
            &self.dir.join(SETTINGS_FILE),
            self.settings.to_text().as_bytes(),
        )
        .map_err(|e| e.to_string())
    }

    // ---- the list ----

    /// Every class of every scanned bundle, with its status. Sorted by vendor, then name, then class id. Reads the file system
    /// (one fingerprint per bundle), so call it when the list is shown or refreshed, not per frame.
    pub fn rows(&self) -> Vec<Row> {
        let mut out = Vec::new();
        for e in &self.store.entries {
            let on_disk = std::fs::symlink_metadata(&e.path).is_ok();
            let changed =
                on_disk && fingerprint(Path::new(&e.path)).is_none_or(|fp| fp != e.fingerprint);
            for c in &e.classes {
                let uid = c.record.uid.to_ascii_lowercase();
                let validation = match c.validation.as_str() {
                    "passed" => ValidationState::Passed,
                    "" => ValidationState::NotRun,
                    other => {
                        ValidationState::Failed(other.trim_start_matches("failed: ").to_string())
                    }
                };
                let status = if !on_disk {
                    RowStatus::Missing
                } else if e.is_suspect() && !self.is_live(e) {
                    RowStatus::Suspect(format!("{}: {}", e.tag, e.detail))
                } else if e.tag != TAG_OK && !self.is_live(e) {
                    RowStatus::LoadFailed(format!("{}: {}", e.tag, e.detail))
                } else if changed {
                    RowStatus::Changed
                } else if let ValidationState::Failed(w) = &validation {
                    RowStatus::ValidationFailed(w.clone())
                } else if self.settings.disabled.contains(&uid) {
                    RowStatus::Disabled
                } else if validation == ValidationState::NotRun {
                    RowStatus::NotValidated
                } else {
                    RowStatus::Ready
                };
                out.push(Row {
                    favorite: self.settings.favorites.contains(&uid),
                    uid,
                    name: c.record.name.clone(),
                    vendor: c.record.vendor.clone(),
                    version: c.record.version.clone(),
                    category: c.record.sub_categories.clone(),
                    is_instrument: c.record.is_instrument,
                    bundle: PathBuf::from(&e.path),
                    status,
                    format: Format::of_bundle(Path::new(&e.path)).map_or("", Format::name),
                });
            }
        }
        out.sort_by(|a, b| {
            (a.vendor.to_lowercase(), a.name.to_lowercase(), &a.uid).cmp(&(
                b.vendor.to_lowercase(),
                b.name.to_lowercase(),
                &b.uid,
            ))
        });
        out
    }

    /// `rows()` narrowed by `q`.
    pub fn query(&self, q: &Query) -> Vec<Row> {
        let needle = q.text.trim().to_lowercase();
        self.rows()
            .into_iter()
            .filter(|r| match q.kind {
                KindFilter::All => true,
                KindFilter::Effects => !r.is_instrument,
                KindFilter::Instruments => r.is_instrument,
            })
            .filter(|r| !q.favorites_only || r.favorite)
            .filter(|r| !q.usable_only || r.status.usable())
            .filter(|r| {
                needle.is_empty()
                    || r.name.to_lowercase().contains(&needle)
                    || r.vendor.to_lowercase().contains(&needle)
                    || r.category.to_lowercase().contains(&needle)
            })
            .collect()
    }

    /// The manufacturers present in the list (real metadata only), sorted.
    pub fn manufacturers(&self) -> Vec<String> {
        let set: BTreeSet<String> = self
            .rows()
            .into_iter()
            .map(|r| r.vendor)
            .filter(|v| !v.trim().is_empty())
            .collect();
        set.into_iter().collect()
    }

    /// Suspect bundles (path, why).
    pub fn suspects(&self) -> Vec<(String, String)> {
        self.store
            .suspects()
            .map(|e| (e.path.clone(), format!("{}: {}", e.tag, e.detail)))
            .collect()
    }

    // ---- favourites, recent, enable ----

    pub fn set_favorite(&mut self, uid: &str, on: bool) -> Result<(), String> {
        let uid = uid.to_ascii_lowercase();
        let has = self.settings.favorites.contains(&uid);
        if on && !has {
            if self.settings.favorites.len() >= MAX_FAVORITES {
                return Err("too many favourites".into());
            }
            self.settings.favorites.push(uid);
        } else if !on {
            self.settings.favorites.retain(|u| *u != uid);
        }
        self.save_settings()
    }

    /// Real usage: call when a plug-in is actually added to a track. `now_ms` is unix time in milliseconds.
    pub fn record_use(&mut self, uid: &str, now_ms: u64) -> Result<(), String> {
        let uid = uid.to_ascii_lowercase();
        self.settings.recent.retain(|(u, _)| *u != uid);
        self.settings.recent.insert(0, (uid, now_ms));
        self.settings.recent.truncate(MAX_RECENT);
        self.save_settings()
    }

    /// The most recently used classes that are still in the list, newest first.
    pub fn recent(&self, n: usize) -> Vec<Row> {
        let rows = self.rows();
        self.settings
            .recent
            .iter()
            .filter_map(|(u, _)| rows.iter().find(|r| r.uid == *u).cloned())
            .take(n)
            .collect()
    }

    pub fn set_enabled(&mut self, uid: &str, on: bool) -> Result<(), String> {
        let uid = uid.to_ascii_lowercase();
        let off = self.settings.disabled.contains(&uid);
        if !on && !off {
            if self.settings.disabled.len() >= MAX_FAVORITES {
                return Err("too many disabled plug-ins".into());
            }
            self.settings.disabled.push(uid);
        } else if on {
            self.settings.disabled.retain(|u| *u != uid);
        }
        self.save_settings()
    }

    /// The class ids the gate must refuse (hand this to [`Catalog::set_disabled`](crate::Catalog::set_disabled)).
    pub fn disabled(&self) -> Vec<String> {
        self.settings.disabled.clone()
    }

    // ---- folders ----

    /// The default folders (not removable) and the custom ones, each with a flag "custom".
    pub fn folders(&self) -> Vec<(PathBuf, bool)> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let mut v: Vec<(PathBuf, bool)> = default_folders(home.as_deref())
            .into_iter()
            .map(|p| (p, false))
            .collect();
        for f in &self.settings.folders {
            v.push((PathBuf::from(f), true));
        }
        v
    }

    pub fn add_folder(&mut self, folder: &Path) -> Result<(), String> {
        if !folder.is_dir() {
            return Err(format!("{} is not a folder", folder.display()));
        }
        let key = folder.to_string_lossy().to_string();
        if self.folders().iter().any(|(p, _)| p == folder) {
            return Err(format!("{key} is already searched"));
        }
        if self.settings.folders.len() >= MAX_FOLDERS {
            return Err("too many custom folders".into());
        }
        self.settings.folders.push(key);
        self.save_settings()
    }

    pub fn remove_folder(&mut self, folder: &Path) -> Result<(), String> {
        let key = folder.to_string_lossy().to_string();
        if !self.settings.folders.contains(&key) {
            return Err(format!("{key} is not a custom folder"));
        }
        self.settings.folders.retain(|f| *f != key);
        self.save_settings()
    }

    // ---- scanning ----

    /// Starts a scan of every folder (and `req.bundles`) in its own thread, one bundle per worker session. Fails at once when
    /// there is no worker program. The scan list on disk is updated bundle by bundle by the CP09c scanner; call
    /// [`reload`](Self::reload) when the job has finished.
    pub fn start_scan(&self, req: ScanRequest) -> Result<ScanJob, String> {
        let Some(worker) = self.worker.clone() else {
            return Err(format!("scanning is not possible: {}", self.worker_problem));
        };
        let mut bundles: Vec<PathBuf> = Vec::new();
        for (f, _) in self.folders() {
            bundles.extend(find_bundles(&f));
        }
        bundles.extend(req.bundles.iter().cloned());
        bundles.sort();
        bundles.dedup();
        let (in_use, scan): (Vec<PathBuf>, Vec<PathBuf>) =
            bundles.into_iter().partition(|b| req.in_use.contains(b));
        let progress = Arc::new(Mutex::new(ScanProgress {
            total: scan.len(),
            skipped_in_use: in_use.iter().map(|p| p.display().to_string()).collect(),
            ..Default::default()
        }));
        let cancel = Arc::new(AtomicBool::new(false));
        let (p2, c2, dir) = (progress.clone(), cancel.clone(), self.dir.clone());
        let handle = std::thread::Builder::new()
            .name("yamaar-plugin-scan".into())
            .spawn(move || {
                let (mut store, note) = Store::load(&dir);
                let mut opts = ScanOptions::new(worker);
                opts.validate = req.validate;
                opts.rescan_suspects = req.rescan_suspects;
                opts.force = req.force;
                if let Some(n) = note {
                    p2.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .persist_errors
                        .push(n);
                }
                if req.prune_missing {
                    let skip: Vec<String> = req
                        .in_use
                        .iter()
                        .chain(&req.loaded)
                        .map(|p| p.to_string_lossy().to_string())
                        .collect();
                    let gone: Vec<String> = store
                        .entries
                        .iter()
                        .filter(|e| {
                            std::fs::symlink_metadata(&e.path).is_err() && !skip.contains(&e.path)
                        })
                        .map(|e| e.path.clone())
                        .collect();
                    let saved = store.update(&dir, |s| gone.iter().for_each(|g| s.remove(g)));
                    if let Err(e) = saved {
                        p2.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .persist_errors
                            .push(e);
                    }
                }
                // each bundle is its own session, so "workers keep failing to start" is counted here, across bundles
                let mut no_worker_in_a_row = 0;
                for b in &scan {
                    if c2.load(Ordering::Relaxed) {
                        p2.lock().unwrap_or_else(|e| e.into_inner()).cancelled = true;
                        break;
                    }
                    p2.lock().unwrap_or_else(|e| e.into_inner()).current = b.display().to_string();
                    let rep = scan_bundles(
                        std::slice::from_ref(b),
                        &opts,
                        Some((&mut store, dir.as_path())),
                        &c2,
                    );
                    let mut g = p2.lock().unwrap_or_else(|e| e.into_inner());
                    for br in &rep.bundles {
                        let how = match &br.status {
                            BundleStatus::Ok => {
                                let n = br.classes.len();
                                format!(
                                    "ok, {n} class(es){}",
                                    if br.cached { " (saved result)" } else { "" }
                                )
                            }
                            other => format!("{other:?}"),
                        };
                        g.lines.push(format!("{}: {how}", br.path.display()));
                    }
                    g.persist_errors.extend(rep.persist_errors.iter().cloned());
                    if rep.cancelled {
                        g.cancelled = true;
                    }
                    if rep.aborted.is_some() {
                        g.aborted = rep.aborted.clone();
                    }
                    let no_worker = rep.bundles.iter().find_map(|br| match &br.status {
                        BundleStatus::WorkerUnavailable(why) => Some(why.clone()),
                        _ => None,
                    });
                    match no_worker {
                        Some(why) => {
                            no_worker_in_a_row += 1;
                            if no_worker_in_a_row >= MAX_CONSECUTIVE_WORKER_FAILURES {
                                g.aborted = Some(format!("{why}; the scan was stopped after {MAX_CONSECUTIVE_WORKER_FAILURES} workers failed to start"));
                            }
                        }
                        None => {
                            no_worker_in_a_row = 0;
                        }
                    }
                    g.done += 1;
                    if g.aborted.is_some() || g.cancelled {
                        break;
                    }
                }
                let mut g = p2.lock().unwrap_or_else(|e| e.into_inner());
                g.current.clear();
                g.finished = true;
            })
            .map_err(|e| format!("could not start the scan thread: {e}"))?;
        Ok(ScanJob {
            progress,
            cancel,
            handle: Some(handle),
        })
    }
}
